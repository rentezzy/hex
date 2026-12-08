//! The newest frame of a running stream, for a host that samples the screen while it records.
//!
//! A host that wants stills during a capture reads them from the stream that is already open
//! instead of taking one-shot screenshots: each `SCScreenshotManager` capture builds and tears
//! down a stream of its own in `replayd`, and a few of those a second keep the whole system busy.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use screencapturekit::cm::SCFrameStatus;
use screencapturekit::cm::{CMSampleBuffer, CMSampleBufferExt, CMSampleBufferSCExt, CMTime};
use screencapturekit::cv::CVPixelBuffer;
use screencapturekit::stream::SCStream;
use screencapturekit::stream::configuration::{PixelFormat, SCStreamConfiguration};
use screencapturekit::stream::content_filter::SCContentFilter;
use screencapturekit::stream::output_type::SCStreamOutputType;

use crate::error::Error;
use crate::screenshot::Image;
use crate::time::HostTime;

const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

/// Holds the newest complete frame a stream delivered. Cloning shares the same slot.
#[derive(Clone, Default)]
pub struct FrameTap {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    latest: Mutex<Option<Held>>,
    seq: AtomicU64,
}

#[derive(Clone)]
struct Held {
    buffer: Arc<CVPixelBuffer>,
    /// When the frame was composited, in Mach ticks.
    shown: u64,
}

impl FrameTap {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps `sample` when it carries a picture, releasing the one before. `shown` is when it
    /// was composited (Mach ticks; arrival when unknown). Called on the stream's queue, so it
    /// only swaps a retained pointer.
    pub(crate) fn offer(
        &self,
        sample: &CMSampleBuffer,
        status: Option<SCFrameStatus>,
        shown: Option<u64>,
    ) {
        if !status.is_some_and(SCFrameStatus::has_content) {
            return;
        }
        let Some(buffer) = sample.pixel_buffer() else {
            return;
        };
        let held = Held {
            buffer: Arc::new(buffer),
            shown: shown.unwrap_or_else(|| HostTime::now().ticks()),
        };
        let old = {
            let mut latest = self
                .inner
                .latest
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            self.inner.seq.fetch_add(1, Ordering::AcqRel);
            latest.replace(held)
        };
        drop(old);
    }

    /// Whether the held frame was composited at or after `at`: after a filter change, a frame
    /// that already reflects it.
    #[must_use]
    pub fn drawn_since(&self, at: HostTime) -> bool {
        self.inner
            .latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|held| held.shown >= at.ticks())
    }

    /// Changes whenever the held frame does, so a host can reuse a still it already made.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.inner.seq.load(Ordering::Acquire)
    }

    /// The held frame as tightly packed RGBA, area-averaged down so its long edge is at most
    /// `long_edge` (never enlarged). `None` before the first frame or for a non-BGRA stream.
    #[must_use]
    pub fn image(&self, long_edge: u32) -> Option<Image> {
        let buffer = self
            .inner
            .latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?
            .buffer;
        rgba_from(&buffer, long_edge)
    }
}

fn rgba_from(buffer: &CVPixelBuffer, long_edge: u32) -> Option<Image> {
    if buffer.pixel_format() != BGRA || buffer.is_planar() {
        return None;
    }
    let lock = buffer.lock_read_only().ok()?;
    let (src_w, src_h, stride) = (lock.width(), lock.height(), lock.bytes_per_row());
    let row = src_w.checked_mul(4)?;
    let needed = stride.checked_mul(src_h)?;
    if src_w == 0 || src_h == 0 || stride < row {
        return None;
    }
    // SAFETY: the buffer stays locked for reading, and nothing writes it, while `lock` lives.
    let src = unsafe { lock.as_slice() }?;
    let src = src.get(..needed)?;
    let (width, height) = fit(src_w as u32, src_h as u32, long_edge);
    Some(Image {
        width,
        height,
        rgba: downscale_bgra(src, src_w, src_h, stride, width as usize, height as usize),
    })
}

/// `width`×`height` scaled down to fit `long_edge`, keeping the aspect, at least 1×1.
pub(crate) fn fit(width: u32, height: u32, long_edge: u32) -> (u32, u32) {
    let long = width.max(height).max(1);
    if long <= long_edge || long_edge == 0 {
        return (width.max(1), height.max(1));
    }
    let scale = f64::from(long_edge) / f64::from(long);
    (
        ((f64::from(width) * scale).round() as u32).max(1),
        ((f64::from(height) * scale).round() as u32).max(1),
    )
}

/// Box-filters BGRA rows of `stride` bytes down to `out_w`×`out_h` RGBA, alpha opaque.
pub(crate) fn downscale_bgra(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    stride: usize,
    out_w: usize,
    out_h: usize,
) -> Vec<u8> {
    let mut out = vec![0_u8; out_w * out_h * 4];
    if (out_w, out_h) == (src_w, src_h) {
        for (line, row) in out.chunks_exact_mut(out_w * 4).zip(src.chunks(stride)) {
            for (px, bgra) in line.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                px.copy_from_slice(&[bgra[2], bgra[1], bgra[0], 255]);
            }
        }
        return out;
    }
    let columns: Vec<(usize, usize)> = (0..out_w)
        .map(|x| {
            let x0 = x * src_w / out_w;
            (x0, ((x + 1) * src_w / out_w).max(x0 + 1))
        })
        .collect();
    let mut sums = vec![[0_u32; 3]; out_w];
    for y in 0..out_h {
        let y0 = y * src_h / out_h;
        let y1 = ((y + 1) * src_h / out_h).max(y0 + 1);
        sums.iter_mut().for_each(|sum| *sum = [0; 3]);
        for row in src[y0 * stride..y1 * stride].chunks(stride) {
            for (sum, &(x0, x1)) in sums.iter_mut().zip(&columns) {
                for px in row[x0 * 4..x1 * 4].chunks_exact(4) {
                    sum[0] += u32::from(px[2]);
                    sum[1] += u32::from(px[1]);
                    sum[2] += u32::from(px[0]);
                }
            }
        }
        let rows = (y1 - y0) as u32;
        let line = &mut out[y * out_w * 4..(y + 1) * out_w * 4];
        for ((px, sum), &(x0, x1)) in line.chunks_exact_mut(4).zip(&sums).zip(&columns) {
            let n = rows * (x1 - x0) as u32;
            px[0] = ((sum[0] + n / 2) / n) as u8;
            px[1] = ((sum[1] + n / 2) / n) as u8;
            px[2] = ((sum[2] + n / 2) / n) as u8;
            px[3] = 255;
        }
    }
    out
}

/// One long-lived low-rate stream that only feeds a [`FrameTap`], for sampling a source the host
/// isn't recording. Stops when dropped.
pub struct SampleStream {
    stream: SCStream,
    handler: Option<usize>,
    tap: FrameTap,
}

impl SampleStream {
    /// Starts a stream of `filter` with `config`'s size, area and cursor, delivering at most one
    /// frame per `every`.
    ///
    /// # Errors
    ///
    /// Returns an error when `ScreenCaptureKit` refuses the stream.
    pub fn start(
        filter: &SCContentFilter,
        config: SCStreamConfiguration,
        every: Duration,
    ) -> Result<Self, Error> {
        let millis = i64::try_from(every.as_millis().max(1)).unwrap_or(i64::MAX);
        let config = config
            .with_minimum_frame_interval(&CMTime::new(millis, 1_000))
            .with_queue_depth(5)
            .with_pixel_format(PixelFormat::BGRA);
        let mut stream =
            SCStream::new(filter, &config).map_err(|error| Error::Start(error.to_string()))?;
        let tap = FrameTap::new();
        let feed = tap.clone();
        let handler = stream
            .add_output_handler(
                move |sample: CMSampleBuffer, _| {
                    let info = sample.frame_info().unwrap_or_default();
                    feed.offer(&sample, info.frame_status, info.display_time);
                },
                SCStreamOutputType::Screen,
            )
            .map_err(|error| Error::ConfigureStream(error.to_string()))?;
        let mut started = Self {
            stream,
            handler: Some(handler),
            tap,
        };
        if let Err(error) = started.stream.start_capture() {
            started.remove_handler();
            return Err(Error::Start(error.to_string()));
        }
        Ok(started)
    }

    #[must_use]
    pub fn tap(&self) -> &FrameTap {
        &self.tap
    }

    /// Swaps in a filter that leaves out other windows, keeping the stream running.
    ///
    /// # Errors
    ///
    /// Returns an error when `ScreenCaptureKit` refuses the filter.
    pub fn set_filter(&self, filter: &SCContentFilter) -> Result<(), Error> {
        self.stream
            .update_content_filter(filter)
            .map_err(|error| Error::Exclusion(error.to_string()))
    }

    fn remove_handler(&mut self) {
        if let Some(id) = self.handler.take() {
            let _ = self
                .stream
                .remove_output_handler(id, SCStreamOutputType::Screen);
        }
    }
}

impl Drop for SampleStream {
    fn drop(&mut self) {
        let _ = self.stream.stop_capture();
        self.remove_handler();
    }
}

#[cfg(test)]
mod tests {
    use super::{downscale_bgra, fit};

    #[test]
    fn a_frame_shrinks_to_its_long_edge_and_never_grows() {
        assert_eq!(fit(2560, 1600, 480), (480, 300));
        assert_eq!(fit(1600, 2560, 480), (300, 480));
        assert_eq!(fit(400, 300, 480), (400, 300));
        assert_eq!(fit(3000, 1, 480), (480, 1));
    }

    #[test]
    fn downscaling_averages_bgra_into_opaque_rgba_and_skips_row_padding() {
        // 4×2 BGRA with 4 bytes of padding per row: left half blue-ish, right half red-ish.
        let mut src = Vec::new();
        for _ in 0..2 {
            src.extend_from_slice(&[200, 0, 0, 7, 100, 0, 0, 7, 0, 0, 50, 7, 0, 0, 150, 7]);
            src.extend_from_slice(&[9, 9, 9, 9]);
        }
        let out = downscale_bgra(&src, 4, 2, 20, 2, 1);
        assert_eq!(out, vec![0, 0, 150, 255, 100, 0, 0, 255]);
    }

    #[test]
    fn same_size_is_a_swizzled_copy() {
        let src = [1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(
            downscale_bgra(&src, 2, 1, 8, 2, 1),
            vec![3, 2, 1, 255, 7, 6, 5, 255]
        );
    }
}

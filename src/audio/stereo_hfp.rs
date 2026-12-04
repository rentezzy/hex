//! Labs › High-quality AirPods audio (macOS): while Hex records from a
//! headset that supports Stereo HFP (AirPods Pro 2 and later, AirPods 4),
//! the headset runs 48 kHz stereo instead of macOS's 16 kHz mono or 24 kHz
//! call audio, and goes back to A2DP music audio once Hex closes the
//! microphone.
//!
//! The switch is BTAudioHALPlugin's private `btfo` property, which Airband
//! (tangled.org/kaeden.codes/airband) also drives. The plugin's rules:
//! `btfo = 1` while the headset's output runs lands in 24 kHz Low Stereo, so
//! an engage first waits briefly for output to go idle. It is ignored while
//! the headset is already in call audio for another app, so Hex leaves that
//! call alone. `btfo = 0` is ignored while any input IO runs, so a release
//! waits for the microphone to stop, and retries while another app holds it.
//! Every transition runs in order on one worker thread, so a release always
//! finishes before the next engage, and an engage queued behind a release of
//! the same headset cancels both so back-to-back dictations do not bounce
//! the headset between profiles.

mod hardware;
mod volume;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use objc2_core_audio::AudioObjectID;

use hardware::{A2DP, Format, SCO};

/// How long an engage waits for the headset's output to go idle first.
const OUTPUT_IDLE_WAIT: Duration = Duration::from_millis(300);
/// How long the plugin may take to report call audio after `btfo = 1`.
const SCO_WAIT: Duration = Duration::from_millis(1500);
const SETTLE: Duration = Duration::from_millis(60);
/// How long a release waits for input IO to stop before `btfo = 0`.
const INPUT_IDLE_WAIT: Duration = Duration::from_millis(300);
/// How long the plugin may take to report A2DP after `btfo = 0`.
const A2DP_WAIT: Duration = Duration::from_millis(1000);
const POLL: Duration = Duration::from_millis(20);
/// How often a release the plugin ignored is tried again.
const RETRY: Duration = Duration::from_secs(2);
/// How many times a release the plugin refuses, or that leaves the headset
/// in call audio, is tried before Hex leaves the headset as it is. A
/// release waiting on another app's microphone is not counted.
const RELEASE_ATTEMPTS: u32 = 5;
/// How long a Bluetooth open with the lab off waits for a headset the lab
/// still had in Stereo HFP to switch back first.
const LAB_OFF_SETTLE: Duration = Duration::from_millis(1500);
/// How long an open waits for its engage before opening anyway.
const ENGAGE_TIMEOUT: Duration = SCO_WAIT
    .saturating_add(OUTPUT_IDLE_WAIT)
    .saturating_add(INPUT_IDLE_WAIT)
    .saturating_add(A2DP_WAIT)
    .saturating_add(Duration::from_millis(500));

enum Request {
    Engage {
        output: AudioObjectID,
        input: AudioObjectID,
        cancelled: Arc<AtomicBool>,
        reply: SyncSender<Option<Engagement>>,
    },
    Release(AudioObjectID),
    Flush(SyncSender<()>),
}

/// Open inputs holding each headset in Stereo HFP.
static HOLDS: LazyLock<Mutex<HashMap<AudioObjectID, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static WORKER: OnceLock<Mutex<Sender<Request>>> = OnceLock::new();
/// Headsets the worker sent `btfo = 1` and has not switched back yet.
static ENGAGED: AtomicUsize = AtomicUsize::new(0);

fn holds() -> std::sync::MutexGuard<'static, HashMap<AudioObjectID, usize>> {
    HOLDS.lock().unwrap_or_else(|error| error.into_inner())
}

fn held(output: AudioObjectID) -> bool {
    holds().get(&output).is_some_and(|count| *count > 0)
}

fn send(request: Request) -> bool {
    let sender = WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("hex-stereo-hfp".into())
            .spawn(move || Worker::default().run(receiver));
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not start the Stereo HFP worker");
        }
        Mutex::new(sender)
    });
    sender
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .send(request)
        .is_ok()
}

/// An open input's hold on its headset's Stereo HFP. Dropping the last hold
/// on a headset, after its stream stopped, switches it back to A2DP.
pub(crate) struct Engagement {
    output: AudioObjectID,
}

impl Engagement {
    fn hold(output: AudioObjectID) -> Self {
        *holds().entry(output).or_insert(0) += 1;
        Self { output }
    }
}

impl Drop for Engagement {
    fn drop(&mut self) {
        let last = {
            let mut holds = holds();
            let count = holds.entry(self.output).or_insert(1);
            *count = count.saturating_sub(1);
            let last = *count == 0;
            if last {
                holds.remove(&self.output);
            }
            last
        };
        if last {
            send(Request::Release(self.output));
        }
    }
}

/// The headset behind an input UID, when the lab is on and the headset
/// supports Stereo HFP: `(input, output)`.
fn capable(input_uid: &str) -> Option<(AudioObjectID, AudioObjectID)> {
    let input = hardware::device_for_uid(input_uid)?;
    let output = hardware::paired_output(input, input_uid)?;
    hardware::supports_stereo_hfp(output).then_some((input, output))
}

/// Before a Bluetooth input opens: switches its headset to Stereo HFP when
/// the lab is on and the headset supports it. Blocks for at most
/// [`ENGAGE_TIMEOUT`], usually a few hundred milliseconds.
pub(super) fn engage(input_uid: &str) -> Option<Engagement> {
    if !crate::app_settings::airpods_high_quality() {
        // The lab was just turned off: a headset it still holds switches
        // back before this input opens, which would otherwise keep it in
        // call audio and the release waiting.
        if ENGAGED.load(Ordering::Acquire) > 0 {
            settle(LAB_OFF_SETTLE);
        }
        return None;
    }
    let (input, output) = capable(input_uid)?;
    {
        let mut holds = holds();
        if let Some(count) = holds.get_mut(&output)
            && *count > 0
        {
            *count += 1;
            return Some(Engagement { output });
        }
    }
    let (reply, engaged) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    if !send(Request::Engage {
        output,
        input,
        cancelled: Arc::clone(&cancelled),
        reply,
    }) {
        return None;
    }
    // The worker takes the hold before it replies, so a release queued
    // behind this engage cannot switch the headset back before the stream
    // opens. Marking `cancelled` stops a queued engage from writing `btfo = 1`
    // after timeout; a reply that still arrives after timeout drops with the
    // channel, which lets the hold go again.
    match engaged.recv_timeout(ENGAGE_TIMEOUT) {
        Ok(engagement) => engagement,
        Err(_) => {
            cancelled.store(true, Ordering::Release);
            tracing::warn!("the headset did not switch to Stereo HFP in time; opening it as is");
            None
        }
    }
}

/// Whether an open input's Stereo HFP hold no longer matches the lab: it
/// holds the headset with the lab off, or runs a capable headset in call
/// audio with the lab on. Such an input reopens once capture is idle.
pub(crate) fn stale(input_uid: Option<&str>, holds: bool) -> bool {
    let lab = crate::app_settings::airpods_high_quality();
    if holds {
        return !lab;
    }
    lab && input_uid.is_some_and(|uid| capable(uid).is_some())
}

/// Whether the system default input is a headset this lab keeps in Stereo
/// HFP, so System default records from it instead of passing it over.
pub(crate) fn default_input_capable() -> bool {
    if !crate::app_settings::airpods_high_quality() {
        return false;
    }
    hardware::default_input()
        .is_some_and(|input| uid_of(input).is_some_and(|uid| capable(&uid).is_some()))
}

/// Waits up to `deadline` for queued switches back to A2DP, so quitting
/// Hex does not leave a headset in call audio.
pub(crate) fn settle(deadline: Duration) {
    if WORKER.get().is_none() {
        return;
    }
    let (reply, flushed) = mpsc::sync_channel(1);
    if send(Request::Flush(reply)) {
        let _ = flushed.recv_timeout(deadline);
    }
}

fn uid_of(device: AudioObjectID) -> Option<String> {
    use objc2_core_audio::{
        AudioObjectGetPropertyData, AudioObjectPropertyAddress, kAudioDevicePropertyDeviceUID,
        kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
    };
    use objc2_core_foundation::{CFRetained, CFString};
    use std::ptr::NonNull;

    let mut address = AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyDeviceUID,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut uid: *const CFString = std::ptr::null();
    let mut size = std::mem::size_of::<*const CFString>() as u32;
    // SAFETY: CoreAudio writes one retained CFStringRef into `uid`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device,
            NonNull::from(&mut address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut uid).cast(),
        )
    };
    let uid = NonNull::new(uid.cast_mut()).filter(|_| status == 0)?;
    // SAFETY: the property hands over a +1 reference.
    let uid = unsafe { CFRetained::from_raw(uid) };
    Some(uid.to_string())
}

struct HeadsetVolumes;

impl volume::Volumes for HeadsetVolumes {
    fn held_by_hex(&self) -> bool {
        crate::audio::recording_environment::output_level_held()
    }
    fn elements(&self, output: AudioObjectID) -> Vec<u32> {
        hardware::volume_elements(output)
    }
    fn get(&self, output: AudioObjectID, element: u32) -> Option<f32> {
        hardware::channel_volume(output, element)
    }
    fn set(&self, output: AudioObjectID, element: u32, volume: f32) {
        hardware::set_channel_volume(output, element, volume);
    }
    fn profile(&self, output: AudioObjectID) -> Option<u32> {
        hardware::profile(output)
    }
}

/// A headset Hex sent `btfo = 1` and has not switched back yet.
struct Engaged {
    input: AudioObjectID,
    /// When to try a release the plugin ignored again.
    retry_at: Option<Instant>,
    /// Releases the plugin refused or that left the headset in call audio.
    failed_releases: u32,
}

#[derive(Default)]
struct Worker {
    engaged: HashMap<AudioObjectID, Engaged>,
    volume: volume::Guard,
    queued: VecDeque<Request>,
}

fn poll(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL);
    }
}

impl Worker {
    fn run(mut self, requests: Receiver<Request>) {
        loop {
            let request = match self.queued.pop_front() {
                Some(request) => request,
                None => {
                    let next = self
                        .engaged
                        .values()
                        .filter_map(|engaged| engaged.retry_at)
                        .chain(self.volume.next_tick())
                        .min();
                    let received = match next {
                        Some(at) => {
                            requests.recv_timeout(at.saturating_duration_since(Instant::now()))
                        }
                        None => requests.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    };
                    match received {
                        Ok(request) => request,
                        Err(RecvTimeoutError::Timeout) => {
                            self.on_timer();
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            };
            self.handle(request, &requests);
        }
    }

    fn on_timer(&mut self) {
        let now = Instant::now();
        self.volume.tick(&HeadsetVolumes, now);
        let due: Vec<AudioObjectID> = self
            .engaged
            .iter_mut()
            .filter(|(_, engaged)| engaged.retry_at.is_some_and(|at| at <= now))
            .map(|(&output, engaged)| {
                engaged.retry_at = None;
                output
            })
            .collect();
        for output in due {
            if !held(output) {
                self.release(output);
            }
        }
    }

    fn handle(&mut self, request: Request, requests: &Receiver<Request>) {
        match request {
            Request::Engage {
                output,
                input,
                cancelled,
                reply,
            } => {
                if cancelled.load(Ordering::Acquire) {
                    return;
                }
                let engagement = self
                    .engage(output, input, &cancelled)
                    .then(|| Engagement::hold(output));
                // A caller that gave up waiting drops the hold here, which
                // queues its release.
                drop(reply.send(engagement));
            }
            Request::Release(output) => {
                self.queued.extend(requests.try_iter());
                let reengaging = self.queued.iter().any(|queued| {
                    matches!(
                        queued,
                        Request::Engage {
                            output: next,
                            cancelled,
                            ..
                        } if *next == output && !cancelled.load(Ordering::Acquire)
                    )
                });
                if !reengaging && !held(output) {
                    self.release(output);
                }
            }
            Request::Flush(reply) => {
                let unheld: Vec<AudioObjectID> = self
                    .engaged
                    .keys()
                    .copied()
                    .filter(|&output| !held(output))
                    .collect();
                for output in unheld {
                    self.release(output);
                }
                let _ = reply.send(());
            }
        }
    }

    fn engage(
        &mut self,
        output: AudioObjectID,
        input: AudioObjectID,
        cancelled: &AtomicBool,
    ) -> bool {
        if !hardware::is_alive(output) {
            self.forget(output);
            return false;
        }
        if let Some(engaged) = self.engaged.get_mut(&output) {
            engaged.retry_at = None;
            if hardware::profile(output) == Some(SCO) {
                return true;
            }
        } else if hardware::profile(output) == Some(SCO) {
            tracing::info!(
                "the headset is already in call audio for another app; leaving its format alone"
            );
            return false;
        }
        if !poll(OUTPUT_IDLE_WAIT, || {
            cancelled.load(Ordering::Acquire) || !hardware::is_running(output)
        }) {
            tracing::info!(
                "the headset is playing; Stereo HFP may settle at 24 kHz until it is idle"
            );
        }
        if cancelled.load(Ordering::Acquire) {
            return false;
        }
        self.volume.before_entry(&HeadsetVolumes, output);
        let status = hardware::set_format(output, Format::StereoHfp);
        if status != 0 {
            tracing::warn!(status, "the headset refused Stereo HFP");
            return false;
        }
        if self
            .engaged
            .insert(
                output,
                Engaged {
                    input,
                    retry_at: None,
                    failed_releases: 0,
                },
            )
            .is_none()
        {
            ENGAGED.fetch_add(1, Ordering::AcqRel);
        }
        if poll(SCO_WAIT, || hardware::profile(output) == Some(SCO)) {
            self.volume
                .after_entry(&HeadsetVolumes, output, Instant::now());
            std::thread::sleep(SETTLE);
            tracing::info!(
                sample_rate = hardware::sample_rate(output).unwrap_or_default(),
                "the headset switched to Stereo HFP"
            );
        } else {
            tracing::warn!(
                wait_ms = SCO_WAIT.as_millis() as u64,
                "the headset did not report Stereo HFP; opening its microphone anyway"
            );
        }
        true
    }

    fn release(&mut self, output: AudioObjectID) {
        let Some(input) = self.engaged.get(&output).map(|engaged| engaged.input) else {
            return;
        };
        if !hardware::is_alive(output) {
            self.forget(output);
            return;
        }
        // `btfo = 0` is ignored while any input IO runs. Another app's
        // microphone can hold the headset for as long as it likes, so this
        // wait is retried without a limit.
        if hardware::has_input(input) && !poll(INPUT_IDLE_WAIT, || !hardware::is_running(input)) {
            tracing::info!(
                "another app is using the headset's microphone; switching it back to A2DP later"
            );
            self.retry_later(output);
            return;
        }
        std::thread::sleep(SETTLE);
        let target = self.volume.before_release(&HeadsetVolumes, output);
        let status = hardware::set_format(output, Format::A2dp);
        if status != 0 {
            tracing::warn!(status, "the headset refused to switch back to A2DP");
            self.release_failed(output);
            return;
        }
        // Any profile but call audio means the headset left it, whether
        // for A2DP or another profile the plugin chose.
        if !poll(A2DP_WAIT, || {
            !hardware::is_alive(output)
                || hardware::profile(output).is_some_and(|profile| profile != SCO)
        }) {
            tracing::info!("the headset is still in call audio after switching back");
            self.release_failed(output);
            return;
        }
        self.remove(output);
        if hardware::profile(output) == Some(A2DP) {
            self.volume
                .after_release(&HeadsetVolumes, output, target, Instant::now());
        } else {
            self.volume.forget(output);
        }
        tracing::info!("the headset switched back from Stereo HFP");
    }

    fn retry_later(&mut self, output: AudioObjectID) {
        if let Some(engaged) = self.engaged.get_mut(&output) {
            engaged.retry_at = Some(Instant::now() + RETRY);
        }
    }

    fn release_failed(&mut self, output: AudioObjectID) {
        let Some(engaged) = self.engaged.get_mut(&output) else {
            return;
        };
        engaged.failed_releases += 1;
        if engaged.failed_releases >= RELEASE_ATTEMPTS {
            tracing::warn!(
                attempts = RELEASE_ATTEMPTS,
                "the headset would not leave Stereo HFP; leaving it as it is"
            );
            self.forget(output);
        } else {
            self.retry_later(output);
        }
    }

    fn remove(&mut self, output: AudioObjectID) {
        if self.engaged.remove(&output).is_some() {
            ENGAGED.fetch_sub(1, Ordering::AcqRel);
        }
    }

    fn forget(&mut self, output: AudioObjectID) {
        self.remove(output);
        self.volume.forget(output);
    }
}

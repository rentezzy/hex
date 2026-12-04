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
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{LazyLock, Mutex, OnceLock};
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
        reply: SyncSender<bool>,
    },
    Release {
        output: AudioObjectID,
        input: AudioObjectID,
    },
    Flush(SyncSender<()>),
}

/// Open inputs holding each headset in Stereo HFP.
static HOLDS: LazyLock<Mutex<HashMap<AudioObjectID, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static WORKER: OnceLock<Mutex<Sender<Request>>> = OnceLock::new();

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
    input: AudioObjectID,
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
            send(Request::Release {
                output: self.output,
                input: self.input,
            });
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
    if !crate::labs::airpods_high_quality() {
        return None;
    }
    let (input, output) = capable(input_uid)?;
    {
        let mut holds = holds();
        if let Some(count) = holds.get_mut(&output)
            && *count > 0
        {
            *count += 1;
            return Some(Engagement { output, input });
        }
    }
    let (reply, engaged) = mpsc::sync_channel(1);
    if !send(Request::Engage {
        output,
        input,
        reply,
    }) {
        return None;
    }
    match engaged.recv_timeout(ENGAGE_TIMEOUT) {
        Ok(true) => {
            *holds().entry(output).or_insert(0) += 1;
            Some(Engagement { output, input })
        }
        Ok(false) => None,
        Err(_) => {
            tracing::warn!("the headset did not switch to Stereo HFP in time; opening it as is");
            send(Request::Release { output, input });
            None
        }
    }
}

/// Whether the system default input is a headset this lab keeps in Stereo
/// HFP, so System default records from it instead of passing it over.
pub(crate) fn default_input_capable() -> bool {
    if !crate::labs::airpods_high_quality() {
        return false;
    }
    hardware::default_input()
        .is_some_and(|input| uid_of(input).is_some_and(|uid| capable(&uid).is_some()))
}

/// Whether Hex holds any headset in Stereo HFP right now.
pub(crate) fn engaged() -> bool {
    !holds().is_empty()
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

#[derive(Default)]
struct Worker {
    /// The headset Hex sent `btfo = 1` and has not switched back yet.
    engaged: Option<(AudioObjectID, AudioObjectID)>,
    /// When to try a release the plugin ignored again.
    retry_at: Option<Instant>,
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
                    let next = [self.retry_at, self.volume.next_tick()]
                        .into_iter()
                        .flatten()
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
        if self.retry_at.is_some_and(|at| at <= now) {
            self.retry_at = None;
            if let Some((output, input)) = self.engaged
                && !held(output)
            {
                self.release(output, input);
            }
        }
    }

    fn handle(&mut self, request: Request, requests: &Receiver<Request>) {
        match request {
            Request::Engage {
                output,
                input,
                reply,
            } => {
                let engaged = self.engage(output, input);
                let _ = reply.send(engaged);
            }
            Request::Release { output, input } => {
                self.queued.extend(requests.try_iter());
                let reengaging = self.queued.iter().any(
                    |queued| matches!(queued, Request::Engage { output: next, .. } if *next == output),
                );
                if !reengaging && !held(output) {
                    self.release(output, input);
                }
            }
            Request::Flush(reply) => {
                if let Some((output, input)) = self.engaged
                    && !held(output)
                {
                    self.release(output, input);
                }
                let _ = reply.send(());
            }
        }
    }

    fn engage(&mut self, output: AudioObjectID, input: AudioObjectID) -> bool {
        if !hardware::is_alive(output) {
            return false;
        }
        if let Some((engaged, engaged_input)) = self.engaged {
            if engaged == output {
                self.retry_at = None;
                if hardware::profile(output) == Some(SCO) {
                    return true;
                }
            } else if !held(engaged) {
                self.release(engaged, engaged_input);
            }
        }
        if hardware::profile(output) == Some(SCO)
            && self.engaged.is_none_or(|(engaged, _)| engaged != output)
        {
            tracing::info!(
                "the headset is already in call audio for another app; leaving its format alone"
            );
            return false;
        }
        if !poll(OUTPUT_IDLE_WAIT, || !hardware::is_running(output)) {
            tracing::info!(
                "the headset is playing; Stereo HFP may settle at 24 kHz until it is idle"
            );
        }
        self.volume.before_entry(&HeadsetVolumes, output);
        let status = hardware::set_format(output, Format::StereoHfp);
        if status != 0 {
            tracing::warn!(status, "the headset refused Stereo HFP");
            return false;
        }
        self.engaged = Some((output, input));
        self.retry_at = None;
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

    fn release(&mut self, output: AudioObjectID, input: AudioObjectID) {
        if self.engaged.is_none_or(|(engaged, _)| engaged != output) {
            return;
        }
        if !hardware::is_alive(output) {
            self.engaged = None;
            self.retry_at = None;
            self.volume.forget(output);
            return;
        }
        if hardware::has_input(input) && !poll(INPUT_IDLE_WAIT, || !hardware::is_running(input)) {
            tracing::info!(
                "another app is using the headset's microphone; switching it back to A2DP later"
            );
            self.retry_at = Some(Instant::now() + RETRY);
            return;
        }
        std::thread::sleep(SETTLE);
        let target = self.volume.before_release(&HeadsetVolumes, output);
        let status = hardware::set_format(output, Format::A2dp);
        if status != 0 {
            tracing::warn!(
                status,
                "the headset refused to switch back to A2DP; trying again"
            );
            self.retry_at = Some(Instant::now() + RETRY);
            return;
        }
        if !poll(A2DP_WAIT, || {
            !hardware::is_alive(output) || hardware::profile(output) == Some(A2DP)
        }) {
            tracing::info!("the headset has not reported A2DP yet; trying again");
            self.retry_at = Some(Instant::now() + RETRY);
            return;
        }
        self.engaged = None;
        self.retry_at = None;
        self.volume
            .after_release(&HeadsetVolumes, output, target, Instant::now());
        tracing::info!("the headset switched back to A2DP");
    }
}

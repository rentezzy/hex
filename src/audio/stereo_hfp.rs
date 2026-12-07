//! Labs › High-quality AirPods audio (macOS): while Hex records from a
//! headset that supports Stereo HFP (AirPods Pro 2 and later, AirPods 4),
//! the headset runs 48 kHz stereo instead of macOS's 16 kHz mono or 24 kHz
//! call audio, and goes back to A2DP music audio once Hex closes the
//! microphone.
//!
//! The switch is BTAudioHALPlugin's private `btfo` property, which Airband
//! (tangled.org/kaeden.codes/airband) also drives. The plugin's rules:
//! `btfo = 1` while the headset's output runs lands in 24 kHz Low Stereo, so
//! an engage waits for playback to pause, and settle, before it writes. A
//! dictation that cannot wait records without the switch, and the headset is
//! switched at the next pause instead; one that still settles in 24 kHz is
//! cycled `1 -> 0 -> 1` at the next pause too. `btfo = 1` is ignored while
//! the headset is already in call audio for another app, so Hex leaves that
//! call alone. `btfo = 0` is ignored while any input IO runs, so a release
//! waits for the microphone to stop, and retries while another app holds it.
//! Every transition runs in order on one worker thread, so a release always
//! finishes before the next engage, and an engage queued behind a release of
//! the same headset cancels both so back-to-back dictations do not bounce
//! the headset between profiles.

mod hardware;
mod keeper;
mod release;
mod status;
mod volume;
mod warm;
mod watch;

#[cfg_attr(test, allow(unused_imports))]
pub(crate) use warm::{WarmHold, hold_warm, warm_headset_playing};

pub(crate) use status::{Status, status};

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use objc2_core_audio::AudioObjectID;

use hardware::{A2DP, Format, SCO, uid_of};
use volume::HeadsetVolumes;

/// How long an engage outside a dictation, such as the warm hold opening,
/// waits for playback on the headset to pause before it opens the
/// microphone without the switch. A dictation never waits: Pause media only
/// pauses the player once the microphone is open.
const OUTPUT_IDLE_WAIT: Duration = Duration::from_millis(1500);
/// How long output must stay idle before `btfo = 1`, as Airband rechecks.
const OUTPUT_IDLE_SETTLE: Duration = Duration::from_millis(120);
/// When the settled sample rate is read after the switch: the link reports
/// its final rate a moment after `avcp` reads call audio.
const RATE_CHECKS: [Duration; 2] = [Duration::from_millis(350), Duration::from_millis(1050)];
/// How often a headset waiting for a pause, or stuck in 24 kHz, is looked at.
const WATCH: Duration = Duration::from_millis(100);
/// The least time between two reopens Hex asks for on one headset.
const REOPEN_SPACING: Duration = Duration::from_secs(5);
/// How many reopens Hex asks for on a headset that waits for a pause before
/// it stops asking until the headset switches or Hex opens it afresh.
const REOPEN_ASKS: u32 = 3;
/// How often engaged headsets' profile and rate are read again, so the
/// status follows a headset macOS takes out of Stereo HFP.
const AUDIT: Duration = Duration::from_secs(3);
/// How many times a headset that settles in 24 kHz is switched again before
/// Hex leaves it there, as Airband tries its recovery once.
const LOW_STEREO_RECOVERIES: u32 = 1;
/// How long the plugin may take to report call audio after `btfo = 1`.
const SCO_WAIT: Duration = Duration::from_millis(1500);
const SETTLE: Duration = Duration::from_millis(60);
/// How long a release waits for input IO to stop before `btfo = 0`.
const INPUT_IDLE_WAIT: Duration = Duration::from_millis(300);
/// How long the plugin may take to report A2DP after `btfo = 0`.
const A2DP_WAIT: Duration = Duration::from_millis(1000);
/// How long a bounced headset rests in A2DP before it is switched again, so
/// macOS has put its media level back.
const A2DP_SETTLE: Duration = Duration::from_millis(500);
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
    .saturating_add(OUTPUT_IDLE_SETTLE)
    .saturating_add(A2DP_WAIT)
    .saturating_add(INPUT_IDLE_WAIT)
    .saturating_add(A2DP_WAIT)
    // A stale-call-audio bounce: its own wait for A2DP, and the rest after.
    .saturating_add(A2DP_WAIT)
    .saturating_add(A2DP_SETTLE)
    .saturating_add(Duration::from_millis(500));

enum Request {
    Engage {
        output: AudioObjectID,
        input: AudioObjectID,
        cancelled: Arc<AtomicBool>,
        reply: SyncSender<Option<Engagement>>,
    },
    Release(AudioObjectID),
    /// An input that opened without the switch closed.
    Unwatch(AudioObjectID),
    /// Hold a Bluetooth headset's input warm: `(input, output)`.
    #[cfg_attr(test, allow(dead_code))]
    Warm(AudioObjectID, Option<AudioObjectID>),
    Unwarm(AudioObjectID),
    /// Switch every headset no input holds back to A2DP.
    Flush(SyncSender<()>),
    /// Quitting: let go of every warm hold too, then flush.
    Shutdown(SyncSender<()>),
}

/// Who holds a headset in call audio that Hex didn't switch.
enum CallAudio {
    /// Nobody now: it left call audio.
    Left,
    OtherApp,
    Hex,
}

/// What an engage did.
enum Outcome {
    /// The headset is in Stereo HFP for this input.
    Held,
    /// Playback kept the headset busy, or macOS has Stereo HFP turned off
    /// (`blocked`); the input opens without the switch, and the headset is
    /// switched at the next pause it is allowed.
    Waiting {
        blocked: bool,
    },
    Refused,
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
/// on a headset, after its stream stopped, switches it back to A2DP. An
/// input that opened while playback kept the headset busy carries a waiting
/// one instead, which only keeps the headset watched for the next pause.
pub(crate) struct Engagement {
    output: AudioObjectID,
    waiting: bool,
}

impl Engagement {
    fn hold(output: AudioObjectID) -> Self {
        *holds().entry(output).or_insert(0) += 1;
        Self {
            output,
            waiting: false,
        }
    }

    fn waiting(output: AudioObjectID) -> Self {
        Self {
            output,
            waiting: true,
        }
    }

    /// Whether this input holds its headset in Stereo HFP.
    pub(crate) fn holds(&self) -> bool {
        !self.waiting
    }
}

impl Drop for Engagement {
    fn drop(&mut self) {
        if self.waiting {
            send(Request::Unwatch(self.output));
            return;
        }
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

/// The headset behind an input UID when it supports Stereo HFP, whether or
/// not macOS allows it right now: `(input, output)`.
fn supported(input_uid: &str) -> Option<(AudioObjectID, AudioObjectID)> {
    let input = hardware::device_for_uid(input_uid)?;
    let output = hardware::paired_output(input, input_uid)?;
    hardware::stereo_hfp_supported(output).then_some((input, output))
}

/// The same headset, only while macOS allows Stereo HFP for it.
fn capable(input_uid: &str) -> Option<(AudioObjectID, AudioObjectID)> {
    supported(input_uid).filter(|&(_, output)| hardware::stereo_hfp_allowed(output))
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
    let (input, output) = supported(input_uid)?;
    {
        let mut holds = holds();
        if let Some(count) = holds.get_mut(&output)
            && *count > 0
        {
            *count += 1;
            return Some(Engagement {
                output,
                waiting: false,
            });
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
        return !lab
            || input_uid.and_then(capable).is_some_and(|(_, output)| {
                LOW_STEREO
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .contains(&output)
            });
    }
    lab && input_uid.is_some_and(|uid| capable(uid).is_some())
}

/// Headsets the worker found settled in 24 kHz, whose holding inputs reopen
/// at the next pause.
static LOW_STEREO: LazyLock<Mutex<std::collections::HashSet<AudioObjectID>>> =
    LazyLock::new(|| Mutex::new(std::collections::HashSet::new()));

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

/// Before quitting: lets go of every warm hold and waits up to `deadline`
/// for the headsets to switch back to A2DP.
pub(crate) fn shutdown(deadline: Duration) {
    if WORKER.get().is_none() {
        return;
    }
    let (reply, flushed) = mpsc::sync_channel(1);
    if send(Request::Shutdown(reply)) {
        let _ = flushed.recv_timeout(deadline);
    }
}

/// A headset Hex sent `btfo = 1` and has not switched back yet.
struct Engaged {
    input: AudioObjectID,
    /// When to try a release the plugin ignored again.
    retry_at: Option<Instant>,
    /// Releases the plugin refused or that left the headset in call audio.
    failed_releases: u32,
    /// When to read the settled sample rate.
    rate_checks: VecDeque<Instant>,
    /// The headset settled in 24 kHz Low Stereo, so it is switched again at
    /// the next pause in playback.
    low_stereo: bool,
    /// The sample rate it last settled at.
    rate: f64,
}

/// A headset whose switch waits for a pause in playback: one a dictation
/// opened without the switch, or one stuck in 24 kHz.
#[derive(Default)]
struct Watched {
    idle_since: Option<Instant>,
    /// Open inputs using the headset without the switch.
    inputs: usize,
    /// macOS has Stereo HFP turned off for it; it waits for macOS to allow
    /// it again as well as for a pause.
    blocked: bool,
}

#[derive(Default)]
struct Worker {
    engaged: HashMap<AudioObjectID, Engaged>,
    /// Headsets an open input uses without the switch, waiting for a pause.
    waiting: HashMap<AudioObjectID, Watched>,
    /// Reopen bookkeeping for headsets stuck in 24 kHz.
    low_stereo: HashMap<AudioObjectID, Watched>,
    /// How often each headset was switched again for settling in 24 kHz.
    recoveries: HashMap<AudioObjectID, u32>,
    /// Reopens asked for each waiting headset since it last switched,
    /// kept across the reopens themselves so they stay spaced and bounded.
    asks: HashMap<AudioObjectID, (u32, Instant)>,
    /// When engaged headsets' profile and rate are read again.
    next_audit: Option<Instant>,
    /// Warm holds, by headset input.
    warm: HashMap<AudioObjectID, warm::Warm>,
    /// Headsets a stale-call-audio bounce failed to free, not bounced again.
    stuck: std::collections::HashSet<AudioObjectID>,
    volume: volume::Guard,
    queued: VecDeque<Request>,
}

/// The least rate that counts as High Stereo, as Airband reads it.
const HIGH_STEREO: f64 = 44_100.0;

/// Low Stereo is call audio's 24 kHz mode; 16 kHz is mono, which macOS
/// picks while it has Stereo HFP turned off, and a new switch won't help.
fn is_low_stereo(rate: f64) -> bool {
    rate > 16_000.0 && rate < 44_100.0
}

/// Whether nothing else would be disturbed by reopening a headset now: no
/// dictation is capturing and no meeting is recording.
fn may_reopen() -> bool {
    !crate::audio::recording_environment::capture_active() && !crate::meeting::recording()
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

/// Whether the headset's output is idle enough for `btfo = 1`. Idle output
/// passes at once. Output that plays fails at once while a dictation starts,
/// and otherwise waits up to [`OUTPUT_IDLE_WAIT`] for it to stop and stay
/// stopped for [`OUTPUT_IDLE_SETTLE`], as Airband rechecks after a pause.
fn output_idle(output: AudioObjectID, cancelled: &AtomicBool) -> bool {
    if !hardware::is_running(output) {
        return true;
    }
    if crate::audio::recording_environment::capture_active() {
        return false;
    }
    let deadline = Instant::now() + OUTPUT_IDLE_WAIT;
    let mut idle_since: Option<Instant> = None;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return false;
        }
        let now = Instant::now();
        if hardware::is_running(output) {
            idle_since = None;
        } else if now.saturating_duration_since(*idle_since.get_or_insert(now))
            >= OUTPUT_IDLE_SETTLE
        {
            return true;
        }
        if now >= deadline {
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
                        .flat_map(|engaged| {
                            engaged
                                .retry_at
                                .into_iter()
                                .chain(engaged.rate_checks.front().copied())
                        })
                        .chain(self.volume.next_tick())
                        .chain(
                            (!self.engaged.is_empty() || !self.warm.is_empty())
                                .then(|| self.next_audit.unwrap_or_else(Instant::now)),
                        )
                        .chain(
                            (!self.waiting.is_empty()
                                || !self.low_stereo.is_empty()
                                || self.warm.values().any(warm::Warm::pending))
                            .then(|| Instant::now() + WATCH),
                        )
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
            self.publish_status();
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
        self.check_rates(now);
        self.audit(now);
        self.watch_warm(now);
        self.watch(now);
        self.publish_status();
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
                let engagement = match self.engage(output, input, &cancelled) {
                    Outcome::Held => Some(Engagement::hold(output)),
                    Outcome::Waiting { blocked } => {
                        let watched = self.waiting.entry(output).or_default();
                        watched.inputs += 1;
                        watched.blocked |= blocked;
                        Some(Engagement::waiting(output))
                    }
                    Outcome::Refused => None,
                };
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
                // A headset stuck in 24 kHz must leave call audio before
                // the engage queued behind this, which is the point of its
                // reopen.
                let cycling = self
                    .engaged
                    .get(&output)
                    .is_some_and(|engaged| engaged.low_stereo);
                if (cycling || !reengaging) && !held(output) {
                    self.release(output);
                }
            }
            Request::Unwatch(output) => {
                if let Some(watched) = self.waiting.get_mut(&output) {
                    watched.inputs = watched.inputs.saturating_sub(1);
                    if watched.inputs == 0 {
                        self.waiting.remove(&output);
                    }
                }
            }
            Request::Warm(input, output) => self.warm(input, output),
            Request::Unwarm(input) => self.unwarm(input),
            Request::Shutdown(reply) => {
                self.unwarm_all();
                self.flush();
                let _ = reply.send(());
            }
            Request::Flush(reply) => {
                self.flush();
                let _ = reply.send(());
            }
        }
    }

    /// Switches every headset no input holds back to A2DP.
    fn flush(&mut self) {
        {
            let unheld: Vec<AudioObjectID> = self
                .engaged
                .keys()
                .copied()
                .filter(|&output| !held(output))
                .collect();
            for output in unheld {
                self.release(output);
            }
        }
    }

    fn engage(
        &mut self,
        output: AudioObjectID,
        input: AudioObjectID,
        cancelled: &AtomicBool,
    ) -> Outcome {
        if !hardware::is_alive(output) {
            self.forget(output);
            return Outcome::Refused;
        }
        if self
            .engaged
            .get(&output)
            .is_some_and(|engaged| engaged.low_stereo)
            && !held(output)
        {
            // Its reopen: `0` first, so the `1` below lands on idle output.
            self.release(output);
        }
        if let Some(engaged) = self.engaged.get_mut(&output) {
            engaged.retry_at = None;
            if hardware::profile(output) == Some(SCO) {
                engaged.rate = hardware::sample_rate(output).unwrap_or(engaged.rate);
                return Outcome::Held;
            }
        }
        if !hardware::stereo_hfp_allowed(output) {
            tracing::info!(
                "macOS has Stereo HFP turned off for the headset, usually for a Bluetooth LE mouse or keyboard it can't share the radio with; recording in call audio and switching once it's allowed"
            );
            return Outcome::Waiting { blocked: true };
        }
        if hardware::profile(output) != Some(SCO) {
            self.stuck.remove(&output);
        }
        if !self.engaged.contains_key(&output) && hardware::profile(output) == Some(SCO) {
            match self.left_call_audio(output, input, cancelled) {
                CallAudio::Left => {}
                CallAudio::OtherApp => {
                    tracing::info!(
                        "the headset is in call audio for another app; leaving its format alone"
                    );
                    return Outcome::Refused;
                }
                CallAudio::Hex => {
                    tracing::info!(
                        "Hex's own earlier stream still holds the headset in call audio; switching at the next pause"
                    );
                    return Outcome::Waiting { blocked: false };
                }
            }
        }
        let idle = output_idle(output, cancelled);
        if cancelled.load(Ordering::Acquire) {
            return Outcome::Refused;
        }
        if !idle {
            tracing::info!(
                "the headset is playing; recording without the switch and switching at the next pause"
            );
            return Outcome::Waiting { blocked: false };
        }
        self.volume.before_entry(&HeadsetVolumes, output);
        let status = hardware::set_format(output, Format::StereoHfp);
        if status != 0 {
            tracing::warn!(status, "the headset refused Stereo HFP");
            return Outcome::Refused;
        }
        if self
            .engaged
            .insert(
                output,
                Engaged {
                    input,
                    retry_at: None,
                    failed_releases: 0,
                    rate_checks: VecDeque::new(),
                    low_stereo: false,
                    rate: 0.0,
                },
            )
            .is_none()
        {
            ENGAGED.fetch_add(1, Ordering::AcqRel);
        }
        if poll(SCO_WAIT, || hardware::profile(output) == Some(SCO)) {
            let now = Instant::now();
            self.volume.after_entry(&HeadsetVolumes, output, now);
            if let Some(engaged) = self.engaged.get_mut(&output) {
                engaged.rate_checks = RATE_CHECKS.iter().map(|&after| now + after).collect();
            }
            std::thread::sleep(SETTLE);
            let rate = hardware::sample_rate(output).unwrap_or_default();
            if let Some(engaged) = self.engaged.get_mut(&output) {
                engaged.rate = rate;
            }
            self.asks.remove(&output);
            tracing::info!(sample_rate = rate, "the headset switched to Stereo HFP");
        } else {
            tracing::warn!(
                wait_ms = SCO_WAIT.as_millis() as u64,
                "the headset did not report Stereo HFP; opening its microphone anyway"
            );
        }
        Outcome::Held
    }

    /// Whose call audio holds a headset Hex didn't switch. Another app's
    /// call keeps recording from it. Hex's own stream that still runs (a
    /// replacement opens before the stream it replaces stops) is Hex's, and
    /// the switch waits for the next pause. Hex's own stream that just
    /// closed lets it go a moment later. A headset that stays in call audio
    /// with nobody recording is a stale link: it is switched back once, as
    /// upstream's Keep AirPods in stereo bounces it, and one that still stays
    /// counts as another app's from then on. Anything that can't be read
    /// counts as another app's, so Hex never fights it.
    fn left_call_audio(
        &mut self,
        output: AudioObjectID,
        input: AudioObjectID,
        cancelled: &AtomicBool,
    ) -> CallAudio {
        let own = std::process::id() as i32;
        let read =
            || uid_of(input).and_then(|uid| crate::microphone_activity::input_recorders(&uid).ok());
        let Some(recorders) = read() else {
            return CallAudio::OtherApp;
        };
        if recorders.iter().any(|&pid| pid != own) {
            return CallAudio::OtherApp;
        }
        if recorders.contains(&own) {
            return CallAudio::Hex;
        }
        // Bounced once already and still there: no second wait.
        if self.stuck.contains(&output) {
            return CallAudio::OtherApp;
        }
        if poll(A2DP_WAIT, || hardware::profile(output) != Some(SCO)) {
            return CallAudio::Left;
        }
        self.stuck.insert(output);
        // Still nobody's, and nothing runs its input, which `btfo = 0` would
        // wait for: a recorder that started during the wait keeps its call.
        if cancelled.load(Ordering::Acquire)
            || hardware::is_running(input)
            || read().is_none_or(|recorders| !recorders.is_empty())
        {
            return CallAudio::OtherApp;
        }
        tracing::info!(
            "the headset stayed in call audio with nobody recording; switching it back once"
        );
        if hardware::set_format(output, Format::A2dp) == 0
            && poll(A2DP_WAIT, || {
                !hardware::is_alive(output) || hardware::profile(output) == Some(A2DP)
            })
            && hardware::is_alive(output)
        {
            // macOS puts the media level back a moment after A2DP returns,
            // before the volume guard reads it for the switch.
            std::thread::sleep(A2DP_SETTLE);
            self.stuck.remove(&output);
            return CallAudio::Left;
        }
        tracing::info!("the headset stayed in call audio after the bounce; leaving it as it is");
        CallAudio::OtherApp
    }

    fn remove(&mut self, output: AudioObjectID) {
        if self.engaged.remove(&output).is_some() {
            ENGAGED.fetch_sub(1, Ordering::AcqRel);
        }
        self.low_stereo.remove(&output);
    }

    fn forget(&mut self, output: AudioObjectID) {
        self.remove(output);
        self.recoveries.remove(&output);
        self.asks.remove(&output);
        self.stuck.remove(&output);
        self.volume.forget(output);
    }
}

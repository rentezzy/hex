use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::*;
use crate::app_settings::RecordingAudioBehavior;
use crate::audio::recording_environment::{Effect, RecordingEnvironmentController};
use crate::audio::{
    AudioInput, CaptureInstant, Opened, RecoveringAudioInput, RecoveringAudioInputEvent, Transport,
};
use crate::dictation::{MINIMUM_HOLD_DURATION, POST_RELEASE_TAIL};
use crate::suppression::PendingInputEvents;

use super::super::{CaptureKind, CaptureSlot, Command, DictationAudio, Owner};

fn capture_time() -> CaptureInstant {
    CaptureInstant::from_nanos(60_000_000_000)
}

#[test]
fn turning_stereo_off_releases_idle_stream_even_with_keep_warm() {
    let (mut owner, _) = owner_with_transport(
        Transport::Bluetooth,
        true,
        RecordingEnvironmentController::for_test(),
    );
    owner.bluetooth_policy.set_keep_warm_for_test(Some(true));
    owner.bluetooth_policy.stereo_enabled = Some(true);
    owner.reconcile_input_at(Instant::now());
    assert!(
        !owner.input.is_open(),
        "old stereo admission must be dropped"
    );
    assert!(
        !owner.input.is_opening(),
        "a warm headset is held by its keeper, not a reopened stream"
    );
}

#[test]
fn turning_stereo_off_defers_stream_close_until_capture_finishes() {
    let (mut owner, _) = owner_with_transport(
        Transport::Bluetooth,
        true,
        RecordingEnvironmentController::for_test(),
    );
    owner.bluetooth_policy.set_keep_warm_for_test(Some(true));
    owner.bluetooth_policy.stereo_enabled = Some(true);
    owner.slot = CaptureSlot::Recording {
        kind: CaptureKind::Hotkey,
    };
    owner.reconcile_input_at(Instant::now());
    assert!(owner.input.is_open());
    owner.slot = CaptureSlot::Idle;
    owner.reconcile_input_at(Instant::now());
    assert!(!owner.input.is_open());
}

fn owner_with_transport(
    transport: Transport,
    open: bool,
    environment: RecordingEnvironmentController,
) -> (Owner, DictationAudio) {
    let (mut input, opened) = RecoveringAudioInput::pending_for_test();
    let (mut stream, samples) = AudioInput::channel_for_test();
    std::mem::forget(samples);
    stream.device_name = "Test microphone".into();
    stream.transport = transport;
    input.set_transport_for_test(transport);
    if open {
        opened
            .send((0, Ok(Opened::Input(Box::new(stream)))))
            .unwrap();
        assert!(matches!(
            input.recv_timeout(Duration::ZERO, true),
            RecoveringAudioInputEvent::Reopened
        ));
    } else {
        input.close();
        input.set_transport_for_test(transport);
    }
    let (owner, audio) = Owner::new(
        input,
        "Test microphone".into(),
        environment,
        PendingInputEvents::default(),
        false,
        None,
    );
    std::mem::forget(opened);
    audio.state.recovering.store(false, Ordering::Release);
    (owner, audio)
}

fn control<T>(owner: &mut Owner, command: impl FnOnce(SyncSender<T>) -> Command) -> T {
    let (reply, response) = mpsc::sync_channel(1);
    assert!(owner.handle(command(reply)));
    response.recv_timeout(Duration::from_secs(2)).unwrap()
}

fn record_utterance(owner: &mut Owner, start_at: CaptureInstant) -> CaptureInstant {
    assert!(control(owner, |reply| Command::Start {
        at: start_at,
        kind: CaptureKind::Hotkey,
        reply,
    }));
    let intentional_at = start_at + MINIMUM_HOLD_DURATION;
    owner.handle_input(RecoveringAudioInputEvent::Chunk {
        samples: vec![0.25; 19_200],
        captured_through: start_at + Duration::from_millis(400),
    });
    let _ = control(owner, |reply| Command::BecomeIntentional {
        at: intentional_at,
        reply,
    });
    let release_at = start_at + Duration::from_millis(500);
    owner.handle_input(RecoveringAudioInputEvent::Chunk {
        samples: vec![0.25; 19_200],
        captured_through: release_at + POST_RELEASE_TAIL + Duration::from_millis(40),
    });
    release_at
}

#[test]
fn bluetooth_input_starts_closed_while_idle_and_opens_on_press() {
    let (input, resolved_name) =
        open_initial_input(None, 0, None, false, |_, _| Some("Wireless Headset".into()));
    assert!(!input.is_open());
    assert!(!input.is_opening());
    assert!(!input.is_recovering());
    assert!(input.is_bluetooth());
    assert_eq!(resolved_name.as_deref(), Some("Wireless Headset"));

    let (mut owner, audio) = Owner::new(
        input,
        resolved_name.unwrap(),
        RecordingEnvironmentController::for_test(),
        PendingInputEvents::default(),
        false,
        None,
    );
    let now = Instant::now();
    owner.reconcile_input_at(now);
    assert!(!owner.input.is_active(), "idle Bluetooth never auto-opens");
    assert!(!audio.is_open());
    assert!(!audio.is_recovering());
    assert!(audio.is_bluetooth());
    assert_eq!(audio.device_name(), "Wireless Headset");

    // Pressing the hotkey enters PendingCapture and opens on demand.
    assert!(control(&mut owner, |reply| Command::Start {
        at: capture_time(),
        kind: CaptureKind::Hotkey,
        reply,
    }));
    assert!(matches!(owner.slot, CaptureSlot::Pending(_)));
    assert!(owner.input.is_opening());
}

#[test]
fn bluetooth_quiet_finish_lingers_twenty_seconds_and_burst_resets_deadline() {
    let (mut owner, audio) = owner_with_transport(
        Transport::Bluetooth,
        true,
        RecordingEnvironmentController::for_test(),
    );
    owner
        .bluetooth_policy
        .set_output_probe_for_test(|| Some(false));

    let t0_capture = capture_time();
    let release_1 = record_utterance(&mut owner, t0_capture);
    let finish_1 = control(&mut owner, |reply| Command::Finish {
        at: release_1,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    assert!(matches!(finish_1, Finish::Transcribe(_)));

    let t0 = Instant::now();
    owner.reconcile_input_at(t0);
    assert!(
        owner.input.is_open(),
        "quiet system holds 20 s burst window"
    );
    assert!(audio.is_open());

    // Still warm at +12 s: a back-to-back dictation starts in 0 ms on Recording
    // (not Pending) and resets the 20 s burst deadline when it finishes.
    owner.reconcile_input_at(t0 + Duration::from_secs(12));
    assert!(owner.input.is_open());

    let t1_capture = t0_capture + Duration::from_secs(12);
    assert!(control(&mut owner, |reply| Command::Start {
        at: t1_capture,
        kind: CaptureKind::Hotkey,
        reply,
    }));
    assert!(
        matches!(owner.slot, CaptureSlot::Recording { .. }),
        "follow-up dictation within 20 s starts immediately on warm stream"
    );
    owner.reconcile_input_at(t0 + Duration::from_secs(25));
    assert!(
        owner.input.is_open(),
        "active capture never closes mid-speech"
    );

    let release_2 = t1_capture + Duration::from_millis(500);
    owner.handle_input(RecoveringAudioInputEvent::Chunk {
        samples: vec![0.25; 38_400],
        captured_through: release_2 + POST_RELEASE_TAIL + Duration::from_millis(40),
    });
    let _ = control(&mut owner, |reply| Command::Finish {
        at: release_2,
        tail: POST_RELEASE_TAIL,
        reply,
    });

    let ended_2 = Instant::now();
    owner.reconcile_input_at(ended_2);
    owner.reconcile_input_at(ended_2 + Duration::from_secs(19));
    assert!(owner.input.is_open(), "still open before 20 s expires");

    owner.reconcile_input_at(ended_2 + BLUETOOTH_BURST_WINDOW);
    assert!(!owner.input.is_open(), "closes cleanly once 20 s elapses");
    assert!(!audio.is_open());
    assert!(!audio.is_recovering());
    assert!(audio.is_bluetooth());
}

#[test]
fn bluetooth_closes_at_zero_seconds_when_other_audio_plays_or_starts_during_burst() {
    let playing = Arc::new(AtomicBool::new(true));
    let probe_playing = playing.clone();
    let (mut owner, audio) = owner_with_transport(
        Transport::Bluetooth,
        true,
        RecordingEnvironmentController::for_test(),
    );
    owner
        .bluetooth_policy
        .set_output_probe_for_test(move || Some(probe_playing.load(Ordering::SeqCst)));

    let release = record_utterance(&mut owner, capture_time());
    let finish = control(&mut owner, |reply| Command::Finish {
        at: release,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    assert!(matches!(finish, Finish::Transcribe(_)));
    assert!(
        !owner.input.is_open(),
        "active output closes Bluetooth immediately at 0 s"
    );
    assert!(!audio.is_open());

    // Now test music starting 3 s into a quiet 20 s burst window.
    let (mut owner, audio) = owner_with_transport(
        Transport::Bluetooth,
        true,
        RecordingEnvironmentController::for_test(),
    );
    playing.store(false, Ordering::SeqCst);
    let probe_playing = playing.clone();
    owner
        .bluetooth_policy
        .set_output_probe_for_test(move || Some(probe_playing.load(Ordering::SeqCst)));

    let release = record_utterance(&mut owner, capture_time());
    let _ = control(&mut owner, |reply| Command::Finish {
        at: release,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    let t0 = Instant::now();
    owner.reconcile_input_at(t0);
    assert!(owner.input.is_open());

    playing.store(true, Ordering::SeqCst);
    owner.reconcile_input_at(t0 + Duration::from_secs(3));
    assert!(
        !owner.input.is_open(),
        "music starting during the burst window closes Bluetooth on the next poll"
    );
    assert!(!audio.is_open());
}

#[test]
fn bluetooth_closes_stream_before_resuming_paused_media() {
    let sequence: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
    let open_flag: Arc<Mutex<Option<DictationAudio>>> = Arc::new(Mutex::new(None));

    let env_seq = sequence.clone();
    let env_audio = open_flag.clone();
    let (resumed_tx, resumed_rx) = mpsc::sync_channel(1);
    let environment = RecordingEnvironmentController::for_test_behavior(
        RecordingAudioBehavior::PauseMedia,
        move |effect, _| {
            struct Guard {
                effect: Effect,
                seq: Arc<Mutex<Vec<&'static str>>>,
                audio: Arc<Mutex<Option<DictationAudio>>>,
                resumed: mpsc::SyncSender<()>,
            }
            impl Drop for Guard {
                fn drop(&mut self) {
                    if self.effect == Effect::Pause {
                        let bt_open = self
                            .audio
                            .lock()
                            .unwrap()
                            .as_ref()
                            .is_some_and(DictationAudio::is_open);
                        self.seq.lock().unwrap().push(if bt_open {
                            "resume_while_bt_open"
                        } else {
                            "resume_after_bt_closed"
                        });
                        let _ = self.resumed.send(());
                    }
                }
            }
            if effect == Effect::Pause {
                env_seq.lock().unwrap().push("pause_held");
            }
            Guard {
                effect,
                seq: env_seq.clone(),
                audio: env_audio.clone(),
                resumed: resumed_tx.clone(),
            }
        },
        |_| true,
    );

    let (mut owner, audio) = owner_with_transport(Transport::Bluetooth, true, environment);
    owner
        .bluetooth_policy
        .set_output_probe_for_test(|| Some(false));
    *open_flag.lock().unwrap() = Some(audio);

    let start_at = capture_time();
    assert!(control(&mut owner, |reply| Command::Start {
        at: start_at,
        kind: CaptureKind::Hotkey,
        reply,
    }));
    owner.handle_input(RecoveringAudioInputEvent::Chunk {
        samples: vec![0.25; 19_200],
        captured_through: start_at + Duration::from_millis(400),
    });
    assert!(control(&mut owner, |reply| Command::BecomeIntentional {
        at: start_at + MINIMUM_HOLD_DURATION,
        reply,
    }));

    // Deliver the tail chunk only during Finish's drain_tail, proving Pause stays
    // held across drain_tail and resumes strictly after Bluetooth closes.
    let release_at = start_at + Duration::from_millis(500);
    owner.handle_input(RecoveringAudioInputEvent::Chunk {
        samples: vec![0.25; 19_200],
        captured_through: release_at + POST_RELEASE_TAIL + Duration::from_millis(40),
    });

    let finish = control(&mut owner, |reply| Command::Finish {
        at: release_at,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    assert!(matches!(finish, Finish::Transcribe(_)));
    assert!(
        !owner.input.is_open(),
        "Bluetooth closed at 0 s on PauseMedia"
    );

    resumed_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("PauseMedia guard dropped");
    assert_eq!(
        *sequence.lock().unwrap(),
        vec!["pause_held", "resume_after_bt_closed"]
    );
}

#[test]
fn pause_media_setting_with_nothing_playing_keeps_twenty_second_bluetooth_burst() {
    let environment = RecordingEnvironmentController::for_test_behavior(
        RecordingAudioBehavior::PauseMedia,
        |_, _| (),
        |_| false,
    );
    let (mut owner, _audio) = owner_with_transport(Transport::Bluetooth, true, environment);
    owner
        .bluetooth_policy
        .set_output_probe_for_test(|| Some(false));

    let release = record_utterance(&mut owner, capture_time());
    let finish = control(&mut owner, |reply| Command::Finish {
        at: release,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    assert!(matches!(finish, Finish::Transcribe(_)));
    assert!(
        owner.input.is_open(),
        "when PauseMedia found nothing playing, quiet Bluetooth still holds its 20 s burst"
    );
}

#[test]
fn built_in_and_usb_microphones_are_completely_unchanged() {
    for transport in [Transport::BuiltIn, Transport::Other, Transport::Virtual] {
        let environment = RecordingEnvironmentController::for_test_behavior(
            RecordingAudioBehavior::PauseMedia,
            |_, _| (),
            |_| true,
        );
        let (mut owner, audio) = owner_with_transport(transport, true, environment);
        owner
            .bluetooth_policy
            .set_output_probe_for_test(|| Some(true));

        assert!(!audio.is_bluetooth(), "{transport:?}");
        assert!(audio.is_open(), "{transport:?}");

        let release = record_utterance(&mut owner, capture_time());
        let finish = control(&mut owner, |reply| Command::Finish {
            at: release,
            tail: POST_RELEASE_TAIL,
            reply,
        });
        assert!(matches!(finish, Finish::Transcribe(_)));

        // Even with PauseMedia active, external audio playing, and 1 hour of
        // idle time, Built-In and USB microphones stay warm indefinitely!
        let t0 = Instant::now();
        for elapsed_secs in [0, 20, 60, 3_600] {
            owner.reconcile_input_at(t0 + Duration::from_secs(elapsed_secs));
            assert!(
                owner.input.is_open(),
                "{transport:?} closed at {elapsed_secs}s"
            );
            assert!(audio.is_open(), "{transport:?}");
        }

        // With release_while_idle + a 30-minute Labs linger window, non-Bluetooth
        // keeps the full 30-minute window rather than Bluetooth's 20 s cap.
        owner.release_while_idle = true;
        owner.linger.keep_open_for_test(Duration::from_secs(1_800));
        owner.reconcile_input_at(t0 + Duration::from_secs(3_600));
        owner.reconcile_input_at(t0 + Duration::from_secs(3_600 + 25));
        assert!(
            owner.input.is_open(),
            "{transport:?} was capped to Bluetooth's 20 s window"
        );
        owner.reconcile_input_at(t0 + Duration::from_secs(3_600 + 1_800));
        assert!(!owner.input.is_open(), "{transport:?}");
    }
}

#[test]
fn airpods_high_quality_without_warm_mic_closes_the_headset_as_dictation_ends() {
    let (mut owner, audio) = owner_with_transport(
        Transport::Bluetooth,
        true,
        RecordingEnvironmentController::for_test(),
    );
    owner
        .bluetooth_policy
        .set_output_probe_for_test(|| Some(false));
    owner.bluetooth_policy.set_keep_warm_for_test(Some(false));
    owner.bluetooth_policy.set_stereo_hfp_for_test(Some(true));

    let release = record_utterance(&mut owner, capture_time());
    let finish = control(&mut owner, |reply| Command::Finish {
        at: release,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    assert!(matches!(finish, Finish::Transcribe(_)));
    owner.reconcile_input_at(Instant::now());
    assert!(
        !owner.input.is_open(),
        "no 20 s burst window holds the headset out of A2DP"
    );
    assert!(!audio.is_open());
    assert!(audio.is_bluetooth());

    assert!(control(&mut owner, |reply| Command::Start {
        at: capture_time() + Duration::from_secs(5),
        kind: CaptureKind::Hotkey,
        reply,
    }));
    assert!(
        owner.input.is_opening(),
        "the next press opens the headset again"
    );
}

#[test]
fn a_headset_hex_has_not_switched_keeps_the_twenty_second_burst() {
    let (mut owner, _audio) = owner_with_transport(
        Transport::Bluetooth,
        true,
        RecordingEnvironmentController::for_test(),
    );
    owner
        .bluetooth_policy
        .set_output_probe_for_test(|| Some(false));
    owner.bluetooth_policy.set_keep_warm_for_test(Some(false));
    owner.bluetooth_policy.set_stereo_hfp_for_test(Some(false));

    let release = record_utterance(&mut owner, capture_time());
    let _ = control(&mut owner, |reply| Command::Finish {
        at: release,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    owner.reconcile_input_at(Instant::now());
    assert!(owner.input.is_open());
}

fn warm_owner(environment: RecordingEnvironmentController) -> (Owner, DictationAudio) {
    let (mut owner, audio) = owner_with_transport(Transport::Bluetooth, true, environment);
    owner.bluetooth_policy.set_keep_warm_for_test(Some(true));
    owner.bluetooth_policy.set_fake_warm_for_test();
    owner
        .bluetooth_policy
        .set_output_probe_for_test(|| Some(false));
    (owner, audio)
}

#[test]
fn a_warm_headset_starts_closed_and_is_held_by_its_keeper() {
    let lookup_called = Arc::new(AtomicBool::new(false));
    let flag = lookup_called.clone();
    let (input, name) = open_initial_input_with(
        Some("Hex nonexistent Bluetooth test mic"),
        0,
        None,
        false,
        true,
        move |_, _| {
            flag.store(true, Ordering::SeqCst);
            Some("Wireless Headset".into())
        },
    );
    assert!(lookup_called.load(Ordering::SeqCst));
    assert!(!input.is_active(), "no stream opens for a warm headset");
    assert_eq!(name.as_deref(), Some("Wireless Headset"));

    let (mut owner, audio) = warm_owner(RecordingEnvironmentController::for_test());
    let release = record_utterance(&mut owner, capture_time());
    let finish = control(&mut owner, |reply| Command::Finish {
        at: release,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    assert!(matches!(finish, Finish::Transcribe(_)));
    let t0 = Instant::now();
    for elapsed in [0, 20, 60, 3_600] {
        owner.reconcile_input_at(t0 + Duration::from_secs(elapsed));
        assert!(
            !owner.input.is_active(),
            "the stream closes, so macOS shows no microphone in use ({elapsed} s)"
        );
        assert!(
            owner.bluetooth_policy.warm_held_for_test(),
            "the keeper holds the headset warm ({elapsed} s)"
        );
    }
    assert!(!audio.is_open());

    assert!(control(&mut owner, |reply| Command::Start {
        at: capture_time() + Duration::from_secs(3_600),
        kind: CaptureKind::Hotkey,
        reply,
    }));
    assert!(
        owner.input.is_opening(),
        "a press opens the stream on the warm link"
    );
    control(&mut owner, |reply| Command::Cancel { reply });

    owner.bluetooth_policy.set_keep_warm_for_test(Some(false));
    owner.reconcile_input_at(t0 + Duration::from_secs(3_601));
    assert!(
        !owner.bluetooth_policy.warm_held_for_test(),
        "turning warm off lets go"
    );

    owner.bluetooth_policy.set_keep_warm_for_test(Some(true));
    owner.reconcile_input_at(t0 + Duration::from_secs(3_602));
    assert!(owner.bluetooth_policy.warm_held_for_test());
    assert!(!owner.input.is_active(), "turning warm on opens no stream");

    assert!(owner.handle(Command::SetAway(true)));
    owner.reconcile_input_at(t0 + Duration::from_secs(3_603));
    assert!(!owner.bluetooth_policy.warm_held_for_test(), "away lets go");
    assert!(owner.handle(Command::SetAway(false)));
    owner.reconcile_input_at(t0 + Duration::from_secs(3_604));
    assert!(
        owner.bluetooth_policy.warm_held_for_test(),
        "back holds it again"
    );
}

#[test]
fn a_warm_headset_never_opens_a_stream_while_idle() {
    use std::sync::atomic::AtomicUsize;

    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_for_opener = attempts.clone();
    let mut input = RecoveringAudioInput::with_stream_opener_for_test(None, move || {
        attempts_for_opener.fetch_add(1, Ordering::SeqCst);
        Err(color_eyre::eyre::eyre!("AirPods are in their closed case"))
    });
    input.set_transport_for_test(Transport::Bluetooth);
    let (mut owner, audio) = Owner::new(
        input,
        "Wireless Headset".into(),
        RecordingEnvironmentController::for_test(),
        PendingInputEvents::default(),
        false,
        None,
    );
    owner.bluetooth_policy.set_keep_warm_for_test(Some(true));
    owner.bluetooth_policy.set_fake_warm_for_test();
    for _ in 0..5 {
        owner.reconcile_input();
    }
    assert!(!owner.input.is_opening());
    assert!(!audio.is_recovering());
    assert_eq!(attempts.load(Ordering::SeqCst), 0);
    assert!(owner.bluetooth_policy.warm_held_for_test());
}

#[test]
fn a_warm_headset_closes_its_stream_before_resuming_paused_media() {
    let sequence: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
    let open_flag: Arc<Mutex<Option<DictationAudio>>> = Arc::new(Mutex::new(None));
    let env_seq = sequence.clone();
    let env_audio = open_flag.clone();
    let (resumed_tx, resumed_rx) = mpsc::sync_channel(1);
    let environment = RecordingEnvironmentController::for_test_behavior(
        RecordingAudioBehavior::PauseMedia,
        move |effect, _| {
            struct Guard {
                effect: Effect,
                seq: Arc<Mutex<Vec<&'static str>>>,
                audio: Arc<Mutex<Option<DictationAudio>>>,
                resumed: mpsc::SyncSender<()>,
            }
            impl Drop for Guard {
                fn drop(&mut self) {
                    if self.effect == Effect::Pause {
                        let bt_open = self
                            .audio
                            .lock()
                            .unwrap()
                            .as_ref()
                            .is_some_and(DictationAudio::is_open);
                        self.seq.lock().unwrap().push(if bt_open {
                            "resume_while_bt_open"
                        } else {
                            "resume_after_bt_closed"
                        });
                        let _ = self.resumed.send(());
                    }
                }
            }
            if effect == Effect::Pause {
                env_seq.lock().unwrap().push("pause_held");
            }
            Guard {
                effect,
                seq: env_seq.clone(),
                audio: env_audio.clone(),
                resumed: resumed_tx.clone(),
            }
        },
        |_| true,
    );
    let (mut owner, audio) = warm_owner(environment);
    owner.release_while_idle = true;
    *open_flag.lock().unwrap() = Some(audio);

    let release = record_utterance(&mut owner, capture_time());
    let finish = control(&mut owner, |reply| Command::Finish {
        at: release,
        tail: POST_RELEASE_TAIL,
        reply,
    });
    assert!(matches!(finish, Finish::Transcribe(_)));
    assert!(!owner.input.is_open());
    owner.reconcile_input_at(Instant::now());
    assert!(owner.bluetooth_policy.warm_held_for_test());
    resumed_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("PauseMedia guard dropped");
    assert_eq!(
        *sequence.lock().unwrap(),
        vec!["pause_held", "resume_after_bt_closed"]
    );
}

#[test]
fn the_warm_timeout_lets_the_headset_go_and_returning_holds_it_again() {
    let away = Arc::new(AtomicBool::new(false));
    let probe_away = away.clone();
    let (mut owner, _audio) = warm_owner(RecordingEnvironmentController::for_test());
    owner.bluetooth_policy.set_warm_probe_for_test(move || {
        let idle = if probe_away.load(Ordering::Acquire) {
            Duration::from_secs(3600)
        } else {
            Duration::from_secs(1)
        };
        (idle, false)
    });
    let now = Instant::now();
    owner.reconcile_input_at(now);
    assert!(owner.bluetooth_policy.warm_held_for_test());

    away.store(true, Ordering::Release);
    owner.reconcile_input_at(now + Duration::from_secs(2));
    assert!(
        !owner.bluetooth_policy.warm_held_for_test(),
        "away past the warm timeout with nothing playing lets the headset go"
    );

    away.store(false, Ordering::Release);
    owner.reconcile_input_at(now + Duration::from_secs(4));
    assert!(owner.bluetooth_policy.warm_held_for_test());
    assert!(!owner.input.is_active());
}

#[test]
fn playback_keeps_a_warm_headset_held_however_long_the_person_is_away() {
    let (mut owner, _audio) = warm_owner(RecordingEnvironmentController::for_test());
    owner
        .bluetooth_policy
        .set_warm_probe_for_test(|| (Duration::from_secs(3600), true));
    owner.reconcile_input_at(Instant::now());
    assert!(owner.bluetooth_policy.warm_held_for_test());
}

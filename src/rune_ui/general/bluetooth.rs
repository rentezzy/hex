//! General › Advanced › Bluetooth audio: keeping headsets out of call
//! audio, High-quality AirPods audio and the warm headset microphone
//! (macOS), and a live note on what High-quality AirPods audio is doing.

use super::*;
use crate::app_settings::BLUETOOTH_WARM_TIMEOUT_MINUTES;

/// What the card's status note says, read from the audio owner while the
/// card shows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::rune_ui) enum Note {
    #[default]
    Quiet,
    BlockedByMacos,
    WaitingForPlayback,
    LowStereo,
}

impl Note {
    fn copy(self) -> Option<&'static str> {
        match self {
            Note::Quiet => None,
            Note::BlockedByMacos => Some(tr(
                "macOS turned off high-quality AirPods audio. A Bluetooth mouse or keyboard it can't share the radio with usually causes this",
            )),
            Note::WaitingForPlayback => {
                Some(tr("Switching to high-quality audio when playback pauses"))
            }
            Note::LowStereo => Some(tr(
                "AirPods are at 24 kHz. Hex switches them to 48 kHz at the next pause",
            )),
        }
    }
}

/// The card's rows. The avoid-Bluetooth row works everywhere; the rest
/// need the `bluetooth_audio` capability.
pub(in crate::rune_ui) fn rows(ui: &Ui, p: Paint, layer: &mut Vec<El>) -> Vec<CardRow> {
    let settings = &ui.settings;
    let mut rows = vec![avoid_row(ui, p)];
    if !ui.platform.caps.bluetooth_audio {
        return rows;
    }
    rows.push(
        icon_toggle_row(
            p,
            "airpods-high-quality",
            &WAVE,
            tr("High-quality AirPods audio"),
            tr("Keeps AirPods Pro 2, AirPods 4, and later in 48 kHz stereo instead of call quality while Hex uses their microphone"),
            settings.airpods_high_quality,
            |ui: &mut Ui| {
                let enabled = !ui.settings.airpods_high_quality;
                ui.update(|settings| settings.airpods_high_quality = enabled);
            },
        )
        .into(),
    );
    rows.push(
        icon_toggle_row(
            p,
            "keep-bluetooth-mic-warm",
            &MIC,
            tr("Keep Bluetooth microphone warm"),
            tr("Keeps a Bluetooth headset's microphone open between dictations so recording starts right away"),
            settings.keep_bluetooth_mic_warm,
            |ui: &mut Ui| {
                let enabled = !ui.settings.keep_bluetooth_mic_warm;
                ui.update(|settings| settings.keep_bluetooth_mic_warm = enabled);
            },
        )
        .into(),
    );
    rows.push(folding(
        "bluetooth-warm-timeout-fold",
        settings
            .keep_bluetooth_mic_warm
            .then(|| timeout_row(ui, p, layer)),
    ));
    if let Some(copy) = ui.bluetooth_note.copy() {
        rows.push(note("bluetooth-status", copy, p.muted()).into());
    }
    rows
}

fn avoid_row(ui: &Ui, p: Paint) -> CardRow {
    icon_toggle_row(
        p,
        "avoid-bluetooth-microphone",
        &BLUETOOTH,
        if ui.platform.caps.os == super::super::platform::Os::Macos {
            tr("Use the Mac's microphone instead of Bluetooth")
        } else {
            tr("Use another microphone instead of Bluetooth")
        },
        tr("Keeps AirPods and other headsets out of call-quality audio"),
        ui.settings.avoid_bluetooth_microphone,
        |ui: &mut Ui| {
            let enabled = !ui.settings.avoid_bluetooth_microphone;
            ui.update(|settings| settings.avoid_bluetooth_microphone = enabled);
        },
    )
    .into()
}

fn timeout_label(minutes: u32) -> String {
    if minutes == 0 {
        tr("Never").to_owned()
    } else {
        tr_fill("{} min", &minutes.to_string())
    }
}

fn timeout_row(ui: &Ui, p: Paint, layer: &mut Vec<El>) -> CardRow {
    let key = "bluetooth-warm-timeout";
    let title = tr("Warm timeout");
    let selected = BLUETOOTH_WARM_TIMEOUT_MINUTES
        .iter()
        .position(|minutes| *minutes == ui.settings.bluetooth_warm_timeout_minutes)
        .unwrap_or(1);
    let control = quiet_select(
        ui,
        p,
        Menu::Pick(key),
        format!("{key}-control"),
        title,
        BLUETOOTH_WARM_TIMEOUT_MINUTES
            .iter()
            .map(|minutes| timeout_label(*minutes))
            .collect(),
        selected,
        |ui: &mut Ui, index| {
            if let Some(minutes) = BLUETOOTH_WARM_TIMEOUT_MINUTES.get(index).copied() {
                ui.update(|settings| settings.bluetooth_warm_timeout_minutes = minutes);
            }
        },
        layer,
    );
    icon_row(
        p,
        key,
        &TIMER,
        title,
        Some(tr("Lets the headset go back to music audio after this long away from the keyboard and mouse with nothing playing")),
        control,
    )
    .into()
}

/// Reads High-quality AirPods audio's status while the card shows in a
/// visible window; the window's tick brings the next read. Scenes keep the
/// note their fixture set. True when the note changed.
pub(in crate::rune_ui) fn poll(ui: &mut Ui, on_screen: bool) -> bool {
    if !(ui.platform.caps.bluetooth_audio
        && ui.live()
        && on_screen
        && ui.pane == Pane::General
        && !ui.labs_open
        && advanced_open(ui, Pane::General))
    {
        return false;
    }
    let note = read();
    let changed = note != ui.bluetooth_note;
    ui.bluetooth_note = note;
    changed
}

#[cfg(target_os = "macos")]
fn read() -> Note {
    use crate::audio::stereo_hfp::{Status, status};
    match status() {
        Status::Off | Status::Idle | Status::Active { .. } => Note::Quiet,
        Status::BlockedByMacos => Note::BlockedByMacos,
        Status::WaitingForPlayback => Note::WaitingForPlayback,
        Status::LowStereo => Note::LowStereo,
    }
}

#[cfg(not(target_os = "macos"))]
fn read() -> Note {
    Note::Quiet
}

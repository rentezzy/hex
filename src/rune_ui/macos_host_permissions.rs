//! The macOS host's permission reads: four TCC round trips on the main
//! thread each, so they run every refresh only while something waits on an
//! answer, and otherwise every [`PERMISSION_IDLE_REFRESH`]. Annotate's
//! Screen Recording read follows the same cadence.

use std::time::Instant;

use super::{MacHost, PERMISSION_IDLE_REFRESH, PlatformState, stale_slot, update};
use crate::desktop::onboarding::{PermissionKind, PermissionState, StalePermissionTracker};

impl MacHost {
    /// Whether this refresh rereads permissions: something waits on one or
    /// the idle refresh is due. Starts the next idle interval when it does.
    pub(super) fn permissions_due(&mut self, state: &PlatformState) -> bool {
        if !self.watching_permissions(state) && Instant::now() < self.permissions_at {
            return false;
        }
        self.permissions_at = Instant::now() + PERMISSION_IDLE_REFRESH;
        true
    }

    /// True while something waits on a permission answer: a row asking for
    /// one is shown (an ask or a stale grant is followed only there, so one
    /// left unanswered doesn't keep polling), its guide floats beside System
    /// Settings, Hex is bringing itself back from System Settings or
    /// resetting one, or dictation's own permissions are still missing.
    fn watching_permissions(&self, state: &PlatformState) -> bool {
        !state.permissions_shown.is_empty()
            || state.permissions.microphone != PermissionState::Ready
            || state.permissions.accessibility != PermissionState::Ready
            || self.returning.is_pending()
            || self.resetting.iter().any(|&resetting| resetting)
            || [
                PermissionKind::Accessibility,
                PermissionKind::SystemAudio,
                PermissionKind::ScreenRecording,
            ]
            .into_iter()
            .any(crate::desktop::permission_guide::active)
    }

    /// Rereads every permission (TCC round trips on the main thread) and
    /// follows what changed: asked rows, guides, and the return from System
    /// Settings.
    pub(super) fn refresh_permissions(&mut self, state: &mut PlatformState) -> bool {
        let mut changed = false;
        let permissions = crate::desktop::onboarding::status_with_transcription_model(
            state.permissions.transcription_model,
        );
        let system_audio = crate::meeting::system_audio_ready();
        changed |= update(&mut state.permissions, permissions);
        changed |= update(&mut state.system_audio, system_audio);
        // Below 27.3 there is no marker to read or clear, so neither the stat
        // nor the removal runs.
        if state.accessibility_split {
            if state.accessibility_restart_done
                && permissions.accessibility == PermissionState::Ready
            {
                // The grant is in: a later revocation may spend another restart.
                crate::desktop::onboarding::clear_post_event_restart();
            }
            changed |= update(
                &mut state.accessibility_restart_done,
                crate::desktop::onboarding::post_event_restart_recorded(),
            );
        }
        // A Screen Recording guide has nothing left to point at once Hex can
        // record, or knows it must restart to: the guide's own preflight
        // keeps the answer it read at launch, so the read that saw the grant
        // closes it. It is watched while it shows, like the pane's row.
        let screen_recording_guide =
            crate::desktop::permission_guide::active(PermissionKind::ScreenRecording);
        let screen_access = if screen_recording_guide
            || state
                .permissions_shown
                .contains(&PermissionKind::ScreenRecording)
        {
            crate::capture_host::screen_access_watched()
        } else {
            crate::capture_host::screen_access()
        };
        if screen_recording_guide
            && crate::desktop::permission_guide::screen_recording_answered(screen_access)
        {
            crate::desktop::permission_guide::close(PermissionKind::ScreenRecording);
        }
        let asked_len = state.permissions_asked.len();
        state.permissions_asked.retain(|kind| match kind {
            PermissionKind::Microphone => permissions.microphone != PermissionState::Ready,
            PermissionKind::Accessibility => permissions.accessibility != PermissionState::Ready,
            PermissionKind::SystemAudio => !system_audio,
            PermissionKind::ScreenRecording => {
                screen_access == crate::capture_host::ScreenAccess::Off
            }
        });
        changed |= state.permissions_asked.len() != asked_len;
        let now = Instant::now();
        let focus = (self.returning.is_pending()
            || self.stale.iter().any(StalePermissionTracker::is_waiting))
        .then(crate::desktop::permission_guide::settings_focus)
        .unwrap_or_default();
        let mut next_stale = Vec::new();
        for (kind, untrusted) in [
            (
                PermissionKind::Accessibility,
                matches!(
                    permissions.accessibility,
                    PermissionState::NeedsRequest | PermissionState::NeedsSettings
                ),
            ),
            (PermissionKind::SystemAudio, !system_audio),
            (PermissionKind::ScreenRecording, {
                screen_access == crate::capture_host::ScreenAccess::Off
            }),
        ] {
            let Some(slot) = stale_slot(kind) else {
                continue;
            };
            if !untrusted && self.stale[slot].is_waiting() {
                self.returning.note_granted(now);
            }
            if !self.resetting[slot] && self.stale[slot].poll(now, untrusted, focus) {
                next_stale.push(kind);
            }
        }
        if self.returning.poll(now, focus) {
            tracing::info!("permission granted in System Settings; bringing Hex back");
            crate::macos_rune::bring_window_forward();
        }
        changed |= update(&mut state.permissions_stale, next_stale);
        changed
    }
}

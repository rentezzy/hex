//! Saving the settings the window shows: committing a change through the
//! host, and the text fields' drafts that save once typing pauses.

use std::time::Instant;

use super::{DRAFT_DELAY, Drafts, Service, Ui, meetings};
use crate::app_settings::AppSettings;

impl Ui {
    pub(super) fn commit(&mut self, mut candidate: AppSettings) -> bool {
        let submitted = candidate.clone();
        match &mut self.service {
            Service::Live(backend) => match backend.save(&self.settings, &candidate) {
                Ok(saved) => candidate = saved,
                Err(error) => {
                    self.error = Some(format!("{error:#}"));
                    return false;
                }
            },
            Service::Fixture(_) => self.saved += 1,
            Service::Pending(_) => {}
        }
        self.error = None;
        if candidate.vocabulary != submitted.vocabulary {
            self.vocabulary.reload(&candidate.vocabulary);
        }
        self.lab_store.rebase_labs(&submitted.labs, &candidate.labs);
        self.meetings.radar_terms.rebase(
            &submitted.labs.meeting_radar_terms,
            &candidate.labs.meeting_radar_terms,
        );
        #[cfg(hex_capture)]
        self.annotate_clipboard.rebase(
            &submitted.capture.clipboard_template,
            &candidate.capture.clipboard_template,
        );
        self.settings = candidate;
        self.modes.committed(&self.settings);
        self.vocabulary.committed();
        self.draft_since = None;
        self.settings_changed();
        true
    }

    /// Meetings turned off forgets its view: turning it back on lists the
    /// recordings.
    pub(super) fn settings_changed(&mut self) {
        self.post_process
            .follow(&self.settings.dictation_processing.post_process);
        if !meetings::available(self) {
            self.meetings.view = meetings::View::Recordings;
        }
    }

    /// The settings with every text field's current text applied.
    pub(super) fn drafted(&self) -> AppSettings {
        self.drafted_inner(true)
    }

    pub(super) fn drafted_inner(&self, check_all: bool) -> AppSettings {
        let mut candidate = self.settings.clone();
        self.modes.project(&mut candidate);
        if (check_all || self.vocabulary.drafts_dirty)
            && !self.vocabulary.matches_saved(&self.settings.vocabulary)
        {
            candidate.vocabulary = self.vocabulary.project();
        }
        self.lab_store.project(&mut candidate);
        self.post_process.project(&mut candidate);
        if let Some(terms) = self.meetings.radar_terms.project() {
            candidate.labs.meeting_radar_terms = terms;
        }
        #[cfg(hex_capture)]
        if let Some(template) = self.annotate_clipboard.project() {
            candidate.capture.clipboard_template = template;
        }
        candidate
    }

    /// Which editors hold typing the saved settings don't have yet.
    pub(super) fn drafts(&self) -> Drafts {
        let settings = &self.settings;
        let mut modes = settings.clone();
        self.modes.project(&mut modes);
        Drafts {
            modes: modes.dictation_processing != settings.dictation_processing,
            vocabulary: self.vocabulary.drafts_dirty
                && !self.vocabulary.matches_saved(&settings.vocabulary),
            labs: self.lab_store.drafts(settings),
        }
    }

    /// Saves text-field edits once typing pauses for [`DRAFT_DELAY`].
    pub(super) fn save_drafts(&mut self, now: Instant) -> bool {
        let candidate = self.drafted_inner(false);
        if candidate == self.settings {
            self.draft_since = None;
            return false;
        }
        let since = *self.draft_since.get_or_insert(now);
        if now.duration_since(since) < DRAFT_DELAY {
            return false;
        }
        self.commit(candidate)
    }

    /// Saves pending text-field edits now (leaving a pane or a mode). False
    /// when a save failed, with `error` saying why.
    pub(super) fn flush_drafts(&mut self) -> bool {
        let candidate = self.drafted_inner(true);
        candidate == self.settings || self.commit(candidate)
    }
}

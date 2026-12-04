//! What a finished annotation copies (`capture.clipboard_template`) and the
//! hex-annotate skill to copy by hand. Hex never writes the skill anywhere
//! from here: the person pastes it where their agent reads skills.

use rune::{El, TextEdit, row};
use rune_kit::TextInput;

use super::super::Ui;
use super::super::controls::{ButtonKind, METRICS, Paint, button, icon_row, note};
use super::super::icons::{BOOK, TERMINAL};
use crate::capture_host::clipboard_text::{DEFAULT_TEMPLATE, PLACEHOLDERS};
use crate::desktop::i18n::{tr, tr_fill};

/// The template field's typing, saved when it pauses like other drafts.
#[derive(Default)]
pub(in crate::rune_ui) struct TemplateDraft {
    pub(in crate::rune_ui) edit: TextEdit,
    synced: bool,
    /// Copy was just pressed for the skill.
    skill_copied: bool,
}

impl TemplateDraft {
    pub(in crate::rune_ui) fn sync(&mut self, saved: &str) {
        if self.synced && self.edit.text == saved {
            return;
        }
        self.edit = TextEdit::new(saved.to_owned());
        self.synced = true;
    }

    /// Adopts a template saved elsewhere unless the field holds typing.
    pub(in crate::rune_ui) fn rebase(&mut self, before: &str, after: &str) {
        if self.synced && self.edit.text == after {
            return;
        }
        if !self.synced || self.edit.text == before {
            self.sync(after);
        }
    }

    pub(in crate::rune_ui) fn reset_copied(&mut self) {
        self.skill_copied = false;
    }

    pub(in crate::rune_ui) fn project(&self) -> Option<String> {
        self.synced.then(|| self.edit.text.clone())
    }

    pub(in crate::rune_ui) fn dirty(&self, saved: &str) -> bool {
        self.synced && self.edit.text != saved
    }
}

/// The template field, what it can name, and the skill's copy row.
pub(super) fn rows(ui: &Ui, p: Paint) -> Vec<El> {
    let draft = &ui.annotate_clipboard;
    let field = TextInput::new(&draft.edit)
        .label(tr("Clipboard text"))
        .placeholder(DEFAULT_TEMPLATE)
        .width(Some(METRICS.copy_w))
        .on_edit(|ui: &mut Ui| {
            ui.annotate_clipboard.synced = true;
            ui.annotate_clipboard.skill_copied = false;
            &mut ui.annotate_clipboard.edit
        })
        .build(p.k)
        .key("capture-clipboard-template");
    let names = PLACEHOLDERS
        .iter()
        .map(|name| format!("{{{name}}}"))
        .collect::<Vec<_>>()
        .join(" ");
    let copied = draft.skill_copied;
    vec![
        icon_row(
            p,
            "capture-clipboard",
            &TERMINAL,
            tr("Clipboard text"),
            Some(tr("What a finished annotation copies")),
            field,
        ),
        note(
            "capture-clipboard-placeholders",
            &tr_fill("Placeholders: {}", &names),
            p.muted(),
        ),
        icon_row(
            p,
            "capture-skill",
            &BOOK,
            tr("Annotation skill"),
            Some(tr("Give it to any agent that reads your annotations")),
            row().key("controls").center_y().child(button(
                p,
                "capture-skill-copy",
                if copied { tr("Copied") } else { tr("Copy") },
                ButtonKind::Secondary,
                |ui: &mut Ui, tx| {
                    tx.copy(crate::agent_install::SKILL.replace("\r\n", "\n"));
                    ui.annotate_clipboard.skill_copied = true;
                },
            )),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_follows_saves_until_typed_into() {
        let mut draft = TemplateDraft::default();
        assert_eq!(draft.project(), None);
        draft.sync("a {path}");
        draft.rebase("a {path}", "b {url}");
        assert_eq!(draft.project().as_deref(), Some("b {url}"));
        draft.edit = TextEdit::new("typed".to_owned());
        assert!(draft.dirty("b {url}"));
        draft.rebase("b {url}", "c");
        assert_eq!(draft.project().as_deref(), Some("typed"));
    }

    #[test]
    fn self_save_rebase_keeps_cursor_position() {
        let mut draft = TemplateDraft::default();
        draft.sync("hello {path}");
        draft.edit.anchor = 5;
        draft.edit.focus = 5;
        draft.rebase("hello {path}", "hello {path}");
        assert_eq!((draft.edit.anchor, draft.edit.focus), (5, 5));
        draft.sync("hello {path}");
        assert_eq!((draft.edit.anchor, draft.edit.focus), (5, 5));
    }
}

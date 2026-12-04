//! What a finished annotation copies (`capture.clipboard_template`) and the
//! hex-annotate skill to inspect and copy by hand. Hex never writes the skill
//! anywhere from here: the person pastes it where their agent reads skills.

use rune::{El, TextEdit, col, row, text};
use rune_kit::TextArea;

use super::super::Ui;
use super::super::controls::{ButtonKind, DESCRIPTION, METRICS, Paint, button, folds, icon_row};
use super::super::icons::{BOOK, TERMINAL};
use crate::capture_host::clipboard_text::{DEFAULT_TEMPLATE, PLACEHOLDERS};
use crate::desktop::i18n::{tr, tr_fill};

/// Max height for the inline scrollable `SKILL.md` viewer inside the card.
const SKILL_PREVIEW_MAX_H: f32 = 260.0;
const SKILL_PREVIEW_PAD: f32 = 12.0;

/// The template field's typing, saved when it pauses like other drafts.
#[derive(Default)]
pub(in crate::rune_ui) struct TemplateDraft {
    pub(in crate::rune_ui) edit: TextEdit,
    synced: bool,
    /// Copy was just pressed for the skill.
    skill_copied: bool,
    /// Inline collapsible preview of the bundled `SKILL.md` is open.
    pub(in crate::rune_ui) skill_open: bool,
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

/// The multiline template editor, its placeholders, and the skill's
/// collapsible inline viewer + copy row.
pub(super) fn rows(ui: &Ui, p: Paint) -> Vec<El> {
    let draft = &ui.annotate_clipboard;
    let field = TextArea::new(&draft.edit)
        .label(tr("Clipboard text"))
        .placeholder(DEFAULT_TEMPLATE)
        .rows(3)
        .width(None)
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
    let template_row = col()
        .key("capture-clipboard")
        .px(METRICS.row_px)
        .py(12.0)
        .gap(8.0)
        .child(
            row()
                .key("header")
                .center_y()
                .gap(METRICS.icon_lead - METRICS.icon)
                .child(
                    rune::icon(&TERMINAL, METRICS.icon)
                        .color(p.k.c.icon_base)
                        .key("icon")
                        .a11y_hidden(),
                )
                .child(
                    col()
                        .key("copy")
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(tr("Clipboard text")).font(p.k.ty.ui).color(p.text()))
                        .child(
                            text(tr("What a finished annotation copies"))
                                .font(DESCRIPTION)
                                .color(p.muted())
                                .wrap(),
                        ),
                ),
        )
        .child(field)
        .child(
            text(tr_fill("Placeholders: {}", &names))
                .key("capture-clipboard-placeholders")
                .font(DESCRIPTION)
                .color(p.muted())
                .wrap(),
        );

    let copied = draft.skill_copied;
    let skill_open = draft.skill_open;
    let skill_row = icon_row(
        p,
        "capture-skill",
        &BOOK,
        tr("Annotation skill"),
        Some(tr("Give it to any agent that reads your annotations")),
        row()
            .key("controls")
            .center_y()
            .gap(8.0)
            .child(button(
                p,
                "capture-skill-toggle",
                if skill_open { tr("Hide") } else { tr("Show") },
                ButtonKind::Secondary,
                |ui: &mut Ui, _| {
                    ui.annotate_clipboard.skill_open = !ui.annotate_clipboard.skill_open;
                },
            ))
            .child(button(
                p,
                "capture-skill-copy",
                if copied { tr("Copied") } else { tr("Copy") },
                ButtonKind::Secondary,
                |ui: &mut Ui, tx| {
                    tx.copy(crate::agent_install::SKILL.replace("\r\n", "\n"));
                    ui.annotate_clipboard.skill_copied = true;
                },
            )),
    );

    let skill_body = skill_open.then(|| {
        let content = crate::agent_install::SKILL.replace("\r\n", "\n");
        col()
            .key("capture-skill-preview")
            .px(METRICS.row_px)
            .pb(SKILL_PREVIEW_PAD)
            .child(
                col()
                    .key("capture-skill-scroll")
                    .fill(p.k.c.layer_01)
                    .radius(p.k.radius.md)
                    .border(p.hair, p.k.c.border_weak)
                    .max_h(SKILL_PREVIEW_MAX_H)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(
                        col()
                            .key("capture-skill-content")
                            .px(SKILL_PREVIEW_PAD)
                            .py(SKILL_PREVIEW_PAD)
                            .child(
                                text(&content)
                                    .key("capture-skill-text")
                                    .font(p.k.ty.mono)
                                    .color(p.muted())
                                    .wrap(),
                            ),
                    ),
            )
            .transition(folds())
    });

    // Keep the skill row and its collapsible preview inside one card row so no
    // hairline separator splits the header from the expanded viewer.
    let skill_group = col().key("capture-skill-group").child(skill_row).child(
        col()
            .key("capture-skill-fold")
            .clip_soft(0.0)
            .children(skill_body),
    );

    vec![template_row, skill_group]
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

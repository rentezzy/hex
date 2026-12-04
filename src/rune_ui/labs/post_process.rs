//! Labs › Post-process with your own model's card while on: the model and
//! endpoint host it sends to, and Set up… for the sheet with every knob.

use rune::{El, row, text};

use super::super::Ui;
use super::super::controls::Paint;
use super::super::lists::small_button;
use crate::desktop::i18n::tr;

pub(super) fn body(ui: &Ui, p: Paint) -> El {
    let backend = &ui.settings.labs.post_process_backend;
    let host = crate::net::host(&backend.endpoint);
    let target = match backend.model.trim() {
        "" => host,
        model => format!("{model} · {host}"),
    };
    row()
        .key("post-process")
        .gap(8.0)
        .center_y()
        .child(
            text(target)
                .key("target")
                .font(p.description())
                .color(p.muted())
                .grow(1.0)
                .shrink()
                .truncate(),
        )
        .child(small_button(
            p,
            "post-process-set-up",
            tr("Set up…"),
            |ui: &mut Ui, _| super::super::post_process::open(ui),
        ))
}

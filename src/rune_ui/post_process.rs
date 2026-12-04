//! Labs › Post-process with your own model's sheet: a preset, the endpoint,
//! model, and API key, the thinking switch, temperature, token cap, and
//! timeout, then the prompt. Every field is a draft until Save, so a
//! half-typed URL never reaches a dictation; Cancel drops it.

use rune::{El, TextEdit, col, text};
use rune_kit::{SegmentedControl, TextArea, TextInput};

use super::controls::{
    ButtonKind, METRICS, ModalWidth, Paint, button, button_enabled, card, described_row,
    modal_panel, modal_scroll_body, modal_sheet, segmented, setting_row,
};
use super::lists::inline_slider;
use super::{Modal, Ui};
use crate::app_settings::{
    POST_PROCESS_MAX_TEMPERATURE, POST_PROCESS_MAX_TOKENS, POST_PROCESS_TIMEOUT_MS,
    PostProcessBackend, Preset, Temperature, Thinking,
};
use crate::desktop::i18n::tr;

/// How wide a one-line field is beside its row's title.
const FIELD_WIDTH: f32 = 260.0;
/// How wide a number field is.
const NUMBER_WIDTH: f32 = 96.0;
const SLIDER_WIDTH: f32 = 160.0;

/// The sheet's drafts.
#[derive(Default)]
pub(super) struct PostProcessSheet {
    endpoint: TextEdit,
    model: TextEdit,
    api_key: TextEdit,
    prompt: TextEdit,
    max_tokens: TextEdit,
    timeout: TextEdit,
    temperature: f64,
    thinking: Thinking,
}

impl PostProcessSheet {
    fn load(&mut self, backend: &PostProcessBackend) {
        self.endpoint = TextEdit::new(backend.endpoint.clone());
        self.model = TextEdit::new(backend.model.clone());
        self.api_key = TextEdit::new(backend.api_key.clone()).secure();
        self.prompt = TextEdit::new(backend.prompt.clone());
        self.max_tokens = TextEdit::new(backend.max_tokens.to_string());
        self.timeout = TextEdit::new(seconds(backend.timeout_ms));
        self.temperature = backend.temperature.get();
        self.thinking = backend.thinking;
    }

    /// The backend the drafts describe, or `None` while a field is invalid.
    fn backend(&self) -> Option<PostProcessBackend> {
        let backend = PostProcessBackend {
            endpoint: self.endpoint.text.trim().to_owned(),
            model: self.model.text.trim().to_owned(),
            api_key: self.api_key.text.trim().to_owned(),
            prompt: self.prompt.text.clone(),
            temperature: Temperature::from(self.temperature),
            max_tokens: max_tokens(&self.max_tokens.text)?,
            thinking: self.thinking,
            timeout_ms: timeout_ms(&self.timeout.text)?,
        };
        let url = crate::dictation::post_process::chat_url(&backend.endpoint).ok()?;
        crate::dictation::post_process::validate_api_key(&backend.api_key).ok()?;
        if !backend.api_key.is_empty() && !crate::dictation::post_process::allows_api_key(&url) {
            return None;
        }
        Some(backend)
    }
}

/// `ms` as seconds, without a trailing ".0".
fn seconds(ms: u32) -> String {
    let seconds = f64::from(ms) / 1000.0;
    if seconds.fract() == 0.0 {
        format!("{seconds:.0}")
    } else {
        format!("{seconds}")
    }
}

/// A token cap typed as a whole number; empty is 0, the server's choice.
fn max_tokens(typed: &str) -> Option<u32> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Some(0);
    }
    typed
        .parse::<u32>()
        .ok()
        .filter(|tokens| *tokens <= POST_PROCESS_MAX_TOKENS)
}

/// A timeout typed in seconds, within the allowed range.
fn timeout_ms(typed: &str) -> Option<u32> {
    let seconds = typed.trim().replace(',', ".").parse::<f64>().ok()?;
    let ms = (seconds * 1000.0).round();
    let (least, most) = POST_PROCESS_TIMEOUT_MS;
    (ms.is_finite() && ms >= f64::from(least) && ms <= f64::from(most)).then_some(ms as u32)
}

/// Opens the sheet with the saved settings in its fields.
pub(super) fn open(ui: &mut Ui) {
    ui.open_modal(Modal::PostProcess);
    let saved = ui.settings.labs.post_process_backend.clone();
    ui.post_process.load(&saved);
}

pub(super) fn close(ui: &mut Ui) {
    ui.close_modal_if(Modal::PostProcess);
}

/// Drops the draft fields (including any typed API key) when the sheet closes.
pub(super) fn on_close(ui: &mut Ui) {
    ui.post_process = PostProcessSheet::default();
}

/// Saves the drafts, then closes; an invalid field keeps the sheet open.
fn save(ui: &mut Ui) {
    let Some(backend) = ui.post_process.backend() else {
        return;
    };
    if ui.settings.labs.post_process_backend == backend
        || ui.update(|settings| settings.labs.post_process_backend = backend)
    {
        close(ui);
    }
}

/// Fills every field but the API key from `preset`.
fn choose_preset(ui: &mut Ui, preset: Preset) {
    let key = ui.post_process.api_key.text.clone();
    ui.post_process.load(&preset.backend(&key));
}

pub(super) fn modal(ui: &Ui, p: Paint) -> [El; 2] {
    let sheet = &ui.post_process;
    let preset = max_tokens(&sheet.max_tokens.text)
        .zip(timeout_ms(&sheet.timeout.text))
        .and_then(|(max_tokens, timeout_ms)| {
            PostProcessBackend {
                endpoint: sheet.endpoint.text.trim().to_owned(),
                model: sheet.model.text.trim().to_owned(),
                api_key: sheet.api_key.text.trim().to_owned(),
                prompt: sheet.prompt.text.clone(),
                temperature: Temperature::from(sheet.temperature),
                max_tokens,
                thinking: sheet.thinking,
                timeout_ms,
            }
            .preset()
        });
    let preset_labels: Vec<&str> = Preset::ALL.iter().map(|preset| preset.name()).collect();
    let preset_index =
        preset.and_then(|chosen| Preset::ALL.iter().position(|preset| *preset == chosen));
    let parsed_endpoint = crate::dictation::post_process::chat_url(&sheet.endpoint.text);
    let endpoint_problem = parsed_endpoint.is_err();
    let api_key_chars_problem =
        crate::dictation::post_process::validate_api_key(&sheet.api_key.text).is_err();
    let api_key_http_problem = !sheet.api_key.text.trim().is_empty()
        && parsed_endpoint
            .as_ref()
            .is_ok_and(|url| !crate::dictation::post_process::allows_api_key(url));
    let api_key_problem = api_key_chars_problem || api_key_http_problem;
    let tokens_problem = max_tokens(&sheet.max_tokens.text).is_none();
    let timeout_problem = timeout_ms(&sheet.timeout.text).is_none();

    let connection = card(
        p,
        "connection",
        vec![
            setting_row(
                p,
                "preset",
                tr("Preset"),
                None,
                SegmentedControl::new(&preset_labels, preset_index)
                    .fit()
                    .on_pick(|ui, index, _| {
                        if let Some(preset) = Preset::ALL.get(index) {
                            choose_preset(ui, *preset);
                        }
                    })
                    .build(p.k)
                    .key("preset-choice")
                    .role("segmented"),
            ),
            described_row(
                p,
                "endpoint",
                tr("Endpoint"),
                Some(if endpoint_problem {
                    (tr("Enter an http or https URL").to_owned(), p.danger())
                } else {
                    (tr("OpenAI-compatible base URL").to_owned(), p.muted())
                }),
                field(&sheet.endpoint, tr("Endpoint"), FIELD_WIDTH)
                    .invalid(endpoint_problem)
                    .placeholder("http://127.0.0.1:8080/v1")
                    .on_edit(|ui: &mut Ui| &mut ui.post_process.endpoint)
                    .build(p.k)
                    .key("endpoint-field"),
            ),
            setting_row(
                p,
                "model",
                tr("Model"),
                Some(tr("Left out when empty")),
                field(&sheet.model, tr("Model"), FIELD_WIDTH)
                    .placeholder("s1-mini")
                    .on_edit(|ui: &mut Ui| &mut ui.post_process.model)
                    .build(p.k)
                    .key("model-field"),
            ),
            described_row(
                p,
                "api-key",
                tr("API key"),
                Some(if api_key_chars_problem {
                    (tr("Use plain ASCII characters").to_owned(), p.danger())
                } else if api_key_http_problem {
                    (
                        tr("Sent only over https or to this Mac").to_owned(),
                        p.danger(),
                    )
                } else {
                    (
                        tr("Sent only over https or to this Mac").to_owned(),
                        p.muted(),
                    )
                }),
                field(&sheet.api_key, tr("API key"), FIELD_WIDTH)
                    .invalid(api_key_problem)
                    .secure()
                    .on_edit(|ui: &mut Ui| &mut ui.post_process.api_key)
                    .build(p.k)
                    .key("api-key-field"),
            ),
        ],
    );

    let thinking_labels: Vec<&str> = Thinking::ALL
        .iter()
        .map(|choice| tr(choice.name()))
        .collect();
    let thinking_index = Thinking::ALL
        .iter()
        .position(|choice| *choice == sheet.thinking)
        .unwrap_or(0);
    let temperature = sheet.temperature;
    let knobs = card(
        p,
        "knobs",
        vec![
            setting_row(
                p,
                "thinking",
                tr("Thinking"),
                Some(tr("Off is fastest for cleanup")),
                segmented(
                    p,
                    "thinking-choice",
                    &thinking_labels,
                    thinking_index,
                    |ui, index| {
                        ui.post_process.thinking =
                            Thinking::ALL[index.min(Thinking::ALL.len() - 1)];
                    },
                ),
            ),
            setting_row(
                p,
                "temperature",
                tr("Temperature"),
                None,
                inline_slider(
                    p,
                    "temperature-slider",
                    tr("Temperature"),
                    (temperature / POST_PROCESS_MAX_TEMPERATURE) as f32,
                    format!("{temperature:.2}"),
                    SLIDER_WIDTH,
                    |ui: &mut Ui, value: f32, _done: bool| {
                        let raw = f64::from(value) * POST_PROCESS_MAX_TEMPERATURE;
                        ui.post_process.temperature = (raw * 20.0).round() / 20.0;
                    },
                ),
            ),
            described_row(
                p,
                "max-tokens",
                tr("Max tokens"),
                Some(if tokens_problem {
                    (
                        tr("Enter a whole number up to 32768").to_owned(),
                        p.danger(),
                    )
                } else {
                    (tr("0 lets the server decide").to_owned(), p.muted())
                }),
                field(&sheet.max_tokens, tr("Max tokens"), NUMBER_WIDTH)
                    .invalid(tokens_problem)
                    .placeholder("0")
                    .on_edit(|ui: &mut Ui| &mut ui.post_process.max_tokens)
                    .build(p.k)
                    .key("max-tokens-field"),
            ),
            described_row(
                p,
                "timeout",
                tr("Timeout"),
                Some(if timeout_problem {
                    (tr("Enter 0.5 to 60 seconds").to_owned(), p.danger())
                } else {
                    (
                        tr("Seconds before Hex pastes what you said").to_owned(),
                        p.muted(),
                    )
                }),
                field(&sheet.timeout, tr("Timeout"), NUMBER_WIDTH)
                    .invalid(timeout_problem)
                    .placeholder("8")
                    .on_edit(|ui: &mut Ui| &mut ui.post_process.timeout)
                    .build(p.k)
                    .key("timeout-field"),
            ),
        ],
    );

    let prompt_hint = tr("${output} marks where your words go");
    let prompt = col()
        .key("prompt")
        .px(METRICS.row_px)
        .py(8.0)
        .gap(8.0)
        .child(
            col()
                .key("prompt-heading")
                .gap(2.0)
                .child(
                    text(tr("Prompt"))
                        .key("title")
                        .font(p.row_title())
                        .color(p.text())
                        .a11y_hidden(),
                )
                .child(
                    text(prompt_hint)
                        .key("description")
                        .font(p.description())
                        .color(p.muted())
                        .wrap()
                        .a11y_hidden(),
                ),
        )
        .child(
            TextArea::new(&sheet.prompt)
                .label(tr("Prompt"))
                .placeholder(crate::app_settings::TRANSCRIPT_PLACEHOLDER)
                .rows(5)
                .width(None)
                .on_edit(|ui: &mut Ui| &mut ui.post_process.prompt)
                .build(p.k)
                .description(prompt_hint)
                .key("prompt-field"),
        );
    let prompt = card(p, "prompt-card", vec![prompt]);

    let valid = sheet.backend().is_some();
    let panel = modal_panel(
        p,
        "post-process",
        tr(crate::labs::Feature::PostProcess.title()),
        ModalWidth::Wide,
        vec![modal_scroll_body(
            p,
            "post-process-body",
            vec![connection, knobs, prompt],
        )],
        vec![
            button(
                p,
                "cancel-post-process",
                tr("Cancel"),
                ButtonKind::Secondary,
                |ui: &mut Ui, _| close(ui),
            ),
            button_enabled(
                p,
                "save-post-process",
                tr("Save"),
                ButtonKind::Primary,
                valid,
                |ui: &mut Ui, _| save(ui),
            )
            .default_button(),
        ],
    );
    modal_sheet(p, "post-process", panel, close)
}

/// A one-line field named for screen readers by its row's title.
fn field(edit: &TextEdit, name: &str, width: f32) -> TextInput {
    TextInput::new(edit).label(name).width(Some(width))
}

/// Opens the sheet in a snapshot, with the saved s1-mini settings.
pub(super) fn fixture(ui: &mut Ui) {
    ui.settings.labs.post_process = true;
    open(ui);
}

/// The sheet with fields Save refuses.
pub(super) fn fixture_invalid(ui: &mut Ui) {
    fixture(ui);
    ui.post_process.endpoint = TextEdit::new("127.0.0.1:8080");
    ui.post_process.max_tokens = TextEdit::new("99999");
    ui.post_process.timeout = TextEdit::new("120");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_parse_within_their_ranges() {
        assert_eq!(max_tokens(""), Some(0));
        assert_eq!(max_tokens(" 512 "), Some(512));
        assert_eq!(max_tokens("40000"), None);
        assert_eq!(max_tokens("-1"), None);
        assert_eq!(timeout_ms("8"), Some(8_000));
        assert_eq!(timeout_ms("1,5"), Some(1_500));
        assert_eq!(timeout_ms("0.1"), None);
        assert_eq!(timeout_ms("61"), None);
        assert_eq!(seconds(8_000), "8");
        assert_eq!(seconds(1_500), "1.5");
    }

    #[test]
    fn the_drafts_round_trip_the_saved_backend() {
        let mut sheet = PostProcessSheet::default();
        let saved = Preset::Ollama.backend("key");
        sheet.load(&saved);
        assert_eq!(sheet.backend(), Some(saved));
        sheet.endpoint = TextEdit::new("nope");
        assert_eq!(sheet.backend(), None);
    }

    #[test]
    fn remote_http_with_api_key_or_bad_header_chars_disables_save() {
        let mut sheet = PostProcessSheet::default();
        sheet.load(&PostProcessBackend {
            endpoint: "http://192.168.1.4:8080/v1".into(),
            api_key: "secret".into(),
            ..Default::default()
        });
        assert_eq!(sheet.backend(), None);
        sheet.endpoint = TextEdit::new("https://api.example.com/v1");
        assert!(sheet.backend().is_some());
        sheet.api_key = TextEdit::new("bad\nkey").secure();
        assert_eq!(sheet.backend(), None);
    }

    #[test]
    fn preset_switch_keeps_api_key_and_close_clears_drafts() {
        let mut ui = crate::rune_ui::Ui::with(
            crate::app_settings::AppSettings::default(),
            crate::rune_ui::Service::Fixture(Vec::new()),
        );
        ui.settings.labs.post_process_backend = Preset::S1Mini.backend("sk-keep");
        open(&mut ui);
        assert_eq!(ui.post_process.api_key.text, "sk-keep");
        choose_preset(&mut ui, Preset::OpenAi);
        assert_eq!(ui.post_process.api_key.text, "sk-keep");
        assert_eq!(ui.post_process.model.text, "gpt-4.1-mini");
        on_close(&mut ui);
        assert!(ui.post_process.api_key.text.is_empty());
    }
}

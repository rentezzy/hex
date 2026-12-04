//! Output › Post-processing: Built-in or Custom. Custom shows the endpoint,
//! model, and prompt, with Ollama and OpenAI to fill them from, and keeps the
//! API key, thinking, temperature, token cap, and timeout behind Advanced.
//!
//! Text fields are drafts saved when typing pauses (`Ui::save_drafts`), each
//! only once it is valid, so a half-typed URL never reaches a dictation; the
//! switches and the slider save at once.

use rune::{El, TextEdit, col, el, row, text};
use rune_kit::{TextArea, TextInput};

use super::Ui;
use super::controls::{
    CardRow, METRICS, Paint, described_row, folding, section_with, segmented, setting_row,
};
use super::general::{advanced_open, advanced_toggle};
use super::lists::{inline_slider, small_button};
use super::sidebar::Pane;
use crate::app_settings::{
    AppSettings, POST_PROCESS_MAX_TEMPERATURE, POST_PROCESS_MAX_TOKENS, POST_PROCESS_TIMEOUT_MS,
    PostProcessBackend, PostProcessSettings, Preset, Thinking,
};
use crate::desktop::i18n::tr;
use crate::dictation::post_process::{allows_api_key, chat_url, validate_api_key};

/// How wide a one-line field is beside its row's title.
const FIELD_WIDTH: f32 = 260.0;
/// How wide a number field is.
const NUMBER_WIDTH: f32 = 96.0;
const SLIDER_WIDTH: f32 = 160.0;

/// The text fields, and the saved text each started from: a field whose text
/// still matches its base follows the saved setting, and one that differs is
/// a draft.
#[derive(Default)]
pub(super) struct PostProcessFields {
    endpoint: TextEdit,
    model: TextEdit,
    api_key: TextEdit,
    prompt: TextEdit,
    max_tokens: TextEdit,
    timeout: TextEdit,
    base: [String; 6],
    /// The temperature while the slider is dragged, saved when it lets go.
    temperature_drag: Option<f64>,
}

/// `settings`' text fields, in [`PostProcessFields::fields`]' order.
fn texts(settings: &PostProcessSettings) -> [String; 6] {
    [
        settings.endpoint.clone(),
        settings.model.clone(),
        settings.api_key.clone(),
        settings.prompt.clone(),
        settings.max_tokens.to_string(),
        seconds(settings.timeout_ms),
    ]
}

impl PostProcessFields {
    pub(super) fn of(settings: &PostProcessSettings) -> Self {
        let mut fields = Self::default();
        fields.reload(settings);
        fields
    }

    fn fields_mut(&mut self) -> [&mut TextEdit; 6] {
        [
            &mut self.endpoint,
            &mut self.model,
            &mut self.api_key,
            &mut self.prompt,
            &mut self.max_tokens,
            &mut self.timeout,
        ]
    }

    fn fields(&self) -> [&TextEdit; 6] {
        [
            &self.endpoint,
            &self.model,
            &self.api_key,
            &self.prompt,
            &self.max_tokens,
            &self.timeout,
        ]
    }

    /// Every field from `settings`, dropping drafts.
    fn reload(&mut self, settings: &PostProcessSettings) {
        let texts = texts(settings);
        for (field, value) in self.fields_mut().into_iter().zip(texts.iter()) {
            *field = TextEdit::new(value.clone());
        }
        self.api_key = std::mem::take(&mut self.api_key).secure();
        self.base = texts;
    }

    /// Follows a save: each field that isn't a draft takes the saved text,
    /// so typing elsewhere keeps its caret and `hex settings` changes show.
    pub(super) fn follow(&mut self, settings: &PostProcessSettings) {
        let texts = texts(settings);
        let base = std::mem::take(&mut self.base);
        for (index, field) in self.fields_mut().into_iter().enumerate() {
            if field.text == base[index] && field.text != texts[index] {
                *field = TextEdit::new(texts[index].clone());
                if index == 2 {
                    *field = std::mem::take(field).secure();
                }
            }
        }
        self.base = texts;
    }

    fn dirty(&self, index: usize) -> bool {
        self.fields()[index].text != self.base[index]
    }

    /// Applies each draft that is valid to `settings`.
    pub(super) fn project(&self, settings: &mut AppSettings) {
        let saved = &mut settings.dictation_processing.post_process;
        if self.dirty(0) {
            let endpoint = self.endpoint.text.trim();
            if chat_url(endpoint).is_ok() {
                saved.endpoint = endpoint.to_owned();
            }
        }
        if self.dirty(1) {
            saved.model = self.model.text.trim().to_owned();
        }
        if self.dirty(2) && api_key_problem(&self.api_key.text, &saved.endpoint).is_none() {
            saved.api_key = self.api_key.text.trim().to_owned();
        }
        if self.dirty(3) {
            saved.prompt = self.prompt.text.clone();
        }
        if self.dirty(4)
            && let Some(tokens) = max_tokens(&self.max_tokens.text)
        {
            saved.max_tokens = tokens;
        }
        if self.dirty(5)
            && let Some(ms) = timeout_ms(&self.timeout.text)
        {
            saved.timeout_ms = ms;
        }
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

/// Why `key` can't be saved for `endpoint`, if it can't.
fn api_key_problem(key: &str, endpoint: &str) -> Option<&'static str> {
    let key = key.trim();
    if validate_api_key(key).is_err() {
        return Some("Use plain ASCII characters");
    }
    let refused = !key.is_empty() && chat_url(endpoint).is_ok_and(|url| !allows_api_key(&url));
    refused.then_some("Sent only over https or to this Mac")
}

/// Saves a change to the backend, the thinking choice, or the temperature.
fn save(ui: &mut Ui, change: impl FnOnce(&mut PostProcessSettings)) {
    ui.update(|settings| change(&mut settings.dictation_processing.post_process));
}

/// Fills the endpoint, model, prompt, and thinking from `preset`, dropping
/// those fields' drafts.
fn fill(ui: &mut Ui, preset: Preset) {
    let mut chosen = ui.settings.dictation_processing.post_process.clone();
    preset.apply(&mut chosen);
    for (index, value) in texts(&chosen)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| [0, 1, 3].contains(i))
    {
        *ui.post_process.fields_mut()[index] = TextEdit::new(value.clone());
        ui.post_process.base[index] = value;
    }
    save(ui, |settings| preset.apply(settings));
}

/// The Post-processing section of Output.
pub(super) fn section(ui: &Ui, p: Paint) -> El {
    let saved = &ui.settings.dictation_processing.post_process;
    let custom = saved.custom();
    let choice = PostProcessBackend::ALL
        .iter()
        .position(|backend| *backend == saved.backend)
        .unwrap_or(0);
    let labels: Vec<&str> = PostProcessBackend::ALL
        .iter()
        .map(|backend| tr(backend.name()))
        .collect();
    let mut rows: Vec<CardRow> = vec![
        setting_row(
            p,
            "post-process-backend",
            tr("Backend"),
            Some(if custom {
                tr("Your OpenAI-compatible endpoint, such as Ollama or llama-server")
            } else {
                tr("Hex's own cleanup on this Mac")
            }),
            segmented(
                p,
                "post-process-backend-choice",
                &labels,
                choice,
                |ui, index| {
                    let backend = PostProcessBackend::ALL[index.min(1)];
                    save(ui, |settings| settings.backend = backend);
                },
            ),
        )
        .into(),
    ];
    if custom {
        rows.extend(essentials(ui, p));
        let advanced = if advanced_open(ui, Pane::Output) {
            advanced_rows(ui, p)
        } else {
            Vec::new()
        };
        rows.push(folding("post-process-advanced", advanced));
    }
    let accessory = if custom {
        advanced_toggle(ui, p, Pane::Output)
    } else {
        el().key("advanced-toggle")
    };
    section_with(p, "post-processing", tr("Post-processing"), accessory, rows)
}

/// The presets, endpoint, model, and prompt.
fn essentials(ui: &Ui, p: Paint) -> Vec<CardRow> {
    let fields = &ui.post_process;
    let endpoint_problem = chat_url(&fields.endpoint.text).is_err();
    let presets = row()
        .key("presets")
        .gap(8.0)
        .children(Preset::ALL.map(|preset| {
            small_button(
                p,
                &format!("preset-{}", preset.name().to_lowercase()),
                preset.name(),
                move |ui: &mut Ui, _| fill(ui, preset),
            )
        }));
    let prompt_hint = tr("${output} marks where your words go");
    let prompt = col()
        .key("prompt")
        .px(METRICS.row_px)
        .py(12.0)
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
            TextArea::new(&fields.prompt)
                .label(tr("Prompt"))
                .placeholder(crate::app_settings::TRANSCRIPT_PLACEHOLDER)
                .rows(4)
                .width(None)
                .on_edit(|ui: &mut Ui| &mut ui.post_process.prompt)
                .build(p.k)
                .description(prompt_hint)
                .key("prompt-field"),
        );
    vec![
        setting_row(p, "post-process-presets", tr("Fill in from"), None, presets).into(),
        described_row(
            p,
            "endpoint",
            tr("Endpoint"),
            Some(if endpoint_problem {
                (tr("Enter an http or https URL").to_owned(), p.danger())
            } else {
                (tr("OpenAI-compatible base URL").to_owned(), p.muted())
            }),
            field(&fields.endpoint, tr("Endpoint"), FIELD_WIDTH)
                .invalid(endpoint_problem)
                .placeholder("http://127.0.0.1:11434/v1")
                .on_edit(|ui: &mut Ui| &mut ui.post_process.endpoint)
                .build(p.k)
                .key("endpoint-field"),
        )
        .into(),
        setting_row(
            p,
            "model",
            tr("Model"),
            Some(tr("Left out when empty")),
            field(&fields.model, tr("Model"), FIELD_WIDTH)
                .placeholder("llama3.2")
                .on_edit(|ui: &mut Ui| &mut ui.post_process.model)
                .build(p.k)
                .key("model-field"),
        )
        .into(),
        prompt.into(),
    ]
}

/// The API key, thinking, temperature, token cap, and timeout.
fn advanced_rows(ui: &Ui, p: Paint) -> Vec<El> {
    let saved = &ui.settings.dictation_processing.post_process;
    let fields = &ui.post_process;
    let key_problem = api_key_problem(&fields.api_key.text, &saved.endpoint);
    let tokens_problem = max_tokens(&fields.max_tokens.text).is_none();
    let timeout_problem = timeout_ms(&fields.timeout.text).is_none();
    let thinking_labels: Vec<&str> = Thinking::ALL
        .iter()
        .map(|choice| tr(choice.name()))
        .collect();
    let thinking_index = Thinking::ALL
        .iter()
        .position(|choice| *choice == saved.thinking)
        .unwrap_or(0);
    let temperature = fields
        .temperature_drag
        .unwrap_or_else(|| saved.temperature.get());
    vec![
        described_row(
            p,
            "api-key",
            tr("API key"),
            Some(match key_problem {
                Some(problem) => (tr(problem).to_owned(), p.danger()),
                None => (
                    tr("Sent only over https or to this Mac").to_owned(),
                    p.muted(),
                ),
            }),
            field(&fields.api_key, tr("API key"), FIELD_WIDTH)
                .invalid(key_problem.is_some())
                .secure()
                .on_edit(|ui: &mut Ui| &mut ui.post_process.api_key)
                .build(p.k)
                .key("api-key-field"),
        ),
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
                    let thinking = Thinking::ALL[index.min(Thinking::ALL.len() - 1)];
                    save(ui, |settings| settings.thinking = thinking);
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
                |ui: &mut Ui, value: f32, done: bool| {
                    let raw = f64::from(value) * POST_PROCESS_MAX_TEMPERATURE;
                    let stepped = (raw * 20.0).round() / 20.0;
                    ui.post_process.temperature_drag = (!done).then_some(stepped);
                    if done {
                        save(ui, |settings| settings.temperature = stepped.into());
                    }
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
            field(&fields.max_tokens, tr("Max tokens"), NUMBER_WIDTH)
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
            field(&fields.timeout, tr("Timeout"), NUMBER_WIDTH)
                .invalid(timeout_problem)
                .placeholder("8")
                .on_edit(|ui: &mut Ui| &mut ui.post_process.timeout)
                .build(p.k)
                .key("timeout-field"),
        ),
    ]
}

/// A one-line field named for screen readers by its row's title.
fn field(edit: &TextEdit, name: &str, width: f32) -> TextInput {
    TextInput::new(edit).label(name).width(Some(width))
}

/// Output with Custom chosen, its Advanced fold open when `advanced`.
pub(super) fn fixture(ui: &mut Ui, advanced: bool) {
    ui.pane = Pane::Output;
    ui.settings.dictation_processing.post_process.backend = PostProcessBackend::Custom;
    ui.post_process = PostProcessFields::of(&ui.settings.dictation_processing.post_process);
    if advanced {
        ui.advanced.push(Pane::Output);
    }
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
    fn only_valid_drafts_reach_the_settings() {
        let mut settings = AppSettings::default();
        let mut fields = PostProcessFields::of(&settings.dictation_processing.post_process);
        fields.endpoint = TextEdit::new("not a url");
        fields.model = TextEdit::new(" qwen3 ");
        fields.max_tokens = TextEdit::new("99999");
        fields.timeout = TextEdit::new("2.5");
        fields.project(&mut settings);
        let saved = &settings.dictation_processing.post_process;
        assert_eq!(saved.endpoint, PostProcessSettings::default().endpoint);
        assert_eq!(saved.model, "qwen3");
        assert_eq!(saved.max_tokens, 0);
        assert_eq!(saved.timeout_ms, 2_500);
    }

    #[test]
    fn an_api_key_waits_for_an_endpoint_that_may_carry_it() {
        let mut settings = AppSettings::default();
        settings.dictation_processing.post_process.endpoint = "http://192.168.1.4:8080/v1".into();
        let mut fields = PostProcessFields::of(&settings.dictation_processing.post_process);
        fields.api_key = TextEdit::new("secret").secure();
        fields.project(&mut settings);
        assert!(
            settings
                .dictation_processing
                .post_process
                .api_key
                .is_empty()
        );
        settings.dictation_processing.post_process.endpoint = "https://api.example.com/v1".into();
        fields.project(&mut settings);
        assert_eq!(settings.dictation_processing.post_process.api_key, "secret");
        fields.api_key = TextEdit::new("bad\nkey").secure();
        assert_eq!(
            api_key_problem(&fields.api_key.text, "https://api.example.com/v1"),
            Some("Use plain ASCII characters")
        );
    }

    #[test]
    fn a_saved_change_reaches_fields_without_drafts_only() {
        let mut saved = PostProcessSettings::default();
        let mut fields = PostProcessFields::of(&saved);
        fields.model = TextEdit::new("typing");
        saved.model = "elsewhere".into();
        saved.endpoint = "http://127.0.0.1:11434/v1".into();
        fields.follow(&saved);
        assert_eq!(fields.model.text, "typing");
        assert_eq!(fields.endpoint.text, "http://127.0.0.1:11434/v1");
    }

    #[test]
    fn a_preset_fills_its_fields_and_keeps_the_api_key() {
        let mut ui = Ui::with(
            AppSettings::default(),
            super::super::Service::Fixture(Vec::new()),
        );
        fixture(&mut ui, true);
        ui.update(|settings| settings.dictation_processing.post_process.api_key = "sk-keep".into());
        ui.post_process.endpoint = TextEdit::new("half typed");
        fill(&mut ui, Preset::OpenAi);
        let saved = &ui.settings.dictation_processing.post_process;
        assert_eq!(saved.endpoint, "https://api.openai.com/v1");
        assert_eq!(saved.model, "gpt-4.1-mini");
        assert_eq!(saved.api_key, "sk-keep");
        assert!(saved.custom());
        assert_eq!(ui.post_process.endpoint.text, "https://api.openai.com/v1");
    }
}

//! Output › Post-processing: whether each dictation gets Hex's built-in
//! cleanup or goes to your own OpenAI-compatible chat endpoint, and the knobs
//! that request carries (`crate::dictation::post_process` sends it).
//!
//! Custom's defaults reach a `llama-server` on this Mac serving
//! `superwhisper/s1-mini-GGUF` with thinking off, prompted with s1-mini's
//! style tags. `llama-server --sleep-idle-seconds` loads the model on the
//! first request and frees it when idle, so Hex never owns that process.

use serde::{Deserialize, Serialize};

/// Where the transcript goes in a prompt, as Handy writes it. A prompt
/// without it gets the transcript on its own line at the end.
pub const TRANSCRIPT_PLACEHOLDER: &str = "${output}";

/// s1-mini's own request shape: its style tags, then the transcript.
pub const S1_MINI_PROMPT: &str =
    "[Styling: casual] [Structure: prose] [Context: general]\n${output}";

/// A general cleanup prompt for chat models that take instructions (Handy's
/// "Improve Transcriptions").
pub const CLEAN_UP_PROMPT: &str = "Clean this transcript:\n\
1. Fix spelling, capitalization, and punctuation errors\n\
2. Convert number words to digits (twenty-five → 25, ten percent → 10%, five dollars → $5)\n\
3. Replace spoken punctuation with symbols (period → ., comma → ,, question mark → ?)\n\
4. Remove filler words (um, uh, like as filler)\n\
5. Keep the language in the original version (if it was french, keep it in french for example)\n\
\n\
Preserve exact meaning and word order. Do not paraphrase or reorder content.\n\
\n\
Return only the cleaned transcript.\n\
\n\
Transcript:\n\
${output}";

/// The shortest and longest wait Hex gives the endpoint before it pastes the
/// transcript as it was.
pub const POST_PROCESS_TIMEOUT_MS: (u32, u32) = (500, 60_000);
/// The most tokens a request may ask for; 0 leaves it to the server.
pub const POST_PROCESS_MAX_TOKENS: u32 = 32_768;
/// The highest temperature a request may carry.
pub const POST_PROCESS_MAX_TEMPERATURE: f64 = 2.0;

/// Whether the request asks a reasoning model to think first. Off and On
/// send `chat_template_kwargs.enable_thinking` (llama-server, vLLM, SGLang);
/// Server default sends nothing, for endpoints that reject unknown fields.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Thinking {
    #[default]
    Off,
    On,
    ServerDefault,
}

impl Thinking {
    /// Every choice, in the order the window shows them.
    pub const ALL: [Self; 3] = [Self::Off, Self::On, Self::ServerDefault];

    /// The English label the window shows.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "On",
            Self::ServerDefault => "Server default",
        }
    }

    /// The `enable_thinking` value the request carries, if any.
    pub const fn enable_thinking(self) -> Option<bool> {
        match self {
            Self::Off => Some(false),
            Self::On => Some(true),
            Self::ServerDefault => None,
        }
    }
}

/// A sampling temperature, kept in hundredths so the settings compare
/// exactly; saved as a plain number from 0 to 2.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(from = "f64", into = "f64")]
pub struct Temperature(u16);

impl Temperature {
    pub fn get(self) -> f64 {
        f64::from(self.0) / 100.0
    }
}

impl From<f64> for Temperature {
    fn from(value: f64) -> Self {
        let clamped = if value.is_finite() {
            value.clamp(0.0, POST_PROCESS_MAX_TEMPERATURE)
        } else {
            0.0
        };
        Self((clamped * 100.0).round() as u16)
    }
}

impl From<Temperature> for f64 {
    fn from(value: Temperature) -> Self {
        value.get()
    }
}

/// Which post-processing each dictation in a mode without an OpenCode
/// rewrite gets.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PostProcessBackend {
    /// Hex's own steps (and Labs › Clean up with Apple Intelligence when on).
    #[default]
    BuiltIn,
    /// Your endpoint, in place of the Apple Intelligence cleanup; a failure
    /// or timeout pastes the transcript as it was.
    Custom,
}

impl PostProcessBackend {
    /// Every choice, in the order the window shows them.
    pub const ALL: [Self; 2] = [Self::BuiltIn, Self::Custom];

    /// The English label the window shows.
    pub const fn name(self) -> &'static str {
        match self {
            Self::BuiltIn => "Built-in",
            Self::Custom => "Custom",
        }
    }
}

/// The backend, and the endpoint, model, prompt, and knobs Custom's request
/// carries.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct PostProcessSettings {
    pub backend: PostProcessBackend,
    /// The OpenAI-compatible base URL, ending before `/chat/completions`.
    pub endpoint: String,
    /// The model name the request carries; empty leaves it out, for servers
    /// that serve one model.
    pub model: String,
    /// Sent as a bearer token when set, only over https or to this computer.
    pub api_key: String,
    /// The user message, with [`TRANSCRIPT_PLACEHOLDER`] where the
    /// transcript goes.
    pub prompt: String,
    pub temperature: Temperature,
    /// The most tokens the answer may use; 0 leaves it to the server.
    pub max_tokens: u32,
    pub thinking: Thinking,
    /// How long Hex waits before it pastes the transcript as it was.
    pub timeout_ms: u32,
}

impl std::fmt::Debug for PostProcessSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PostProcessSettings")
            .field("backend", &self.backend)
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field(
                "api_key",
                &if self.api_key.trim().is_empty() {
                    ""
                } else {
                    "(set)"
                },
            )
            .field("prompt", &self.prompt)
            .field("temperature", &self.temperature)
            .field("max_tokens", &self.max_tokens)
            .field("thinking", &self.thinking)
            .field("timeout_ms", &self.timeout_ms)
            .finish()
    }
}

impl Default for PostProcessSettings {
    fn default() -> Self {
        Self {
            backend: PostProcessBackend::BuiltIn,
            endpoint: "http://127.0.0.1:8080/v1".into(),
            model: "s1-mini".into(),
            api_key: String::new(),
            prompt: S1_MINI_PROMPT.into(),
            temperature: Temperature::default(),
            max_tokens: 0,
            thinking: Thinking::Off,
            timeout_ms: 8_000,
        }
    }
}

impl PostProcessSettings {
    /// Whether dictations go to your endpoint.
    pub fn custom(&self) -> bool {
        self.backend == PostProcessBackend::Custom
    }

    /// The wait, within [`POST_PROCESS_TIMEOUT_MS`] whatever the file says.
    pub fn timeout(&self) -> std::time::Duration {
        let (least, most) = POST_PROCESS_TIMEOUT_MS;
        std::time::Duration::from_millis(u64::from(self.timeout_ms.clamp(least, most)))
    }

    /// The token cap the request carries, if any.
    pub fn max_tokens(&self) -> Option<u32> {
        (self.max_tokens > 0).then(|| self.max_tokens.min(POST_PROCESS_MAX_TOKENS))
    }
}

/// A starting point Custom's fields can be filled from. Hex serves neither;
/// they fill the endpoint, model, prompt, and thinking for a server you run
/// or an account you have.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Preset {
    /// Ollama's OpenAI-compatible endpoint on this Mac.
    Ollama,
    /// OpenAI's API, with an API key.
    OpenAi,
}

impl Preset {
    pub const ALL: [Self; 2] = [Self::Ollama, Self::OpenAi];

    /// The English label the window shows.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::OpenAi => "OpenAI",
        }
    }

    /// `settings` with this preset's endpoint, model, prompt, and thinking,
    /// keeping the backend, API key, and every other knob.
    pub fn apply(self, settings: &mut PostProcessSettings) {
        let (endpoint, model, prompt, thinking) = match self {
            Self::Ollama => (
                "http://127.0.0.1:11434/v1",
                "llama3.2",
                CLEAN_UP_PROMPT,
                Thinking::ServerDefault,
            ),
            Self::OpenAi => (
                "https://api.openai.com/v1",
                "gpt-4.1-mini",
                CLEAN_UP_PROMPT,
                Thinking::ServerDefault,
            ),
        };
        settings.endpoint = endpoint.to_owned();
        settings.model = model.to_owned();
        settings.prompt = prompt.to_owned();
        settings.thinking = thinking;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_is_the_default_and_custom_starts_at_s1_mini_with_thinking_off() {
        let settings = PostProcessSettings::default();
        assert!(!settings.custom());
        assert_eq!(settings.endpoint, "http://127.0.0.1:8080/v1");
        assert_eq!(settings.model, "s1-mini");
        assert_eq!(settings.thinking.enable_thinking(), Some(false));
        assert_eq!(settings.temperature.get(), 0.0);
        assert!(settings.prompt.contains(TRANSCRIPT_PLACEHOLDER));
    }

    #[test]
    fn a_partial_saved_block_fills_the_rest_from_the_defaults() {
        let settings: PostProcessSettings =
            serde_json::from_str(r#"{"backend":"custom","model":"llama3.2","temperature":0.35}"#)
                .unwrap();
        assert!(settings.custom());
        assert_eq!(settings.model, "llama3.2");
        assert_eq!(settings.temperature.get(), 0.35);
        assert_eq!(settings.endpoint, PostProcessSettings::default().endpoint);
    }

    #[test]
    fn temperature_and_limits_stay_in_range() {
        assert_eq!(Temperature::from(9.0).get(), 2.0);
        assert_eq!(Temperature::from(-1.0).get(), 0.0);
        assert_eq!(Temperature::from(f64::NAN).get(), 0.0);
        let mut settings = PostProcessSettings {
            timeout_ms: 0,
            max_tokens: u32::MAX,
            ..Default::default()
        };
        assert_eq!(settings.timeout().as_millis(), 500);
        assert_eq!(settings.max_tokens(), Some(POST_PROCESS_MAX_TOKENS));
        settings.max_tokens = 0;
        assert_eq!(settings.max_tokens(), None);
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["backend"], "built_in");
        assert_eq!(saved["thinking"], "off");
        assert_eq!(saved["temperature"], 0.0);
    }

    #[test]
    fn a_preset_fills_the_request_and_keeps_the_rest() {
        let mut settings = PostProcessSettings {
            backend: PostProcessBackend::Custom,
            api_key: "sk-test".into(),
            timeout_ms: 3_000,
            ..Default::default()
        };
        Preset::OpenAi.apply(&mut settings);
        assert_eq!(settings.endpoint, "https://api.openai.com/v1");
        assert_eq!(settings.thinking, Thinking::ServerDefault);
        assert_eq!(settings.api_key, "sk-test");
        assert_eq!(settings.timeout_ms, 3_000);
        assert!(settings.custom());
    }

    #[test]
    fn debug_formatting_redacts_the_api_key() {
        let settings = PostProcessSettings {
            api_key: "sk-super-secret-value".into(),
            ..Default::default()
        };
        let debug = format!("{settings:?}");
        assert!(!debug.contains("sk-super-secret-value"));
        assert!(debug.contains("api_key: \"(set)\""));
        let empty = format!("{:?}", PostProcessSettings::default());
        assert!(empty.contains("api_key: \"\""));
    }
}

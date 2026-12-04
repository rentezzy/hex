//! What a finished annotation puts on the clipboard: the user's
//! `capture.clipboard_template` with its `{placeholder}`s filled from the
//! written package. `summary.md` keeps the full handoff; the clipboard
//! carries a short line pointing an agent at it by default.

use std::path::Path;

use scrawl_capture::model::{ScrawlBundle, format_clock};

/// The clipboard text a new install copies.
pub const DEFAULT_TEMPLATE: &str = "Use the hex-annotate skill to check this annotation: {path}";

/// Every placeholder a template may name, in the order the settings list
/// them.
pub const PLACEHOLDERS: [&str; 10] = [
    "path",
    "url",
    "summary_path",
    "contact_sheet",
    "duration",
    "app",
    "window",
    "transcript",
    "summary",
    "id",
];

/// The template to use: the saved one, or the default when it is blank.
pub fn effective(template: &str) -> &str {
    if template.trim().is_empty() {
        DEFAULT_TEMPLATE
    } else {
        template
    }
}

/// Fills `template`'s placeholders from the package at `dir`. An unknown
/// `{name}` stays as typed, so a template can carry literal braces.
pub fn render(template: &str, bundle: &ScrawlBundle, dir: &Path) -> String {
    let template = effective(template);
    let mut out = String::with_capacity(template.len() + 128);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after
            .find('}')
            .and_then(|close| Some((close, value(&after[..close], bundle, dir)?)))
        {
            Some((close, filled)) => {
                out.push_str(&filled);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn value(name: &str, bundle: &ScrawlBundle, dir: &Path) -> Option<String> {
    Some(match name {
        "path" => dir.display().to_string(),
        "url" => file_url(dir),
        "summary_path" => dir.join("summary.md").display().to_string(),
        "contact_sheet" => dir.join(&bundle.contact_sheet).display().to_string(),
        "duration" => format_clock(bundle.duration_ms),
        "app" => bundle.target.app.clone().unwrap_or_default(),
        "window" => bundle.target.window_title.clone().unwrap_or_default(),
        "transcript" => bundle.transcript.text.trim().to_owned(),
        "summary" => scrawl_capture::sketch::summary_markdown(bundle, dir)
            .trim_end()
            .to_owned(),
        "id" => bundle.id.clone(),
        _ => return None,
    })
}

/// A `file://` URL for `path`, percent-encoding what a URL can't carry.
fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                url.push(byte as char);
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle() -> ScrawlBundle {
        let raw = include_str!("../../tests/fixtures/annotations/marked-v1.json");
        serde_json::from_str(raw).unwrap()
    }

    #[test]
    fn the_default_is_one_short_line_naming_the_package() {
        let dir = Path::new("/tmp/a b.hexannotation");
        let text = render("", &bundle(), dir);
        assert_eq!(
            text,
            "Use the hex-annotate skill to check this annotation: /tmp/a b.hexannotation"
        );
        assert!(!text.contains('\n'));
    }

    #[test]
    fn placeholders_fill_and_unknown_ones_stay() {
        let bundle = bundle();
        let dir = Path::new("/tmp/a b.hexannotation");
        let text = render("{url} {duration} {id} {nope} {", &bundle, dir);
        assert_eq!(
            text,
            format!(
                "file:///tmp/a%20b.hexannotation {} {} {{nope}} {{",
                format_clock(bundle.duration_ms),
                bundle.id
            )
        );
        assert!(render("{summary}", &bundle, dir).starts_with("[hex-annotate "));
        for name in PLACEHOLDERS {
            assert!(value(name, &bundle, dir).is_some(), "{name}");
        }
    }
}

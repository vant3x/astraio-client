use super::json_highlighter::JsonHighlights;
use crate::http_client::response::{BodyEncoding, HttpResponse};
use crate::utils::truncate_str;
use iced::widget::{image, text_editor};
use std::borrow::Cow;
use std::io::{self, Write};

const MAX_PREVIEW_BYTES: usize = 500_000;
const MAX_FORMAT_INPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_PREVIEW_LINES: usize = 16_000;
const MAX_LINE_BYTES: usize = 8_192;
const MAX_HIGHLIGHT_BYTES: usize = 100_000;

#[derive(Debug, Clone)]
pub struct ResponsePreview {
    pub(super) body: String,
    pub(super) media_type: String,
    pub(super) limited: bool,
    pub(super) highlight: ResponseHighlight,
    pub(super) image: Option<image::Handle>,
}

#[derive(Debug, Clone, Default)]
pub(crate) enum ResponseHighlight {
    #[default]
    PlainText,
    Syntax,
    Json(JsonHighlights),
}

impl ResponsePreview {
    pub fn new(response: &HttpResponse) -> Self {
        let media_type = response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .map_or("unknown", |(_, value)| value);
        let mime = media_type.split(';').next().unwrap_or_default().trim();
        let (_, subtype) = mime.split_once('/').unwrap_or_default();
        let is_json =
            subtype.eq_ignore_ascii_case("json") || subtype.to_ascii_lowercase().ends_with("+json");

        let image = (mime.to_ascii_lowercase().starts_with("image/")
            && response.body_encoding == BodyEncoding::Base64
            && !response.truncated)
            .then(|| {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD
                    .decode(&response.body)
                    .ok()
                    .map(image::Handle::from_bytes)
            })
            .flatten();

        let mut limited = false;
        let mut formatted_json = false;
        let display = if image.is_some() {
            Cow::Owned(format!("[Image: {} bytes]", response.size))
        } else if is_json
            && !response.truncated
            && response.body_encoding == BodyEncoding::Text
            && response.body.len() <= MAX_FORMAT_INPUT_BYTES
        {
            match serde_json::from_str::<serde_json::Value>(&response.body) {
                Ok(json) => {
                    formatted_json = true;
                    let mut buffer = PreviewBuffer(Vec::new());
                    limited = serde_json::to_writer_pretty(&mut buffer, &json).is_err();
                    Cow::Owned(String::from_utf8_lossy(&buffer.0).into_owned())
                }
                Err(_) => Cow::Borrowed(response.body.as_str()),
            }
        } else {
            Cow::Borrowed(response.body.as_str())
        };

        let preview = truncate_str(&display, MAX_PREVIEW_BYTES);
        limited |= preview.len() < display.len();
        let preview = match preview.match_indices('\n').nth(MAX_PREVIEW_LINES - 1) {
            Some((end, _)) if end + 1 < preview.len() => {
                limited = true;
                &preview[..end]
            }
            _ => preview,
        };
        let mut bounded_lines = String::new();
        let has_long_lines = preview
            .split_inclusive('\n')
            .any(|line| line.len() > MAX_LINE_BYTES);
        let preview = if has_long_lines {
            for line in preview.split_inclusive('\n') {
                let prefix = truncate_str(line, MAX_LINE_BYTES);
                bounded_lines.push_str(prefix);
                if prefix.len() < line.len() {
                    bounded_lines.push('…');
                    if line.ends_with('\n') {
                        bounded_lines.push('\n');
                    }
                }
            }
            limited = true;
            bounded_lines.as_str()
        } else {
            preview
        };
        let highlight = if formatted_json {
            ResponseHighlight::Json(JsonHighlights::new(preview))
        } else if !has_long_lines && preview.len() <= MAX_HIGHLIGHT_BYTES {
            ResponseHighlight::Syntax
        } else {
            ResponseHighlight::PlainText
        };

        Self {
            body: preview.to_owned(),
            media_type: media_type.to_owned(),
            limited,
            highlight,
            image,
        }
    }
}

/// Call after the empty editor has a viewport. Iced otherwise lays out the
/// entire document the first time it sets the font size.
pub(super) fn populate_editor(content: &mut text_editor::Content, preview: &str) {
    const LINES_PER_INSERT: usize = 128;
    let cursor = content.cursor();
    let ends = preview
        .match_indices('\n')
        .skip(LINES_PER_INSERT - 1)
        .step_by(LINES_PER_INSERT)
        .map(|(end, _)| end + 1)
        .chain(std::iter::once(preview.len()));
    let mut start = 0;
    for end in ends {
        if end > start {
            content.perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                preview[start..end].to_owned().into(),
            )));
            start = end;
        }
    }
    content.move_to(cursor);
}

/// Stops pretty-printing once the editor's byte budget is filled.
struct PreviewBuffer(Vec<u8>);

impl Write for PreviewBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = bytes.len().min(MAX_PREVIEW_BYTES - self.0.len());
        self.0.extend_from_slice(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

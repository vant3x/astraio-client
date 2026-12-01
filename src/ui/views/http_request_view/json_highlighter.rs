use iced::advanced::text::highlighter::{Format, Highlighter};
use iced::{highlighter, Color, Font, Theme};
use std::ops::Range;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct JsonHighlights(Arc<Highlights>);

#[derive(Debug)]
struct Highlights {
    tokens: Vec<Token>,
    line_offsets: Vec<usize>,
}

#[derive(Debug)]
struct Token {
    range: Range<usize>,
    kind: TokenKind,
}

#[derive(Debug, Clone, Copy)]
enum TokenKind {
    Key,
    String,
    Number,
    Literal,
}

impl JsonHighlights {
    /// Indexes pretty JSON emitted by serde, possibly clipped by the preview limits.
    /// Strings cannot span lines, so no parser state is needed between lines.
    pub(super) fn new(preview: &str) -> Self {
        let mut tokens = Vec::new();
        let mut line_offsets = vec![0];
        for line in preview.split('\n') {
            collect_tokens(line.as_bytes(), &mut tokens);
            line_offsets.push(tokens.len());
        }
        Self(Arc::new(Highlights {
            tokens,
            line_offsets,
        }))
    }
}

impl PartialEq for JsonHighlights {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn collect_tokens(line: &[u8], tokens: &mut Vec<Token>) {
    let mut end = 0;
    while end < line.len() {
        let start = end;
        let kind = match line[start] {
            b'"' => {
                end += 1;
                while end < line.len() {
                    let byte = line[end];
                    end += 1;
                    match byte {
                        b'"' => break,
                        b'\\' if end < line.len() => end += 1,
                        _ => {}
                    }
                }
                if line[end..].first() == Some(&b':') {
                    TokenKind::Key
                } else {
                    TokenKind::String
                }
            }
            b'-' | b'0'..=b'9' => {
                end += line[start..]
                    .iter()
                    .take_while(|&&byte| {
                        matches!(byte, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
                    })
                    .count();
                TokenKind::Number
            }
            b't' | b'f' | b'n' => {
                end += line[start..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_lowercase())
                    .count();
                TokenKind::Literal
            }
            _ => {
                end += 1;
                continue;
            }
        };
        tokens.push(Token {
            range: start..end,
            kind,
        });
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct JsonHighlightSettings {
    pub(super) highlights: JsonHighlights,
    pub(super) theme: highlighter::Theme,
}

pub(super) struct JsonHighlighter {
    highlights: JsonHighlights,
    colors: [Color; 4],
    next_line: usize,
}

pub(super) struct JsonLineHighlights<'a> {
    tokens: std::slice::Iter<'a, Token>,
    colors: &'a [Color; 4],
}

impl Iterator for JsonLineHighlights<'_> {
    type Item = (Range<usize>, Color);

    fn next(&mut self) -> Option<Self::Item> {
        let token = self.tokens.next()?;
        Some((token.range.clone(), self.colors[token.kind as usize]))
    }
}

impl Highlighter for JsonHighlighter {
    type Settings = JsonHighlightSettings;
    type Highlight = Color;
    type Iterator<'a> = JsonLineHighlights<'a>;

    fn new(settings: &Self::Settings) -> Self {
        // Key, string, number, and literal colors for each code theme.
        let colors = match settings.theme {
            highlighter::Theme::SolarizedDark => [0x268bd2, 0x2aa198, 0x9c9fe0, 0xb58900],
            highlighter::Theme::Base16Mocha => [0x8ab3b5, 0xbeb55b, 0xd28b71, 0xbb9584],
            highlighter::Theme::Base16Ocean => [0x8fa1b3, 0xa3be8c, 0xd08770, 0xb48ead],
            highlighter::Theme::Base16Eighties => [0x6699cc, 0x99cc99, 0xf99157, 0xcc99cc],
            highlighter::Theme::InspiredGitHub => [0x6f42c1, 0x183691, 0x005e83, 0x9a3200],
        }
        .map(|rgb| Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8));
        Self {
            highlights: settings.highlights.clone(),
            colors,
            next_line: 0,
        }
    }

    fn update(&mut self, settings: &Self::Settings) {
        *self = Self::new(settings);
    }

    fn change_line(&mut self, line: usize) {
        self.next_line = self.next_line.min(line);
    }

    fn highlight_line(&mut self, _line: &str) -> Self::Iterator<'_> {
        // A large scroll jump can still make Iced visit intermediate lines.
        // Each line is a direct lookup into the spans prepared by the worker.
        let line = self.next_line;
        self.next_line += 1;
        let highlights = &self.highlights.0;
        let tokens = highlights
            .line_offsets
            .get(line..=self.next_line)
            .map_or(&[][..], |offsets| {
                &highlights.tokens[offsets[0]..offsets[1]]
            });
        JsonLineHighlights {
            tokens: tokens.iter(),
            colors: &self.colors,
        }
    }

    fn current_line(&self) -> usize {
        self.next_line
    }
}

pub(super) fn format_json_color(color: &Color, _theme: &Theme) -> Format<Font> {
    Format {
        color: Some(*color),
        font: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_unicode_strings_escapes_and_clipped_tokens() {
        let preview = concat!(
            "{\n",
            r#"  "clavé\"": "火\\é: true", "#,
            "\n  \"number\": -1.25e+40,",
            "\n  \"flag\": false,",
            "\n  \"value\": null,",
            "\n  \"cut\": \"ñ\\",
        );
        let mut highlighter = JsonHighlighter::new(&JsonHighlightSettings {
            highlights: JsonHighlights::new(preview),
            theme: highlighter::Theme::InspiredGitHub,
        });
        let expected: &[&[&str]] = &[
            &[],
            &[r#""clavé\"""#, r#""火\\é: true""#],
            &["\"number\"", "-1.25e+40"],
            &["\"flag\"", "false"],
            &["\"value\"", "null"],
            &["\"cut\"", "\"ñ\\"],
        ];

        for (line, expected) in preview.split('\n').zip(expected) {
            let highlighted: Vec<_> = highlighter
                .highlight_line(line)
                .map(|(range, _)| &line[range])
                .collect();
            assert_eq!(&highlighted, expected);
        }
    }

    #[test]
    fn reuses_tokens_with_a_new_theme_and_resets_for_a_new_preview() {
        let preview = "\"key\": \"value\"";
        let mut settings = JsonHighlightSettings {
            highlights: JsonHighlights::new(preview),
            theme: highlighter::Theme::SolarizedDark,
        };
        let mut highlighter = JsonHighlighter::new(&settings);
        highlighter.change_line(50);
        assert_eq!(highlighter.current_line(), 0);
        let colors: Vec<_> = highlighter
            .highlight_line(preview)
            .map(|(_, color)| color)
            .collect();
        assert_ne!(colors[0], colors[1]);

        settings.theme = highlighter::Theme::InspiredGitHub;
        highlighter.update(&settings);
        assert_eq!(highlighter.current_line(), 0);
        let new_colors: Vec<_> = highlighter
            .highlight_line(preview)
            .map(|(_, color)| color)
            .collect();
        assert_ne!(new_colors, colors);

        settings.highlights = JsonHighlights::new("42");
        highlighter.update(&settings);
        let ranges: Vec<_> = highlighter
            .highlight_line("42")
            .map(|(range, _)| range)
            .collect();
        assert_eq!(ranges.len(), 1);
        assert_eq!(ranges[0], 0..2);
    }
}

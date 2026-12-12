//! When two texts of code do the same: a site style the person wrote
//! (`school_browser::presets`), however it was laid out or saved. For
//! comparing versions only: the person's text itself, comments and layout
//! included, is what they keep.
use cssparser::{ParseError, Parser, ToCss, Token};

/// The language of a text of code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Language {
    Css,
    JavaScript,
}

impl Language {
    /// A site style's part: its `css` or `js`.
    pub(crate) fn of_part(part: &str) -> Self {
        if part == "css" {
            Self::Css
        } else {
            Self::JavaScript
        }
    }
}

/// `text` in a form two texts share exactly when they are the same code to
/// the browser. Only what the language itself ignores is let go, so a
/// change that does anything is never lost; a change that does nothing may
/// still show.
pub(crate) fn normal(language: Language, text: &str) -> String {
    match language {
        Language::Css => css(text),
        // No JavaScript parser is in the build, and one would cost every
        // platform for a few short scripts: only the line breaks, which the
        // language reads as one, are let go.
        Language::JavaScript => text.replace("\r\n", "\n").replace('\r', "\n"),
    }
}

/// One token as it reads, or the white space between two.
enum Piece {
    Space,
    /// White space next to it changes nothing: `;`, `,` and a `{…}` block.
    Tight(String),
    Plain(String),
}

/// A style sheet as its tokens, without comments or the white space CSS
/// ignores. Tokens are kept apart (`\0`, which CSS reads as U+FFFD), so
/// `a/**/b` stays two names.
fn css(text: &str) -> String {
    joined(pieces(&mut Parser::new(text)))
}

fn pieces(parser: &mut Parser<'_>) -> Vec<Piece> {
    let mut found = Vec::new();
    while let Ok(token) = parser.next_including_whitespace_and_comments() {
        let token = token.clone();
        let close = match token {
            Token::Comment(_) => continue,
            Token::WhiteSpace(_) => {
                if !matches!(found.last(), Some(Piece::Space)) {
                    found.push(Piece::Space);
                }
                continue;
            }
            Token::Semicolon | Token::Comma => {
                found.push(Piece::Tight(token.to_css_string()));
                continue;
            }
            Token::Function(_) | Token::ParenthesisBlock => ")",
            Token::SquareBracketBlock => "]",
            Token::CurlyBracketBlock => "}",
            _ => {
                found.push(Piece::Plain(token.to_css_string()));
                continue;
            }
        };
        let inner = parser
            .parse_nested_block(|block| Ok::<_, ParseError<()>>(pieces(block)))
            .map(joined)
            .unwrap_or_default();
        let block = format!("{}\0{inner}\0{close}", token.to_css_string());
        found.push(if token == Token::CurlyBracketBlock {
            Piece::Tight(block)
        } else {
            Piece::Plain(block)
        });
    }
    found
}

/// The pieces of one block, without white space at its ends or next to a
/// piece it does not matter beside. White space elsewhere, as between two
/// selectors, is kept.
fn joined(pieces: Vec<Piece>) -> String {
    let tight = |piece: Option<&Piece>| matches!(piece, None | Some(Piece::Tight(_)));
    let mut words = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Space => {
                if !tight(index.checked_sub(1).and_then(|before| pieces.get(before)))
                    && !tight(pieces.get(index + 1))
                {
                    words.push(" ");
                }
            }
            Piece::Tight(word) | Piece::Plain(word) => words.push(word),
        }
    }
    words.join("\0")
}

#[cfg(test)]
#[path = "tests/code.rs"]
mod tests;

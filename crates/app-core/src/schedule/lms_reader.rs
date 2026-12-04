//! The document crossing the shell boundary. Each text block is a single selectable
//! run; tables and file lists already have their own native views.
use super::lms_html::{
    mark_rows, project, LineStyle, LocalizedRichDoc, RichBlock, RichDoc, RichFile, RichSpan,
    RichTableRow,
};
use crate::locale::ContentLanguage;
use adpt_isct::lms::ForumPost;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct TextLine {
    pub style: LineStyle,
    /// Separator and optional list marker when drawing one continuous native string.
    pub prefix: String,
    pub spans: Vec<RichSpan>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ReaderBlock {
    Text { lines: Vec<TextLine> },
    Rule,
    Table { rows: Vec<RichTableRow> },
    Files { files: Vec<RichFile> },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct ReaderPost {
    pub id: String,
    pub title: String,
    pub source_url: String,
    pub posted_at: Option<String>,
    pub excerpt: String,
    pub blocks: Vec<ReaderBlock>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ReaderDoc {
    pub blocks: Vec<ReaderBlock>,
    pub posts: Vec<ReaderPost>,
    /// Plain text for desktop outline search, MCP and assignment briefs.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<String>"))]
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct LocalizedReaderDoc {
    pub preferred: ReaderDoc,
    pub original: Option<ReaderDoc>,
}

impl From<RichDoc> for ReaderDoc {
    fn from(doc: RichDoc) -> Self {
        #[cfg(any(test, feature = "desktop-workspaces"))]
        let text = doc.plain_text();
        #[cfg(not(any(test, feature = "desktop-workspaces")))]
        let text = String::new();
        let mut blocks = Vec::new();
        let mut lines = Vec::new();
        for block in doc.blocks {
            let (style, spans) = match block {
                RichBlock::Line { style, spans } => (style, spans),
                RichBlock::Table { rows } => {
                    flush(&mut lines, &mut blocks);
                    blocks.push(ReaderBlock::Table { rows });
                    continue;
                }
                RichBlock::Files { files } => {
                    flush(&mut lines, &mut blocks);
                    blocks.push(ReaderBlock::Files { files });
                    continue;
                }
                RichBlock::Rule => {
                    flush(&mut lines, &mut blocks);
                    blocks.push(ReaderBlock::Rule);
                    continue;
                }
            };
            let separator = match (lines.last(), &style) {
                (None, _) => "",
                (
                    Some(TextLine {
                        style: LineStyle::ListItem { .. },
                        ..
                    }),
                    LineStyle::ListItem { .. },
                ) => "\n",
                _ => "\n\n",
            };
            let mut prefix = separator.to_owned();
            if let LineStyle::ListItem { depth, number } = &style {
                // Builder::depth starts at one. A debug build catches a broken producer.
                debug_assert!(*depth > 0);
                prefix.push_str(&"\u{2003}".repeat((*depth - 1) as usize));
                prefix.push_str(&number.map_or_else(|| "•  ".to_owned(), |n| format!("{n}. ")));
            }
            lines.push(TextLine {
                style,
                prefix,
                spans,
            });
        }
        flush(&mut lines, &mut blocks);
        Self {
            blocks,
            posts: Vec::new(),
            text,
        }
    }
}
fn flush(lines: &mut Vec<TextLine>, blocks: &mut Vec<ReaderBlock>) {
    if !lines.is_empty() {
        blocks.push(ReaderBlock::Text {
            lines: std::mem::take(lines),
        });
    }
}

impl From<LocalizedRichDoc> for LocalizedReaderDoc {
    fn from(doc: LocalizedRichDoc) -> Self {
        Self {
            preferred: doc.preferred.into(),
            original: doc.original.map(Into::into),
        }
    }
}

impl LocalizedReaderDoc {
    pub(crate) fn add_posts(&mut self, posts: Vec<ForumPost>, language: Option<ContentLanguage>) {
        for post in posts {
            let body = project(&post.body_html, true, language);
            if body.original.is_some() && self.original.is_none() {
                self.original = Some(self.preferred.clone());
            }
            let preferred = ReaderDoc::from(body.preferred);
            if let Some(original) = &mut self.original {
                match body.original {
                    Some(source) => original.append_post(&post, source.into()),
                    None => original.append_post(&post, preferred.clone()),
                }
            }
            self.preferred.append_post(&post, preferred);
        }
    }
    pub(super) fn mark_schedule(&mut self, current: Option<u32>) {
        for doc in std::iter::once(&mut self.preferred).chain(&mut self.original) {
            for block in doc
                .blocks
                .iter_mut()
                .chain(doc.posts.iter_mut().flat_map(|p| &mut p.blocks))
            {
                if let ReaderBlock::Table { rows } = block {
                    mark_rows(rows, current);
                }
            }
        }
    }
}
impl ReaderDoc {
    pub(super) fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.posts.is_empty()
    }
    fn append_post(&mut self, post: &ForumPost, body: Self) {
        #[cfg(any(test, feature = "desktop-workspaces"))]
        append_post_text(&mut self.text, &post.title, &body.text);
        #[cfg(any(test, feature = "desktop-workspaces"))]
        let excerpt = body
            .text
            .split_whitespace()
            .enumerate()
            .flat_map(|(i, word)| (i > 0).then_some(' ').into_iter().chain(word.chars()))
            .take(140)
            .collect();
        #[cfg(not(any(test, feature = "desktop-workspaces")))]
        let excerpt = String::new();
        self.posts.push(ReaderPost {
            id: post.id.clone(),
            title: post.title.clone(),
            source_url: post.source_url.clone(),
            posted_at: post.posted_at.clone(),
            excerpt,
            blocks: body.blocks,
        });
    }
}

/// Plain text used by both the course MCP tool and the outline index.
#[cfg(any(test, feature = "desktop-workspaces"))]
pub(crate) fn append_post_text(out: &mut String, title: &str, body: &str) {
    for part in [title, body].into_iter().filter(|s| !s.is_empty()) {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(part);
    }
}

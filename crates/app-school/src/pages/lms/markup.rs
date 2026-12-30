//! Copying a part of a page: a faithful re-serialization of its subtree, with
//! URLs made absolute.
use ego_tree::{NodeId, NodeRef};
use scraper::Node;
use std::{borrow::Cow, collections::HashSet};
use url::Url;

const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

pub(super) struct Writer<'u> {
    pub(super) base: &'u Url,
    pub(super) skip: HashSet<NodeId>,
}

impl Writer<'_> {
    pub(super) fn inner(&self, node: NodeRef<'_, Node>) -> String {
        let mut out = String::new();
        for child in node.children() {
            self.node(child, &mut out);
        }
        out
    }

    pub(super) fn outer(&self, node: NodeRef<'_, Node>) -> String {
        let mut out = String::new();
        self.node(node, &mut out);
        out
    }

    fn node(&self, node: NodeRef<'_, Node>, out: &mut String) {
        match node.value() {
            Node::Text(text) => escape(text, false, out),
            Node::Element(element) => {
                if self.skip.contains(&node.id()) {
                    return;
                }
                let name = element.name();
                out.push('<');
                out.push_str(name);
                for (attribute, value) in element.attrs() {
                    let value = if matches!(attribute, "href" | "src") {
                        // A URL that cannot be resolved is dropped, as before.
                        match self.base.join(value) {
                            Ok(url) => Cow::Owned(url.to_string()),
                            Err(_) => continue,
                        }
                    } else {
                        Cow::Borrowed(value)
                    };
                    out.push(' ');
                    out.push_str(attribute);
                    out.push_str("=\"");
                    escape(&value, true, out);
                    out.push('"');
                }
                out.push('>');
                if VOID.contains(&name) {
                    return;
                }
                for child in node.children() {
                    self.node(child, out);
                }
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
            Node::Comment(_) | Node::Doctype(_) | Node::ProcessingInstruction(_) => {}
            _ => {
                for child in node.children() {
                    self.node(child, out);
                }
            }
        }
    }

    /// Text, an image or a link survives the skipped parts.
    pub(super) fn meaningful(&self, node: NodeRef<'_, Node>) -> bool {
        node.children().any(|child| match child.value() {
            Node::Text(text) => !text.trim().is_empty(),
            Node::Element(element) => {
                !self.skip.contains(&child.id())
                    && (element.name() == "img"
                        || (element.name() == "a" && element.attr("href").is_some())
                        || self.meaningful(child))
            }
            _ => false,
        })
    }
}

fn escape(raw: &str, attribute: bool, out: &mut String) {
    for character in raw.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            other => out.push(other),
        }
    }
}

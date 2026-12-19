//! How the sites in the views look: style sheets and a script of the
//! caller's, put into each page from the start of its document.

use super::{Browser, BrowserError};

/// What the pages of one site take.
pub struct Look {
    /// The site's marker, as the caller's expression gives it for a page.
    pub site: String,
    pub sheets: Vec<String>,
    pub script: String,
}

fn json<T: serde::Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

/// The scripts every view and popup runs at the start of each document,
/// before the page's own scripts and its first paint (`Browser::set_look`).
/// `site_of_page` is a JS expression giving the marker of the page it runs in,
/// or `""` for a page no look is for.
///
/// The first marks the page with its site, in the `data-*` attribute whose
/// `dataset` name is `attribute`, which the CSS scopes its rules with, and
/// puts the site's style sheets in at once. They stay the root's last
/// children, after the page's own sheets, so they win the same ties as when
/// they came after the page had loaded.
/// A page that writes itself anew (`document.open`) runs the scripts
/// again in the same document, where the last run's observer lives on: the
/// new one ends it, or the two would move their sheets past each other
/// forever and hang the page.
///
/// Each site's script is a script of its own, so a mistake in one stops only
/// that one. It runs once the page has loaded and its own load handlers have
/// run, since it looks at what the page builds as it loads.
pub fn document_scripts(site_of_page: &str, attribute: &str, looks: Vec<Look>) -> Vec<String> {
    if looks.is_empty() {
        return Vec::new();
    }
    // A map in key order, so the same looks give the same script.
    let sheets: serde_json::Map<_, _> = looks
        .iter()
        .map(|look| (look.site.clone(), serde_json::json!(look.sheets)))
        .collect();
    let mut scripts = vec![format!(
        r#"(()=>{{const site={site_of_page};const sheets={sheets}[site];if(!sheets)return;const d=document;const styles=sheets.map(css=>{{const s=d.createElement("style");s.textContent=css;return s}});const keep=()=>{{const r=d.documentElement;if(!r)return;r.dataset.{attribute}=site;watch.observe(r,{{childList:true}});if(r.lastElementChild!==styles[styles.length-1])r.append(...styles)}};const watch=new MutationObserver(keep),key=Symbol.for("web-view.look");d[key]?.disconnect();d[key]=watch;watch.observe(d,{{childList:true}});keep()}})()"#,
        sheets = json(&sheets),
    )];
    scripts.extend(looks.into_iter().map(|look| {
        format!(
            "(()=>{{if({site_of_page}!=={page})return;const run=()=>{{{script}\n}};addEventListener(\"load\",()=>setTimeout(run),{{once:true}})}})()",
            page = json(&look.site),
            script = look.script,
        )
    }));
    scripts
}

/// Sends `scripts` to the views unless they are the ones `sent` last. The
/// caller holds `sent` meanwhile, so the last change is the last sent.
pub fn send_look<S>(
    browser: &dyn Browser<S>,
    sent: &mut Vec<String>,
    scripts: Vec<String>,
) -> Result<(), BrowserError> {
    if *sent != scripts {
        browser.set_look(scripts.clone())?;
        *sent = scripts;
    }
    Ok(())
}

//! Which views and popups are open, what the host last reported of each, and
//! which of them is in front. Plain data: the caller locks it, and acts on
//! what a report changed.

use super::{ActionId, BrowserId, FailedLoad, History, PageId, Surface};
use std::{collections::HashMap, hash::Hash};

/// Popups one view may hold at once, nested ones included.
const MAX_POPUPS: usize = 8;

/// What the host last reported of one view or popup.
#[derive(Debug, Default)]
pub struct PageState {
    /// The last page it reported loaded or failed; none yet at 0.
    sequence: u64,
    address: Option<String>,
    history: History,
    failure: Option<FailedLoad>,
}

impl PageState {
    /// The address of the page it shows, once it reported one.
    pub fn url(&self) -> Option<&str> {
        self.address().filter(|_| self.sequence > 0)
    }

    /// The address of the page it shows, or the one it was opened at.
    pub fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Nowhere to go until the host reports otherwise.
    pub fn history(&self) -> History {
        self.history
    }

    pub fn failure(&self) -> Option<&FailedLoad> {
        self.failure.as_ref()
    }

    /// Page `sequence` arrived at `url`; `false` for a late report.
    pub fn arrived(&mut self, sequence: u64, url: Option<String>) -> bool {
        let later = sequence > self.sequence;
        if later {
            self.sequence = sequence;
            self.address = url;
            self.failure = None;
        }
        later
    }

    /// Page `sequence` did not load; `false` for a late report.
    pub fn failed(&mut self, sequence: u64, failure: FailedLoad) -> bool {
        let later = sequence > self.sequence;
        if later {
            self.sequence = sequence;
            self.failure = Some(failure);
        }
        later
    }

    pub fn history_changed(&mut self, history: History) {
        self.history = history;
    }
}

/// A view, or a popup over one, with the caller's `W` on it.
pub struct Window<S, W> {
    id: BrowserId<S>,
    /// The view or popup whose page opened it; `None` for the view.
    opener: Option<BrowserId<S>>,
    page: PageState,
    pub own: W,
}

impl<S: Copy, W> Window<S, W> {
    pub fn id(&self) -> BrowserId<S> {
        self.id
    }

    pub fn is_popup(&self) -> bool {
        self.opener.is_some()
    }

    pub fn page(&self) -> &PageState {
        &self.page
    }
}

/// A site's view with the popups over it, and the caller's `V` on the view.
pub struct View<S, V, W> {
    main: Window<S, W>,
    /// In opening order: a popup's opener is the view or a popup before it.
    /// They live and close with the view.
    popups: Vec<Window<S, W>>,
    /// The navigation last sent to the view, until a page arrives or it
    /// fails.
    navigation: Option<ActionId>,
    presenter: Option<String>,
    pub own: V,
}

impl<S: Copy, V, W> View<S, V, W> {
    /// The view itself, under its popups.
    pub fn main(&self) -> &Window<S, W> {
        &self.main
    }

    /// The last popup opened, or the view itself.
    pub fn front(&self) -> &Window<S, W> {
        self.popups.last().unwrap_or(&self.main)
    }

    /// How many popups are over the view.
    pub fn popups(&self) -> usize {
        self.popups.len()
    }

    /// The view, then its popups in opening order.
    pub fn windows(&self) -> impl Iterator<Item = &Window<S, W>> {
        std::iter::once(&self.main).chain(&self.popups)
    }

    fn windows_mut(&mut self) -> impl Iterator<Item = &mut Window<S, W>> {
        std::iter::once(&mut self.main).chain(&mut self.popups)
    }

    /// Whether a navigation sent to the view has not ended yet.
    pub fn navigating(&self) -> bool {
        self.navigation.is_some()
    }

    /// The surface that last brought the view on screen.
    pub fn presenter(&self) -> Option<&str> {
        self.presenter.as_deref()
    }
}

/// The open views, one per site `S`, each with the caller's `V` on it and a
/// `W` on it and on each of its popups.
pub struct Views<S, V, W> {
    open: HashMap<S, View<S, V, W>>,
    /// The surface on screen.
    front: Option<Surface<S>>,
    generation: u64,
}

impl<S, V, W> Default for Views<S, V, W> {
    fn default() -> Self {
        Self {
            open: HashMap::new(),
            front: None,
            generation: 0,
        }
    }
}

impl<S: Copy + Eq + Hash, V: Default, W: Default> Views<S, V, W> {
    /// An id no view or popup had before.
    pub fn next_id(&mut self, site: S) -> BrowserId<S> {
        self.generation += 1;
        BrowserId {
            site,
            generation: self.generation,
        }
    }

    /// Records a new view of `site`, opened at `address`.
    pub fn open(&mut self, site: S, address: String) -> BrowserId<S> {
        let id = self.next_id(site);
        let view = View {
            main: Window {
                id,
                opener: None,
                page: PageState {
                    address: Some(address),
                    ..PageState::default()
                },
                own: W::default(),
            },
            popups: Vec::new(),
            navigation: None,
            presenter: None,
            own: V::default(),
        };
        self.open.insert(site, view);
        id
    }

    /// Records a popup a page of `opener` opens; `None` when the view is gone
    /// or holds as many as it may.
    pub fn open_popup(&mut self, opener: BrowserId<S>) -> Option<BrowserId<S>> {
        let id = self.next_id(opener.site);
        let view = self.open.get_mut(&opener.site)?;
        if view.popups.len() >= MAX_POPUPS {
            return None;
        }
        view.popups.push(Window {
            id,
            opener: Some(opener),
            page: PageState::default(),
            own: W::default(),
        });
        Some(id)
    }

    pub fn get(&self, site: S) -> Option<&View<S, V, W>> {
        self.open.get(&site)
    }

    pub fn get_mut(&mut self, site: S) -> Option<&mut View<S, V, W>> {
        self.open.get_mut(&site)
    }

    pub fn iter(&self) -> impl Iterator<Item = (S, &View<S, V, W>)> {
        self.open.iter().map(|(site, view)| (*site, view))
    }

    /// The view or popup `browser`, while that generation is open.
    pub fn window(&self, browser: BrowserId<S>) -> Option<&Window<S, W>> {
        let view = self.open.get(&browser.site)?;
        view.windows().find(|window| window.id == browser)
    }

    pub fn window_mut(&mut self, browser: BrowserId<S>) -> Option<&mut Window<S, W>> {
        let view = self.open.get_mut(&browser.site)?;
        view.windows_mut().find(|window| window.id == browser)
    }

    /// Whether `browser` is a view itself, not a popup over one.
    pub fn is_view(&self, browser: BrowserId<S>) -> bool {
        self.get(browser.site)
            .is_some_and(|view| view.main.id == browser)
    }

    /// The site on screen.
    pub fn on_screen(&self) -> Option<S> {
        self.front.as_ref().map(|front| front.site)
    }

    /// Whether the person sees `browser`: its site is on screen and no popup
    /// is over it.
    pub fn shown(&self, browser: BrowserId<S>) -> bool {
        self.on_screen() == Some(browser.site)
            && self
                .get(browser.site)
                .is_some_and(|view| view.front().id == browser)
    }

    /// Whether `page` is the one its view shows, with no popup over it and
    /// nothing else on its way.
    pub fn settled(&self, page: PageId<S>) -> bool {
        self.get(page.browser.site).is_some_and(|view| {
            view.main.id == page.browser
                && view.main.page.sequence == page.sequence
                && view.navigation.is_none()
                && view.popups.is_empty()
        })
    }

    /// Whether `surface` is the one on screen.
    pub fn presents(&self, surface: &str) -> bool {
        self.front.as_ref().is_some_and(|front| front.id == surface)
    }

    /// `front` asks for the screen, and becomes the presenter of its site's
    /// view; `None` gives the screen up. Answers whether that changes what is
    /// on screen, which `bring_to_front` then records.
    pub fn claim(&mut self, front: Option<&Surface<S>>) -> bool {
        if let Some(front) = front {
            if let Some(view) = self.open.get_mut(&front.site) {
                view.presenter = Some(front.id.clone());
            }
        }
        self.front.as_ref() != front
    }

    pub fn bring_to_front(&mut self, front: Option<Surface<S>>) {
        self.front = front;
    }

    /// Navigation `action` goes to `browser`, which leaves the failure it may
    /// fix behind; answers whether there was one.
    pub fn sent(&mut self, browser: BrowserId<S>, action: ActionId) -> bool {
        if let Some(view) = self.open.get_mut(&browser.site) {
            if view.main.id == browser {
                view.navigation = Some(action);
            }
        }
        self.window_mut(browser)
            .is_some_and(|window| window.page.failure.take().is_some())
    }

    /// `page` arrived at `url`. `false`, and nothing recorded, for a report
    /// that is late: its view or popup is gone, has shown a later page, or
    /// was sent elsewhere since `cause`.
    pub fn arrived(&mut self, page: PageId<S>, cause: Option<ActionId>, url: String) -> bool {
        self.ended(page, cause, |state| state.arrived(page.sequence, Some(url)))
    }

    /// `page` did not load; `false` as for `arrived`.
    pub fn failed(
        &mut self,
        page: PageId<S>,
        cause: Option<ActionId>,
        failure: FailedLoad,
    ) -> bool {
        self.ended(page, cause, |state| state.failed(page.sequence, failure))
    }

    /// A load of `page`'s view or popup ended, as `record` says. A view ends
    /// the navigation sent to it, or the one a page started itself.
    fn ended(
        &mut self,
        page: PageId<S>,
        cause: Option<ActionId>,
        record: impl FnOnce(&mut PageState) -> bool,
    ) -> bool {
        if !self.is_view(page.browser) {
            return self
                .window_mut(page.browser)
                .is_some_and(|popup| record(&mut popup.page));
        }
        let Some(view) = self.open.get_mut(&page.browser.site) else {
            return false;
        };
        if cause.is_some_and(|cause| view.navigation != Some(cause)) || !record(&mut view.main.page)
        {
            return false;
        }
        view.navigation = None;
        true
    }

    /// A load of `browser` was refused before it started; `false` when
    /// `browser` is gone.
    pub fn refused(&mut self, browser: BrowserId<S>, failure: FailedLoad) -> bool {
        let window = self.window_mut(browser);
        window
            .map(|window| window.page.failure = Some(failure))
            .is_some()
    }

    /// Where `browser`'s own history can go; `false` when `browser` is gone.
    pub fn history_changed(&mut self, browser: BrowserId<S>, history: History) -> bool {
        let window = self.window_mut(browser);
        window
            .map(|window| window.page.history_changed(history))
            .is_some()
    }

    /// The popups the pages of `browser` opened themselves.
    pub fn opened_by(&self, browser: BrowserId<S>) -> Vec<BrowserId<S>> {
        self.get(browser.site).map_or_else(Vec::new, |view| {
            let popups = view.popups.iter();
            popups
                .filter(|popup| popup.opener == Some(browser))
                .map(|popup| popup.id)
                .collect()
        })
    }

    /// Forgets the popup `popup` and every popup opened from it, and answers
    /// which those were: the ones to dispose.
    pub fn close_popup(&mut self, popup: BrowserId<S>) -> Vec<BrowserId<S>> {
        let mut closed = Vec::new();
        if let Some(view) = self.open.get_mut(&popup.site) {
            // Opening order puts every popup after its opener.
            view.popups.retain(|open| {
                let goes =
                    open.id == popup || open.opener.is_some_and(|opener| closed.contains(&opener));
                if goes {
                    closed.push(open.id);
                }
                !goes
            });
        }
        closed
    }

    /// Forgets the view `browser` with its popups; `None` when `browser` is
    /// not a view that is open.
    pub fn close(&mut self, browser: BrowserId<S>) -> Option<View<S, V, W>> {
        self.is_view(browser)
            .then(|| self.open.remove(&browser.site))
            .flatten()
    }

    /// Forgets every view; the surface on screen stays.
    pub fn close_all(&mut self) -> Vec<View<S, V, W>> {
        self.open.drain().map(|(_, view)| view).collect()
    }
}

#[cfg(test)]
#[path = "../tests/web_view__views.rs"]
mod tests;

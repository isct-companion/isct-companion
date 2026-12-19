//! What is on screen, and since when a site is out of the person's sight.
//! What a long absence means is the caller's to decide.

use super::Surface;
use chrono::{DateTime, Utc};
use std::{collections::HashMap, hash::Hash, time::Duration};

pub struct Screen<S> {
    front: Option<Surface<S>>,
    /// The app itself is out of sight, so the site on screen is not seen.
    app_away: bool,
    /// When each site last left the person's sight, until it comes back.
    unseen: HashMap<S, DateTime<Utc>>,
}

impl<S> Default for Screen<S> {
    fn default() -> Self {
        Self {
            front: None,
            app_away: false,
            unseen: HashMap::new(),
        }
    }
}

impl<S: Copy + Eq + Hash> Screen<S> {
    /// The site on screen.
    pub fn site(&self) -> Option<S> {
        self.front.as_ref().map(|front| front.site)
    }

    /// The site the person sees: the one on screen while the app is in front.
    pub fn seen(&self) -> Option<S> {
        self.site().filter(|_| !self.app_away)
    }

    /// The surface on screen.
    pub fn front(&self) -> Option<&Surface<S>> {
        self.front.as_ref()
    }

    /// `front` takes the screen at `now`. Answers the site that came back into
    /// the person's sight, and how long it was away.
    pub fn bring_to_front(
        &mut self,
        front: Option<Surface<S>>,
        now: DateTime<Utc>,
    ) -> Option<(S, Duration)> {
        let before = self.seen();
        self.front = front;
        self.sight_changed(before, now)
    }

    /// The app came in front or went away at `now`; answers as
    /// `bring_to_front` does.
    pub fn app_focus(&mut self, active: bool, now: DateTime<Utc>) -> Option<(S, Duration)> {
        let before = self.seen();
        self.app_away = !active;
        self.sight_changed(before, now)
    }

    /// A clock set back counts as no time away.
    fn sight_changed(&mut self, before: Option<S>, now: DateTime<Utc>) -> Option<(S, Duration)> {
        let after = self.seen();
        if before == after {
            return None;
        }
        if let Some(left) = before {
            self.unseen.insert(left, now);
        }
        let back = after?;
        let since = self.unseen.remove(&back)?;
        Some((back, (now - since).to_std().ok()?))
    }
}

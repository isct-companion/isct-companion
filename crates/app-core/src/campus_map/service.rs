//! The active campus map page and the cache of its committed export.
use super::*;

/// The map reads of one store and its one page: the page is a full-screen
/// cover, so opening one replaces any other, and a page the shell left
/// without closing is dropped by the next `open`. An open takes its id when
/// it is asked for and installs its page only if no later open or close came
/// meanwhile. The parsed file is kept while it and the room table stay the
/// same. Active pages rebind by stable ID.
pub struct CampusMapService {
    store: DataStore,
    loaded: Mutex<Option<Arc<Map>>>,
    page: Mutex<OpenPage>,
}

/// The latest open or close and the page it installed; ids only rise, so
/// an older one is stale.
#[derive(Default)]
struct OpenPage {
    last: u64,
    page: Option<Page>,
}

impl CampusMapService {
    pub fn new(store: DataStore) -> Self {
        Self {
            store,
            loaded: Mutex::new(None),
            page: Mutex::new(OpenPage::default()),
        }
    }

    /// The stored file, parsed; `None` until one is stored.
    pub(super) fn map(&self) -> Result<Option<Arc<Map>>, CampusMapError> {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(hash) = self.store.campus_map_hash()? else {
            *loaded = None;
            return Ok(None);
        };
        // A newer table names other places, so it makes another map.
        let rooms = self.store.room_table_version();
        let version = |hash: &str| format!("{hash}-{rooms}");
        if let Some(map) = loaded.as_ref() {
            if map.hash == version(&hash) {
                return Ok(Some(map.clone()));
            }
        }
        let Some((hash, gz)) = self.store.campus_map_file()? else {
            *loaded = None;
            return Ok(None);
        };
        let table = self.store.room_table()?;
        let map = Arc::new(Map::new(
            export::read(&gz).map_err(|error| CampusMapError::Invalid(error.0))?,
            table,
            version(&hash),
        ));
        *loaded = Some(map.clone());
        Ok(Some(map))
    }

    /// The content language names read in, the maps app the card's links
    /// open in, and the view a room picked by name opens in (the flat map
    /// unless the person chose the overview).
    fn preferences(&self) -> Result<page::Preferences, CampusMapError> {
        let workspace = self.store.load_fields(&[])?;
        let setting = |key: &str| {
            workspace
                .pointer(&format!("/settings/{key}"))
                .and_then(serde_json::Value::as_str)
        };
        Ok(page::Preferences {
            language: ContentLanguage::of(&workspace),
            maps: map::MapsApp::from_setting(setting("mapsApp")),
            rooms_in_overview: setting("campusMapRoomView") == Some("overview"),
        })
    }

    /// Whether the locally stored map can resolve a course location.
    pub fn has(&self, room: &str) -> Result<bool, CampusMapError> {
        Ok(self.map()?.is_some_and(|map| map.has(room)))
    }

    /// The places a search box's text names, best first.
    pub fn search(&self, page: u64, query: &str) -> Result<CampusMapSearch, CampusMapError> {
        self.with_page(page, |current| current.search(page, query))?
            .ok_or(CampusMapError::Unavailable)
    }

    /// Takes the id of a new page, dropping the current one. Called when
    /// the shell asks to open, before the file is loaded, so opens and
    /// closes take effect in the order the shell made them.
    pub fn reserve(&self) -> u64 {
        let mut open = self.page.lock().unwrap_or_else(PoisonError::into_inner);
        open.last += 1;
        open.page = None;
        open.last
    }

    /// Opens the reserved page on a room string, its first target chosen and
    /// the camera framed on it, or none chosen where the string does not say
    /// which is meant; on no string, nothing selected and the main
    /// campus in view. A page a later open or close superseded is answered
    /// but never installed.
    pub fn open(&self, page: u64, room: Option<&str>) -> Result<CampusMapScene, CampusMapError> {
        let map = self.map()?.ok_or(CampusMapError::Unavailable)?;
        let mut opened = Page::open(map, self.preferences()?, room);
        let scene = opened.scene(page).unwrap_or_else(|| opened.render(page));
        let mut open = self.page.lock().unwrap_or_else(PoisonError::into_inner);
        if open.last == page {
            open.page = Some(opened);
        }
        Ok(scene)
    }

    /// Applies one intent to the page. `None` when nothing drawn changed,
    /// which most camera moves are, and for a page that is no longer open.
    pub fn send(
        &self,
        page: u64,
        data_hash: &str,
        intent: CampusMapIntent,
    ) -> Result<Option<CampusMapScene>, CampusMapError> {
        Ok(self
            .with_page(page, |current| {
                if current.data_hash() == data_hash {
                    current.apply(intent);
                }
                current.scene(page)
            })?
            .flatten())
    }

    /// Read or modify a page under the same lock as its file-version switch.
    fn with_page<T>(
        &self,
        page: u64,
        read: impl FnOnce(&mut Page) -> T,
    ) -> Result<Option<T>, CampusMapError> {
        let mut open = self.page.lock().unwrap_or_else(PoisonError::into_inner);
        if open.last != page {
            return Ok(None);
        }
        let Some(current) = open.page.as_mut() else {
            return Ok(None);
        };
        let map = self.map()?.ok_or(CampusMapError::Unavailable)?;
        if !current.draws(&map) {
            current.replace_map(map);
        }
        Ok(Some(read(current)))
    }

    /// Drops the page when the shell no longer shows it, and any open still
    /// loading.
    pub fn close(&self) {
        let mut open = self.page.lock().unwrap_or_else(PoisonError::into_inner);
        open.last += 1;
        open.page = None;
    }
}

#[cfg(all(test, campus_map_export, rooms_export))]
#[path = "../tests/campus_map__service.rs"]
mod tests;

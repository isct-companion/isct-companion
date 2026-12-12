//! The campus map: Isct-Data's export (format 3, `campus-map/v3`), where the
//! rooms and buildings the room table names are (`crate::rooms`), and the map
//! page itself.
//! Core downloads and stores the file (`reference_refresh`, the `campus_map`
//! cache table). Browse offers the reference download before the first file arrives.
//!
//! The page is Core's: shells open it, on a room string or on none, forward what the
//! person does as [`CampusMapIntent`]s and draw the [`CampusMapScene`] each
//! answer carries with their own map API, by role. Which building and floor
//! show, what is selected, what the card says, which marks are drawn and
//! where the camera goes are all decided here (`page`).
//!
//! Every `pub` serde type in this file crosses the FFI as a record
//! (`app-ffi/build.rs`); the export's own shape stays in `export`.
mod export;
mod geometry;
mod map;
mod page;
pub(crate) mod photos;
mod search;
mod service;
pub use service::CampusMapService;

use crate::data::{DataError, DataStore};
use crate::locale::ContentLanguage;
use map::Map;
use page::Page;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, PoisonError};

/// The format this app reads, and its `index.json` key (`campusMap["3"]`).
pub(crate) const FORMAT_VERSION: u32 = 3;
/// The `.gz` download is refused beyond this; the export aims at 0.5 MB.
pub(crate) const MAX_COMPRESSED_BYTES: usize = 8 * 1024 * 1024;
/// The decompressed JSON is refused beyond this (contract v3).
pub(crate) const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;

/// WGS84 degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapPoint {
    pub latitude: f64,
    pub longitude: f64,
}

/// A box in WGS84 degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapBounds {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

/// One outer ring, then its holes; each ring is closed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapPolygon {
    pub rings: Vec<Vec<CampusMapPoint>>,
}

/// One floor of a building (B1 = -1, 1F = 0).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapLevel {
    pub id: String,
    pub ordinal: i32,
    /// `B1`, `2F`.
    pub name: String,
    /// The floor the building's main entrance is on, entered from the
    /// street: the picker marks it.
    pub street: bool,
    /// The export has its plan. In the stack the picker also lists the
    /// floors between two with plans (W9's 4F to 6F), which have none and
    /// cannot be picked.
    pub has_plan: bool,
    /// The building has an entrance on this floor: the picker marks every
    /// such floor, the street floor first among them.
    pub entered: bool,
    pub base_m: f64,
    /// The floor plate including interior rings, only in the whole-building overview.
    pub outline: Vec<CampusMapPolygon>,
    /// Only the current plate carries its interactive indoor drawing.
    pub plan: Option<CampusMapFloorPlan>,
}

/// The interior layers, room labels and amenities of the flat map, registered to this floor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapFloorPlan {
    pub bounds: CampusMapBounds,
    pub layers: Vec<CampusMapLayer>,
    pub labels: Vec<CampusMapMark>,
}

/// Where the camera settled after the person moved it: the part of the map
/// they can see, the screen less the search bar, the card, the level picker
/// and the safe area, as its corners on the ground (a rotated map gives a
/// rotated box). Shells report only the person's own moves, never one of
/// theirs for a [`CampusMapFraming`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapCamera {
    pub center: CampusMapPoint,
    pub top_left: CampusMapPoint,
    pub top_right: CampusMapPoint,
    pub bottom_right: CampusMapPoint,
    pub bottom_left: CampusMapPoint,
}

/// A place the person picked, by its stable id in the export.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CampusMapPlace {
    Building {
        id: String,
    },
    Room {
        id: String,
    },
    /// A floor plan's unit, as its room mark names it.
    Unit {
        id: String,
    },
    Entrance {
        id: String,
    },
}

/// The surface visible under one confirmed overview tap. Point coordinates
/// belong to that surface (the selected floor or the exposed ground).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CampusMapStackHit {
    /// An informational badge consumes the tap and preserves the selection.
    Amenity,
    Label {
        unit_id: String,
    },
    Floor {
        point: CampusMapPoint,
    },
    Ground {
        point: CampusMapPoint,
    },
    Covered,
}

/// What the person did on the map page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CampusMapIntent {
    /// Picked one of the card's candidates, by its index there.
    Choose { index: u32 },
    /// The person moved the camera, and it settled.
    Camera { camera: CampusMapCamera },
    /// Picked a floor in the level picker.
    Level { id: String },
    /// Tapped the map anywhere but a mark, on the floor drawn then (`None`
    /// with no floor drawn): a unit of that floor, else a building, else
    /// nothing, which closes the card. A tap on a floor the page no longer
    /// shows changes nothing. `metres_per_point` is the map's scale at the
    /// tap, which sets how near a footprint a tap must be.
    Tap {
        point: CampusMapPoint,
        level_id: Option<String>,
        metres_per_point: f64,
        mark: Option<CampusMapPlace>,
    },
    StackTap {
        level_id: String,
        hit: CampusMapStackHit,
    },
    /// Activated a visible map symbol with a screen reader.
    Activate {
        place: CampusMapPlace,
        level_id: Option<String>,
    },
    /// Picked a search result or an item from the place card.
    Select { place: CampusMapPlace },
    /// Reconcile the page with the latest locally committed export.
    Refresh,
    /// Closed the card: nothing is selected.
    Clear,
    /// Shows the building's floors as a stack seen at an angle, or one floor
    /// again.
    Stack { on: bool },
    /// The person asked where they are; `point` is the system's position.
    /// The building holding it, else the nearest within a short walk, is
    /// selected and framed on its floor; farther off, only the position is
    /// framed.
    Locate { point: CampusMapPoint },
}

/// What a layer of the scene is, which decides its colours: shells map each
/// role to their theme.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CampusMapLayerRole {
    /// Every building but the emphasized one, drawn on every zoom under the
    /// floor (above roads, below labels).
    Footprint,
    /// The building in focus, else the chosen room's building.
    FocusedFootprint,
    /// The shown floor's outline; this and every role below it are drawn
    /// above the base map's labels.
    LevelOutline,
    /// Classrooms, filled; other units have no fill.
    Classroom,
    /// Grey on the source plan: fittings and hairlines, under the walls.
    DetailLine,
    /// Black on the source plan: walls.
    WallLine,
    /// The selected room, over the plan.
    Highlight,
}

/// One drawn layer: polygons, or lines. A line layer has one physical width.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapLayer {
    /// Stable for the same content; shells key their drawing on it.
    pub id: String,
    pub role: CampusMapLayerRole,
    pub polygons: Vec<CampusMapPolygon>,
    pub lines: Vec<Vec<CampusMapPoint>>,
    /// Metres for a line (zero for a hairline), unused for a polygon.
    pub width_m: f64,
}

/// A mark's kind and what it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CampusMapMarkKind {
    /// A room's code or a unit's name; `highlighted` for the selected room,
    /// drawn larger and in the accent. Picking it selects `unit_id`.
    Room {
        unit_id: String,
        label: String,
        highlighted: bool,
    },
    /// An amenity's icon. `key` is stable lowercase (`restroom-male`):
    /// shells name the icon and the spoken name after it. `tone` colours
    /// its badge.
    Amenity {
        key: String,
        tone: CampusMapAmenityTone,
    },
    /// A building's name at its centre, on every building but the one
    /// selected or whose floor is shown. Picking it selects the building.
    Building { building_id: String, label: String },
    /// A way into the building, which the person can tap.
    Entrance {
        entrance_id: String,
        name: Option<String>,
        selected: bool,
    },
}

/// The class of an amenity, which colours its badge (slotledger
/// `approach/campus-map-icons`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CampusMapAmenityTone {
    /// Red: an AED.
    Aed,
    /// Blue: restrooms of every kind.
    Restroom,
    /// Green: places to stay (lounges, rest and study rooms).
    Stay,
    /// Grey: stairs and elevators.
    Passage,
}

/// A point mark over the map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapMark {
    /// Unique within a scene.
    pub id: String,
    pub point: CampusMapPoint,
    pub kind: CampusMapMarkKind,
}

/// What the card describes, which its info line names.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CampusMapCardKind {
    /// A building, or one of its entrances picked within its card.
    Building,
    /// A room or a named unit.
    Room,
    /// Nothing yet: the card has only its title, the room string the page
    /// opened on, and the candidates to choose from.
    Question,
}

/// One entrance on a building's card. Picking it selects the entrance in
/// the map, in the same card: its floor shows, it is lit and the card's
/// maps link pins it; nothing leaves the app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapEntranceRow {
    pub entrance_id: String,
    /// The entrance's name, when the export names it.
    pub name: Option<String>,
    /// The floor it is entered on, when the building has floor plans.
    pub level_name: Option<String>,
    /// The entrance selected, lit on the map.
    pub selected: bool,
}

/// One room of an ambiguous spelling.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapCandidate {
    pub label: String,
    pub building_name: String,
    pub chosen: bool,
}

/// The card describes the selected place on the current floor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapCard {
    /// The selected room, unit or building; an entrance's card is its
    /// building's.
    pub title: String,
    pub kind: CampusMapCardKind,
    /// The selection's building, never the camera's.
    pub building_name: String,
    /// Campus name in the selected content language.
    pub campus_name: String,
    /// The selection's floor, when it has one.
    pub level_name: Option<String>,
    /// The target has no room geometry to highlight.
    pub room_unplaced: bool,
    /// The selection's building has no floor plans at all.
    pub no_floor_plans: bool,
    /// The selection as a pin in the maps app the settings name
    /// (`https://maps.apple.com/?ll=…&q=…` or
    /// `https://www.google.com/maps/search/?api=1&query=…`): the entrance
    /// selected, else the first entrance on its card, else its centre. It is
    /// the card's one way out of the app; no route is ever drawn.
    pub maps_url: String,
    /// On a room's card, its building: picking it shows the building's card.
    pub building: Option<CampusMapPlace>,
    /// On a building's card, each of its entrances by name (numbers by
    /// value), unnamed ones last.
    pub entrances: Vec<CampusMapEntranceRow>,
    /// The building to send floor photos of when this build supports uploads: the card offers "Upload
    /// floor photos" beside "Open in Maps".
    pub photo_building_id: Option<String>,
    /// Every place the room string the page opened on names; empty for one.
    /// None is chosen while only the person knows which is meant.
    pub candidates: Vec<CampusMapCandidate>,
}

/// A box Core wants in view, sent one way: the building and floor it shows
/// are already the scene's, and the shell never reports it landed. A key the
/// shell has not applied yet moves the camera once; the same key never does
/// again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapFraming {
    pub key: u64,
    pub bounds: CampusMapBounds,
    /// Bring `bounds` into the visible part by panning as little as needed,
    /// at the same zoom, and not at all when it is already in view: a
    /// tapped room the card would cover. Otherwise fit `bounds` to it.
    pub reveal: bool,
}

/// Everything the map page draws.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapScene {
    /// The page every intent names; an intent naming an older page, which
    /// a later `open` replaced, changes nothing.
    pub page: u64,
    /// Rises with every change: a scene older than the one drawn is dropped.
    pub revision: u64,
    pub data_hash: String,
    /// Bottom to top: the footprints, then the floor shown, if any.
    pub layers: Vec<CampusMapLayer>,
    /// Marks anchored to the flat map.
    pub marks: Vec<CampusMapMark>,
    /// The focused building's floors, top floor first; empty when no floor
    /// is shown.
    pub levels: Vec<CampusMapLevel>,
    pub level_id: Option<String>,
    /// The floor the selected room is on, while the picker lists its
    /// building.
    pub marked_level_id: Option<String>,
    /// `None` while nothing is selected: on a page opened on no room
    /// string, or one the map knows nothing of.
    pub card: Option<CampusMapCard>,
    pub framing: Option<CampusMapFraming>,
    /// The data's credit lines (OpenStreetMap, ODbL), shown on the map.
    pub attribution: Vec<String>,
    /// The level catalogue carries floor plates for an angled overview.
    pub stacked: bool,
    /// The ground at the stacked building's street floor (0): its
    /// footprint. Floors under the street are drawn below it, seen through
    /// it.
    pub stack_ground: Vec<CampusMapPolygon>,
}

/// One search answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapSearchResult {
    /// What selecting it sends.
    pub place: CampusMapPlace,
    /// What the room is called (`crate::rooms`), or the building's name.
    pub title: String,
    pub building_name: String,
    /// Campus name in the selected content language.
    pub campus_name: String,
    /// The room's drawn or directory floor, when known.
    pub level_name: Option<String>,
    /// Found, but not on the floor plans: a building without plans, or a
    /// room with no unit drawn. A directory entry can still supply its floor.
    pub no_floor_plan: bool,
}

/// The answers to one query. `query` is the text asked about, so a shell
/// drops answers to text the person has since changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusMapSearch {
    pub page: u64,
    pub data_hash: String,
    pub query: String,
    pub results: Vec<CampusMapSearchResult>,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum CampusMapError {
    /// Another format than the one this app reads; it is never stored.
    #[error("The campus map file has format {0}; this app reads format {FORMAT_VERSION}.")]
    Format(String),
    #[error("The campus map file is invalid: {0}")]
    Invalid(String),
    #[error("No campus map file is stored yet.")]
    Unavailable,
    #[error("{0}")]
    Storage(String),
    /// A floor photo Core will not send: the shell asked for something the
    /// card did not offer.
    #[error("Not a floor photo the map takes: {0}")]
    PhotoInvalid(String),
    #[error("The floor photo is larger than the inbox takes.")]
    PhotoTooLarge,
    /// This build carries no upload key (a local or fork build).
    #[error("This build cannot send floor photos.")]
    PhotoUnavailable,
    /// The inbox answered with this HTTP status instead of storing it.
    #[error("The photo inbox refused the photo (HTTP {0}).")]
    PhotoRefused(u16),
    #[error("The photo could not be sent: {0}")]
    Network(String),
}

impl From<DataError> for CampusMapError {
    fn from(error: DataError) -> Self {
        Self::Storage(error.to_string())
    }
}

/// A downloaded export, checked before it is stored: the `.gz` bytes the
/// index hash covers, and its units, the rows a suspicious shrink counts.
#[derive(Clone)]
pub(crate) struct CampusMapFile {
    pub(crate) gz: Vec<u8>,
    pub(crate) hash: String,
    pub(crate) units: usize,
}

impl std::fmt::Debug for CampusMapFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CampusMapFile")
            .field("bytes", &self.gz.len())
            .field("hash", &self.hash)
            .field("units", &self.units)
            .finish()
    }
}

impl CampusMapFile {
    /// Unpacks and checks the file as a read would use it; a file this app
    /// cannot read is never stored.
    pub(crate) fn read(gz: Vec<u8>, hash: String) -> Result<Self, CampusMapError> {
        let map = Map::new(export::read(&gz)?, Arc::default(), hash.clone())?;
        Ok(Self {
            units: map.unit_count(),
            gz,
            hash,
        })
    }
}

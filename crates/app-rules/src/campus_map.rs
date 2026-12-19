//! Decode the published campus-map/v3 bytes without storage or map presentation.

use crate::text::locale::Localized;
use serde::Deserialize;
use std::{collections::BTreeMap, io::Read};

/// The format this app reads, and its `index.json` key (`campusMap["3"]`).
pub use crate::freshness::reference::CAMPUS_MAP_FORMAT as FORMAT_VERSION;
/// The `.gz` download is refused beyond this; the export aims at 0.5 MB.
pub const MAX_COMPRESSED_BYTES: usize = 8 * 1024 * 1024;
/// The decompressed JSON is refused beyond this (contract v3).
pub(crate) const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;

/// West, south, east and north in WGS84 degrees.
pub type Rect = [f64; 4];

#[derive(Clone, Debug, thiserror::Error)]
#[error("The campus map file is invalid: {0}")]
pub struct InvalidMap(pub String);

impl crate::error::Coded for InvalidMap {
    fn code(&self) -> crate::error::ErrorCode {
        crate::error::ErrorCode::Storage
    }
}

/// A unit's kind, the export's full list.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitCategory {
    Classroom,
    Room,
    Corridor,
    ElevatorLobby,
    Restroom,
    Stairs,
    Lounge,
    Porch,
}

/// An amenity's kind, the export's full list.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
pub enum AmenityCategory {
    #[serde(rename = "elevator")]
    Elevator,
    #[serde(rename = "stairs")]
    Stairs,
    #[serde(rename = "restroom")]
    Restroom,
    #[serde(rename = "restroom.male")]
    RestroomMale,
    #[serde(rename = "restroom.female")]
    RestroomFemale,
    #[serde(rename = "restroom.wheelchair")]
    RestroomWheelchair,
    #[serde(rename = "aed")]
    Aed,
    #[serde(rename = "lounge")]
    Lounge,
    #[serde(rename = "lounge.women")]
    LoungeWomen,
    #[serde(rename = "lounge.international")]
    LoungeInternational,
    #[serde(rename = "rest_room")]
    RestRoom,
    #[serde(rename = "calm_down")]
    CalmDown,
    #[serde(rename = "study_room")]
    StudyRoom,
}

/// A drawn line's role on the source plans.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineTone {
    /// Black on the source plan: walls.
    Wall,
    /// Grey on the source plan: fittings and hairlines.
    Detail,
}

/// `[lng, lat]`.
pub type Position = [f64; 2];
/// GeoJSON Polygon coordinates: the outer ring, then holes.
pub type Rings = Vec<Vec<Position>>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    pub attribution: Vec<String>,
    pub campuses: BTreeMap<String, Campus>,
    pub buildings: Vec<Building>,
    pub units: Vec<Unit>,
    pub amenities: Vec<Amenity>,
    pub linework: Vec<Linework>,
    pub rooms: Vec<Room>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Campus {
    pub name: Localized,
    pub bounds: Rect,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Building {
    pub id: String,
    pub campus: String,
    pub name: Localized,
    pub codes: Vec<String>,
    pub center: Position,
    /// MultiPolygon coordinates.
    pub footprint: Vec<Rings>,
    pub levels: Vec<Level>,
    /// The floor the main entrance is on, one of `levels`; null only for a
    /// building with no floors.
    pub street_level_id: Option<String>,
    pub entrances: Vec<Entrance>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    pub id: String,
    pub ordinal: i32,
    pub name: String,
    pub outline: Vec<Rings>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entrance {
    pub id: String,
    pub point: Position,
    #[serde(default)]
    pub name: Option<Localized>,
    #[serde(default)]
    pub level_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unit {
    pub id: String,
    pub level_id: String,
    pub category: UnitCategory,
    #[serde(default)]
    pub room_id: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    pub center: Position,
    pub polygon: Rings,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Amenity {
    pub id: String,
    pub level_id: String,
    pub category: AmenityCategory,
    pub point: Position,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Linework {
    pub level_id: String,
    pub tone: LineTone,
    /// The line's physical width, in metres.
    pub width_m: f64,
    /// MultiLineString coordinates.
    pub lines: Vec<Vec<Position>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub id: String,
    pub building_id: String,
    pub level_id: Option<String>,
    pub unit_ids: Vec<String>,
}

/// Unpacks the file (at most [`MAX_JSON_BYTES`]) and parses format 3.
pub fn read(gz: &[u8]) -> Result<Export, InvalidMap> {
    let mut json = Vec::new();
    flate2::read::GzDecoder::new(gz)
        .take(MAX_JSON_BYTES as u64 + 1)
        .read_to_end(&mut json)
        .map_err(|error| InvalidMap(format!("not gzip: {error}")))?;
    if json.len() > MAX_JSON_BYTES {
        return Err(InvalidMap(
            "the unpacked file exceeds the size limit".into(),
        ));
    }
    serde_json::from_slice(&json).map_err(|error| InvalidMap(error.to_string()))
}

/// Downloaded gzip bytes, their index hash and the number of map units.
#[derive(Clone)]
pub struct CampusMapFile {
    pub gz: Vec<u8>,
    pub hash: String,
    pub units: usize,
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
    pub fn read(gz: Vec<u8>, hash: String) -> Result<Self, InvalidMap> {
        Ok(Self {
            units: read(&gz)?.units.len(),
            gz,
            hash,
        })
    }
}

//! One parsed export with its indexes, and the rules over it: which room or
//! building a room string names, which building and floor the camera shows,
//! and what a tap hits. Buildings, levels and units are export indexes here;
//! a level is the index into its building's `levels`.
use super::{
    export::{Building, Export, Position, Rings},
    geometry::{self, Viewport},
    matching::{alias_key, Mention, Patterns},
    search::{Found, Index},
    CampusMapBounds, CampusMapCardKind, CampusMapError, CampusMapLevel, CampusMapPlace,
    CampusMapPoint, CampusMapPolygon,
};
use crate::locale::ContentLanguage;
use std::collections::{HashMap, HashSet};

/// A building comes into focus once it spans this share of the viewport
/// (`Viewport::share`) with the viewport's centre inside its footprint.
/// Starting points, to be tuned on a device.
pub(super) const FOCUS_ENTER_SHARE: f64 = 0.5;
/// The building in focus stays until it spans less than this share or
/// leaves the viewport: the gap keeps a small zoom from flickering.
pub(super) const FOCUS_EXIT_SHARE: f64 = 1.0 / 3.0;
/// A tap this many screen points outside a footprint still picks it, when
/// no footprint holds the tap.
pub(super) const TAP_SLOP_POINTS: f64 = 12.0;

/// Which maps app the card's links open in (the `mapsApp` setting).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MapsApp {
    #[cfg_attr(target_os = "android", allow(dead_code))]
    Apple,
    Google,
}

impl MapsApp {
    /// The setting, read as Apple Maps unless it says Google.
    #[cfg(not(target_os = "android"))]
    pub(super) fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("google") => Self::Google,
            _ => Self::Apple,
        }
    }

    /// Android has no Apple Maps app, so links open Google Maps there even
    /// when a backup from an Apple device chose Apple Maps.
    #[cfg(target_os = "android")]
    pub(super) fn from_setting(_: Option<&str>) -> Self {
        Self::Google
    }
}

pub(super) struct Map {
    pub(super) hash: String,
    pub(super) export: Export,
    patterns: Patterns,
    pub(super) buildings: HashMap<String, usize>,
    /// Level id → (building, level).
    pub(super) levels: HashMap<String, (usize, usize)>,
    pub(super) units: HashMap<String, usize>,
    pub(super) units_by_level: HashMap<String, Vec<usize>>,
    pub(super) amenities_by_level: HashMap<String, Vec<usize>>,
    pub(super) linework_by_level: HashMap<String, Vec<usize>>,
    pub(super) rooms: HashMap<String, usize>,
    /// Entrance id → (building, entrance).
    pub(super) entrances: HashMap<String, (usize, usize)>,
    /// Footprint area per building, square metres.
    areas: Vec<f64>,
    floors: Vec<Vec<CampusMapLevel>>,
    search: Index,
}

/// One room or building a room string names: where the map page opens.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Target {
    pub(super) place: CampusMapPlace,
    /// The room's code, or the words of the string when only the building
    /// is known.
    pub(super) label: String,
    pub(super) kind: CampusMapCardKind,
    pub(super) building: usize,
    pub(super) building_name: String,
    /// The floor known for the selection, independently of the camera.
    pub(super) level: Option<usize>,
    /// All units belonging to the room on the selected floor.
    pub(super) units: Vec<usize>,
    /// Where the camera goes on entry: the room on its floor, else the
    /// building.
    pub(super) focus: geometry::Rect,
}

/// A place a room string names, before it becomes a target.
enum Place {
    Room {
        room: usize,
        level: Option<String>,
    },
    Building {
        building: usize,
        label: String,
        kind: CampusMapCardKind,
        level: Option<String>,
    },
}

fn invalid(what: impl std::fmt::Display) -> CampusMapError {
    CampusMapError::Invalid(what.to_string())
}

pub(super) fn point(position: Position) -> CampusMapPoint {
    CampusMapPoint {
        latitude: position[1],
        longitude: position[0],
    }
}

pub(super) fn polygon(rings: &Rings) -> CampusMapPolygon {
    CampusMapPolygon {
        rings: rings
            .iter()
            .map(|ring| ring.iter().copied().map(point).collect())
            .collect(),
    }
}

pub(super) fn rect_bounds(rect: geometry::Rect) -> CampusMapBounds {
    CampusMapBounds {
        west: rect[0],
        south: rect[1],
        east: rect[2],
        north: rect[3],
    }
}

/// A pin at `position` in the chosen maps app: Apple's titled `label`,
/// Google's by its coordinates (its search link takes no title). Both are
/// plain https links, which open the app when it is installed.
pub(super) fn maps_url(app: MapsApp, position: Position, label: &str) -> String {
    let at = format!("{:.7},{:.7}", position[1], position[0]);
    let url = match app {
        MapsApp::Apple => url::Url::parse_with_params(
            "https://maps.apple.com/",
            [("ll", at), ("q", label.to_owned())],
        ),
        MapsApp::Google => url::Url::parse_with_params(
            "https://www.google.com/maps/search/",
            [("api", "1".to_owned()), ("query", at)],
        ),
    };
    url.map(|url| url.to_string()).unwrap_or_default()
}

impl Map {
    /// Indexes the export and checks that every reference resolves, so no
    /// read below meets a dangling id.
    pub(super) fn new(export: Export, hash: String) -> Result<Self, CampusMapError> {
        let mut buildings = HashMap::new();
        let mut levels = HashMap::new();
        let mut entrances = HashMap::new();
        for (key, campus) in &export.campuses {
            let [west, south, east, north] = campus.bounds;
            if west >= east
                || south >= north
                || campus
                    .name
                    .ja
                    .as_deref()
                    .is_none_or(|s| s.trim().is_empty())
            {
                return Err(invalid(format!(
                    "campus {key} lacks bounds or a Japanese name"
                )));
            }
        }
        for (index, building) in export.buildings.iter().enumerate() {
            if !export.campuses.contains_key(&building.campus) {
                return Err(invalid(format!(
                    "building {} has campus {}",
                    building.id, building.campus
                )));
            }
            if buildings.insert(building.id.clone(), index).is_some() {
                return Err(invalid(format!("building {} is listed twice", building.id)));
            }
            if building
                .name
                .ja
                .as_deref()
                .is_none_or(|ja| ja.trim().is_empty())
            {
                return Err(invalid(format!(
                    "building {} has no Japanese name",
                    building.id
                )));
            }
            // Every building with floors names its street floor, one of its own.
            let street_known = match &building.street_level_id {
                None => building.levels.is_empty(),
                Some(street) => building.levels.iter().any(|level| &level.id == street),
            };
            if !street_known {
                return Err(invalid(format!(
                    "building {} names no street floor of its own",
                    building.id
                )));
            }
            for (level_index, level) in building.levels.iter().enumerate() {
                if levels
                    .insert(level.id.clone(), (index, level_index))
                    .is_some()
                {
                    return Err(invalid(format!("level {} is listed twice", level.id)));
                }
            }
        }
        for (index, building) in export.buildings.iter().enumerate() {
            for (number, entrance) in building.entrances.iter().enumerate() {
                if entrances
                    .insert(entrance.id.clone(), (index, number))
                    .is_some()
                {
                    return Err(invalid(format!("entrance {} is listed twice", entrance.id)));
                }
                if entrance
                    .level_id
                    .as_ref()
                    .is_some_and(|level| !levels.contains_key(level))
                {
                    return Err(invalid(format!("entrance {} has no level", entrance.id)));
                }
            }
        }
        let mut rooms = HashMap::new();
        for (index, room) in export.rooms.iter().enumerate() {
            let Some(building) = buildings.get(&room.building_id) else {
                return Err(invalid(format!("room {} has no building", room.id)));
            };
            if room.level_id.as_ref().is_some_and(|level| {
                !room.unit_ids.is_empty()
                    || levels.get(level).map(|(owner, _)| owner) != Some(building)
            }) {
                return Err(invalid(format!(
                    "room {} has an invalid directory floor",
                    room.id
                )));
            }
            if rooms.insert(room.id.clone(), index).is_some() {
                return Err(invalid(format!("room {} is listed twice", room.id)));
            }
        }
        let mut units = HashMap::new();
        let mut units_by_level: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, unit) in export.units.iter().enumerate() {
            if units.insert(unit.id.clone(), index).is_some() {
                return Err(invalid(format!("unit {} is listed twice", unit.id)));
            }
            if !levels.contains_key(&unit.level_id)
                || unit
                    .room_id
                    .as_ref()
                    .is_some_and(|room| !rooms.contains_key(room))
            {
                return Err(invalid(format!(
                    "unit {} has a dangling reference",
                    unit.id
                )));
            }
            units_by_level
                .entry(unit.level_id.clone())
                .or_default()
                .push(index);
        }
        for room in &export.rooms {
            let building = buildings[&room.building_id];
            for id in &room.unit_ids {
                let Some(&unit) = units.get(id) else {
                    return Err(invalid(format!("room {} names a missing unit", room.id)));
                };
                if levels[&export.units[unit].level_id].0 != building {
                    return Err(invalid(format!(
                        "room {} names a unit outside its building",
                        room.id
                    )));
                }
            }
        }
        let mut amenities_by_level: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, amenity) in export.amenities.iter().enumerate() {
            if !levels.contains_key(&amenity.level_id) {
                return Err(invalid(format!("amenity {} has no level", amenity.id)));
            }
            amenities_by_level
                .entry(amenity.level_id.clone())
                .or_default()
                .push(index);
        }
        let mut linework_by_level: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, lines) in export.linework.iter().enumerate() {
            if !levels.contains_key(&lines.level_id) {
                return Err(invalid(format!(
                    "linework of level {} is invalid",
                    lines.level_id
                )));
            }
            linework_by_level
                .entry(lines.level_id.clone())
                .or_default()
                .push(index);
        }
        for (spelling, targets) in &export.aliases {
            if targets.is_empty() || targets.iter().any(|room| !rooms.contains_key(room)) {
                return Err(invalid(format!("alias {spelling} names a missing room")));
            }
        }
        let areas = export
            .buildings
            .iter()
            .map(|building| geometry::multipolygon_area(&building.footprint))
            .collect();
        let mut search = Index::default();
        for (index, building) in export.buildings.iter().enumerate() {
            for code in &building.codes {
                search.add_code(code, Found::Building(index));
            }
            if let Some(ja) = &building.name.ja {
                search.add_alias(ja, Found::Building(index));
            }
            if let Some(en) = &building.name.en {
                search.add_alias(en, Found::Building(index));
            }
        }
        for (index, room) in export.rooms.iter().enumerate() {
            search.add_code(&room.code, Found::Room(index));
        }
        for (spelling, targets) in &export.aliases {
            for room in targets {
                if let Some(index) = rooms.get(room) {
                    search.add_alias(spelling, Found::Room(*index));
                }
            }
        }
        let patterns = Patterns::new(
            export
                .buildings
                .iter()
                .flat_map(|building| building.codes.iter().map(String::as_str)),
        )
        .map_err(invalid)?;
        let floors = export.buildings.iter().map(Self::floor_catalogue).collect();
        Ok(Self {
            floors,
            hash,
            patterns,
            entrances,
            search,
            export,
            buildings,
            levels,
            units,
            units_by_level,
            amenities_by_level,
            linework_by_level,
            rooms,
            areas,
        })
    }

    /// Units the file publishes: the rows a suspicious shrink counts.
    pub(super) fn unit_count(&self) -> usize {
        self.export.units.len()
    }

    /// A building's complete catalogue, including the gaps between published plans.
    fn floor_catalogue(record: &Building) -> Vec<CampusMapLevel> {
        let Some(street) = record
            .levels
            .iter()
            .find(|l| Some(&l.id) == record.street_level_id.as_ref())
        else {
            return Vec::new();
        };
        let ordinals = record.levels.iter().map(|l| l.ordinal);
        let lowest = ordinals.clone().min().unwrap_or(street.ordinal);
        let highest = ordinals.max().unwrap_or(street.ordinal);
        (lowest..=highest)
            .rev()
            .map(|ordinal| {
                let source = record.levels.iter().find(|level| level.ordinal == ordinal);
                let (id, name) = match source {
                    Some(level) => (level.id.clone(), level.name.clone()),
                    None => (
                        format!("{}#{ordinal}", record.id),
                        if ordinal < 0 {
                            format!("B{}", -ordinal)
                        } else {
                            format!("{}F", ordinal + 1)
                        },
                    ),
                };
                let entered = record
                    .entrances
                    .iter()
                    .any(|entrance| entrance.level_id.as_ref() == Some(&id));
                CampusMapLevel {
                    id,
                    name,
                    ordinal,
                    entered,
                    street: street.ordinal == ordinal,
                    has_plan: source.is_some(),
                    base_m: f64::from(ordinal - street.ordinal) * 8.0,
                    outline: Vec::new(),
                    plan: None,
                }
            })
            .collect()
    }

    pub(super) fn floors(&self, building: usize, overview: bool) -> Vec<CampusMapLevel> {
        let mut floors = self.floors[building].clone();
        if overview {
            let record = &self.export.buildings[building];
            for floor in &mut floors {
                let rings = self
                    .levels
                    .get(&floor.id)
                    .map_or(&record.footprint, |&(_, l)| &record.levels[l].outline);
                floor.outline = rings.iter().map(polygon).collect();
            }
        }
        floors
    }

    /// The floor that feels like the ground floor: the one the main
    /// entrance is on, as the export names it (`streetLevelId`); `None` for
    /// a building with no floors.
    pub(super) fn street_level(&self, building: usize) -> Option<usize> {
        let record = &self.export.buildings[building];
        let street = record.street_level_id.as_ref()?;
        record.levels.iter().position(|level| &level.id == street)
    }

    /// A building's name on the map: in Japanese without the campus name
    /// some names start with (大岡山西9号館 is 西9号館 on the campus map).
    pub(super) fn map_label(&self, building: usize, language: ContentLanguage) -> String {
        let record = &self.export.buildings[building];
        let name = record.name.pick(language).unwrap_or_default();
        self.export.campuses[&record.campus]
            .name
            .ja
            .as_deref()
            .and_then(|prefix| name.strip_prefix(prefix))
            .filter(|rest| !rest.is_empty())
            .unwrap_or(name)
            .to_owned()
    }

    pub(super) fn campus_name(&self, building: usize, language: ContentLanguage) -> String {
        let key = &self.export.buildings[building].campus;
        self.export.campuses[key]
            .name
            .pick(language)
            .unwrap_or_default()
            .to_owned()
    }

    /// Every building has a Japanese name ([`Map::new`] checks it).
    pub(super) fn name(&self, building: usize, language: ContentLanguage) -> String {
        self.export.buildings[building]
            .name
            .pick(language)
            .unwrap_or_default()
            .to_owned()
    }

    /// The smallest unit with a name under `at` on a building's floor: a
    /// room inside a corridor polygon wins over the corridor.
    pub(super) fn unit_at(
        &self,
        building: usize,
        level: usize,
        at: CampusMapPoint,
    ) -> Option<usize> {
        let level_id = &self.export.buildings[building].levels[level].id;
        let at = [at.longitude, at.latitude];
        self.units_by_level
            .get(level_id)?
            .iter()
            .copied()
            .filter(|index| {
                let unit = &self.export.units[*index];
                (unit.label.is_some() || unit.room_id.is_some())
                    && geometry::polygon_contains(&unit.polygon, at)
            })
            .map(|index| {
                (
                    index,
                    geometry::polygon_area(&self.export.units[index].polygon),
                )
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }

    /// The building whose footprint holds `at`, the smallest where several
    /// do (one drawn inside another); no margin.
    pub(super) fn building_containing(&self, at: Position, with_plans: bool) -> Option<usize> {
        self.export
            .buildings
            .iter()
            .enumerate()
            .filter(|(_, building)| !with_plans || !building.levels.is_empty())
            .filter(|(_, building)| geometry::multipolygon_contains(&building.footprint, at))
            .map(|(index, _)| index)
            .min_by(|a, b| self.areas[*a].total_cmp(&self.areas[*b]))
    }

    /// What a tap on the base map picks: the building holding it, else the
    /// one whose edge is nearest within `slop_m`.
    pub(super) fn building_tapped(&self, at: Position, slop_m: f64) -> Option<usize> {
        self.building_containing(at, false).or_else(|| {
            self.export
                .buildings
                .iter()
                .enumerate()
                .map(|(index, building)| {
                    (index, geometry::distance_to_edges(&building.footprint, at))
                })
                .filter(|(_, distance)| *distance <= slop_m)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(index, _)| index)
        })
    }

    pub(super) fn in_view(&self, view: &Viewport, building: usize) -> bool {
        let footprint = &self.export.buildings[building].footprint;
        view.share(footprint) >= FOCUS_EXIT_SHARE && view.meets(footprint)
    }

    /// The focus rule, over what the person can see: a building with floor
    /// plans comes into focus when the viewport's centre is inside its
    /// footprint and it spans [`FOCUS_ENTER_SHARE`] of the viewport; the one
    /// in focus stays while it spans [`FOCUS_EXIT_SHARE`] and is in view.
    /// A newly focused building opens on its street floor. `current` is the building and floor shown
    /// before the move; so is the answer.
    pub(super) fn focus(
        &self,
        view: &Viewport,
        current: Option<(usize, usize)>,
    ) -> Option<(usize, usize)> {
        let current = current
            .filter(|(building, level)| *level < self.export.buildings[*building].levels.len());
        let entering = self.building_containing(view.center, true).filter(|index| {
            view.share(&self.export.buildings[*index].footprint) >= FOCUS_ENTER_SHARE
        });
        let staying = current.filter(|(building, _)| self.in_view(view, *building));
        match (entering, staying) {
            (Some(building), Some(shown)) if building == shown.0 => Some(shown),
            (Some(building), _) => self.street_level(building).map(|level| (building, level)),
            (None, staying) => staying,
        }
    }

    /// The places a search query names, best first.
    pub(super) fn search(&self, query: &str) -> Vec<Found> {
        self.search.search(query)
    }

    /// Directory-only rooms can have a floor without a unit polygon.
    pub(super) fn room_level(&self, room: usize, hint: Option<usize>) -> Option<(usize, usize)> {
        let room = &self.export.rooms[room];
        if let Some(id) = &room.level_id {
            return Some(self.levels[id]);
        }
        room.unit_ids
            .iter()
            .map(|id| self.levels[&self.export.units[self.units[id]].level_id])
            .min_by_key(|&(b, l)| (Some(l) != hint, self.export.buildings[b].levels[l].ordinal))
    }

    /// A room as a target, as if a room string named it alone.
    pub(super) fn room_target(
        &self,
        room: usize,
        level: Option<String>,
        language: ContentLanguage,
    ) -> Target {
        self.target(Place::Room { room, level }, language)
    }

    /// A course can name a room before the directory assigns it a room ID.
    pub(super) fn rebind_room(
        &self,
        previous: &Map,
        target: &Target,
        language: ContentLanguage,
    ) -> Option<Target> {
        let old_building = &previous.export.buildings[target.building];
        let level = target.level.map(|l| old_building.levels[l].name.clone());
        if let CampusMapPlace::Room { id } = &target.place {
            return self
                .rooms
                .get(id)
                .map(|&room| self.room_target(room, level, language));
        }
        let building = *self.buildings.get(&old_building.id)?;
        let room = self
            .alias(&target.label)
            .into_iter()
            .flatten()
            .find(|&room| self.room_building(room) == building);
        let place = match room {
            Some(room) => Place::Room { room, level },
            None => Place::Building {
                building,
                label: target.label.clone(),
                kind: CampusMapCardKind::Room,
                level,
            },
        };
        Some(self.target(place, language))
    }

    /// A building's footprint box, else its centre.
    pub(super) fn building_bounds(&self, building: usize) -> geometry::Rect {
        let record = &self.export.buildings[building];
        geometry::bounds(record.footprint.iter().flatten()).unwrap_or([
            record.center[0],
            record.center[1],
            record.center[0],
            record.center[1],
        ])
    }

    pub(super) fn campus_bounds(&self, campus: &str) -> Option<geometry::Rect> {
        self.export.campuses.get(campus).map(|record| record.bounds)
    }

    /// The rooms an alias spelling names, in the export's order.
    fn alias(&self, spelling: &str) -> Option<Vec<usize>> {
        let rooms: Vec<usize> = self
            .export
            .aliases
            .get(&alias_key(spelling))?
            .iter()
            .filter_map(|id| self.rooms.get(id).copied())
            .collect();
        (!rooms.is_empty()).then_some(rooms)
    }

    pub(super) fn room_building(&self, room: usize) -> usize {
        self.buildings[&self.export.rooms[room].building_id]
    }

    /// One mention: a room by its alias (the parsed code first, then the
    /// mention's words), else its building by code, else by name.
    fn resolve(&self, mention: &Mention, places: &mut Vec<Place>) {
        let rooms = mention
            .room
            .as_deref()
            .and_then(|room| self.alias(room))
            .or_else(|| self.alias(&mention.text));
        if let Some(rooms) = rooms {
            places.extend(rooms.into_iter().map(|room| Place::Room {
                room,
                level: mention.level.clone(),
            }));
            return;
        }
        let label = mention.room.clone().unwrap_or_else(|| mention.text.clone());
        let building = |building: usize| Place::Building {
            building,
            label: label.clone(),
            kind: if mention.room.is_some() {
                CampusMapCardKind::Room
            } else {
                CampusMapCardKind::Building
            },
            level: mention.level.clone(),
        };
        if let Some(code) = &mention.building {
            let coded: Vec<usize> = (0..self.export.buildings.len())
                .filter(|index| self.export.buildings[*index].codes.contains(code))
                .collect();
            if !coded.is_empty() {
                places.extend(coded.into_iter().map(building));
                return;
            }
        }
        let words = alias_key(&mention.text);
        for (index, candidate) in self.export.buildings.iter().enumerate() {
            let named = candidate
                .name
                .ja
                .as_deref()
                .into_iter()
                .chain(candidate.name.en.as_deref())
                .map(alias_key)
                .any(|name| name.chars().count() >= 2 && words.contains(&name));
            if named {
                places.push(building(index));
            }
        }
    }

    /// What a room string points at, in the string's order. A spelling the
    /// alias table knows whole wins; otherwise each mention the parser finds.
    /// A building already shown for a room gets no building-only row.
    fn places(&self, raw: &str) -> Vec<Place> {
        let mut places = Vec::new();
        match self.alias(raw) {
            Some(rooms) => places.extend(
                rooms
                    .into_iter()
                    .map(|room| Place::Room { room, level: None }),
            ),
            None => {
                for mention in self.patterns.mentions(raw) {
                    self.resolve(&mention, &mut places);
                }
            }
        }
        let with_room: HashSet<usize> = places
            .iter()
            .filter_map(|place| match place {
                Place::Room { room, .. } => Some(self.room_building(*room)),
                Place::Building { .. } => None,
            })
            .collect();
        let mut rooms = HashSet::new();
        let mut buildings = HashSet::new();
        places.retain(|place| match place {
            Place::Room { room, level } => rooms.insert((*room, level.clone())),
            Place::Building {
                building, level, ..
            } => !with_room.contains(building) && buildings.insert((*building, level.clone())),
        });
        places
    }

    pub(super) fn has(&self, raw: &str) -> bool {
        !self.places(raw).is_empty()
    }

    pub(super) fn locate(&self, raw: &str, language: ContentLanguage) -> Vec<Target> {
        let mut seen = HashSet::new();
        self.places(raw)
            .into_iter()
            .map(|place| self.target(place, language))
            .filter(|t| seen.insert((t.place.clone(), t.level)))
            .collect()
    }

    /// The level named `name` in `building`, if any.
    fn named_level(&self, building: usize, name: Option<&str>) -> Option<usize> {
        let name = name?;
        self.export.buildings[building]
            .levels
            .iter()
            .position(|level| level.name == name)
    }

    fn target(&self, place: Place, language: ContentLanguage) -> Target {
        let (building, label, room, hint, kind) = match place {
            Place::Room { room, level } => (
                self.room_building(room),
                self.export.rooms[room].code.clone(),
                Some(room),
                level,
                CampusMapCardKind::Room,
            ),
            Place::Building {
                building,
                label,
                kind,
                level,
            } => (building, label, None, level, kind),
        };
        let record = &self.export.buildings[building];
        let hinted = self.named_level(building, hint.as_deref());
        let mapped = room.and_then(|r| self.room_level(r, hinted));
        let level = mapped.map(|(_, l)| l).or(hinted);
        let (place, units) = match room {
            Some(index) => {
                let room = &self.export.rooms[index];
                let floor_id = level.map(|l| &record.levels[l].id);
                let units: Vec<_> = room
                    .unit_ids
                    .iter()
                    .map(|id| self.units[id])
                    .filter(|u| Some(&self.export.units[*u].level_id) == floor_id)
                    .collect();
                (
                    CampusMapPlace::Room {
                        id: room.id.clone(),
                    },
                    units,
                )
            }
            None => (
                CampusMapPlace::Building {
                    id: record.id.clone(),
                },
                Vec::new(),
            ),
        };
        let focus = geometry::bounds(units.iter().flat_map(|u| &self.export.units[*u].polygon))
            .unwrap_or_else(|| self.building_bounds(building));
        Target {
            kind,
            place,
            label,
            building,
            building_name: self.name(building, language),
            level,
            units,
            focus,
        }
    }
}

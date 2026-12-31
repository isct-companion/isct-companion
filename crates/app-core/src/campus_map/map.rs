//! One parsed export with its indexes, and the rules over it: where the room
//! or building a room string names (`app_rules::rooms`) is, which building and floor the camera shows,
//! and what a tap hits. Buildings, levels and units are export indexes here;
//! a level is the index into its building's `levels`.
use super::{
    export::{Building, Export, Position, Rings},
    geometry::{self, Viewport},
    search::{Found, Index},
    CampusMapBounds, CampusMapCardKind, CampusMapLevel, CampusMapPlace, CampusMapPoint,
    CampusMapPolygon,
};
use app_rules::{
    rooms::{key as rooms_key, positions, Meaning, RoomTable},
    text::locale::ContentLanguage,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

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

/// One floor of one building, by export index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Floor {
    pub(super) building: usize,
    pub(super) level: usize,
}

/// Where a room string leads.
pub(super) struct Located {
    pub(super) targets: Vec<Target>,
    /// Only one of the targets is meant, and the person has to say which.
    pub(super) undecided: bool,
}

pub(super) struct Map {
    pub(super) hash: String,
    pub(super) export: Export,
    /// What rooms are called. Its ids are the export's; the map gives them
    /// places.
    pub(super) table: Arc<RoomTable>,
    /// Each room's entry in the table, which a newer map may lack.
    entries: Vec<Option<usize>>,
    pub(super) buildings: HashMap<String, usize>,
    /// By level id.
    pub(super) levels: HashMap<String, Floor>,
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
    /// What the room is called, or the string's own words when only the
    /// building is known.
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
    },
    Building {
        building: usize,
        /// The text of a room only its building is known of.
        room: Option<String>,
    },
}

/// What a room string names, in its order.
#[derive(Default)]
struct Named {
    places: Vec<Place>,
    /// One is meant and the text does not say which: a spelling several places
    /// share, unlike a list, which names all of its rooms.
    undecided: bool,
}

fn by_level<'a>(levels: impl Iterator<Item = &'a String>) -> HashMap<String, Vec<usize>> {
    let mut groups = HashMap::<String, Vec<usize>>::new();
    for (index, level) in levels.enumerate() {
        groups.entry(level.clone()).or_default().push(index);
    }
    groups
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
    /// The map owns geometry. Names and aliases come from the shared room table.
    pub(super) fn new(export: Export, table: Arc<RoomTable>, hash: String) -> Self {
        let buildings = positions(export.buildings.iter().map(|b| &b.id));
        let rooms = positions(export.rooms.iter().map(|r| &r.id));
        let mut levels = HashMap::new();
        let mut entrances = HashMap::new();
        for (building, record) in export.buildings.iter().enumerate() {
            for (level, own) in record.levels.iter().enumerate() {
                levels.insert(own.id.clone(), Floor { building, level });
            }
            for (entrance, own) in record.entrances.iter().enumerate() {
                entrances.insert(own.id.clone(), (building, entrance));
            }
        }

        let mut search = Index::default();
        add_building_names(&mut search, &export);
        add_spellings(&mut search, &table, &buildings, &rooms);
        let mut entries = vec![None; rooms.len()];
        for (entry, room) in table.rooms().iter().enumerate() {
            let Some(index) = rooms.get(&room.id) else {
                continue;
            };
            entries[*index] = Some(entry);
            if let Some(code) = &room.code {
                search.add_code(code, Found::Room(*index));
            }
            for name in room.names() {
                search.add_alias(name, Found::Room(*index));
            }
        }

        let records = export.buildings.iter();
        let areas = records.map(|building| geometry::multipolygon_area(&building.footprint));
        Self {
            areas: areas.collect(),
            floors: export.buildings.iter().map(Self::floor_catalogue).collect(),
            units: positions(export.units.iter().map(|u| &u.id)),
            units_by_level: by_level(export.units.iter().map(|u| &u.level_id)),
            amenities_by_level: by_level(export.amenities.iter().map(|a| &a.level_id)),
            linework_by_level: by_level(export.linework.iter().map(|l| &l.level_id)),
            hash,
            table,
            entries,
            entrances,
            search,
            export,
            buildings,
            levels,
            rooms,
        }
    }

    /// A building's complete catalogue, including the gaps between published plans.
    fn floor_catalogue(record: &Building) -> Vec<CampusMapLevel> {
        let street = record.street_level_id.as_ref();
        let Some(street) = record.levels.iter().find(|l| Some(&l.id) == street) else {
            return Vec::new();
        };
        let ordinals = record.levels.iter().map(|l| l.ordinal);
        let lowest = ordinals.clone().min().unwrap_or(street.ordinal);
        let highest = ordinals.max().unwrap_or(street.ordinal);

        let floor = |ordinal: i32| {
            let source = record.levels.iter().find(|level| level.ordinal == ordinal);
            let (id, name) = match source {
                Some(level) => (level.id.clone(), level.name.clone()),
                None => (format!("{}#{ordinal}", record.id), floor_name(ordinal)),
            };
            let mut entrances = record.entrances.iter();
            CampusMapLevel {
                entered: entrances.any(|entrance| entrance.level_id.as_ref() == Some(&id)),
                id,
                name,
                ordinal,
                street: street.ordinal == ordinal,
                has_plan: source.is_some(),
                base_m: f64::from(ordinal - street.ordinal) * 8.0,
                outline: Vec::new(),
                plan: None,
            }
        };
        (lowest..=highest).rev().map(floor).collect()
    }

    pub(super) fn floors(&self, building: usize, overview: bool) -> Vec<CampusMapLevel> {
        let mut floors = self.floors[building].clone();
        if overview {
            let record = &self.export.buildings[building];
            for floor in &mut floors {
                let rings = self
                    .levels
                    .get(&floor.id)
                    .map_or(&record.footprint, |own| &record.levels[own.level].outline);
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

    pub(super) fn level_id(&self, floor: Floor) -> &str {
        &self.export.buildings[floor.building].levels[floor.level].id
    }

    pub(super) fn level_name(&self, floor: Floor) -> &str {
        &self.export.buildings[floor.building].levels[floor.level].name
    }

    /// The floor a building opens on.
    pub(super) fn street_floor(&self, building: usize) -> Option<Floor> {
        let level = self.street_level(building)?;
        Some(Floor { building, level })
    }

    /// The smallest unit with a name under `at` on a floor: a room inside a
    /// corridor polygon wins over the corridor.
    pub(super) fn unit_at(&self, floor: Floor, at: CampusMapPoint) -> Option<usize> {
        let at = [at.longitude, at.latitude];
        let named_here = |index: &usize| {
            let unit = &self.export.units[*index];
            (unit.label.is_some() || unit.room_id.is_some())
                && geometry::polygon_contains(&unit.polygon, at)
        };
        let area = |index: usize| geometry::polygon_area(&self.export.units[index].polygon);
        let units = self.units_by_level.get(self.level_id(floor))?;
        units
            .iter()
            .copied()
            .filter(named_here)
            .min_by(|a, b| area(*a).total_cmp(&area(*b)))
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
    pub(super) fn focus(&self, view: &Viewport, current: Option<Floor>) -> Option<Floor> {
        let current = current
            .filter(|shown| shown.level < self.export.buildings[shown.building].levels.len());
        let staying = current.filter(|shown| self.in_view(view, shown.building));
        let entering = self.building_containing(view.center, true).filter(|index| {
            view.share(&self.export.buildings[*index].footprint) >= FOCUS_ENTER_SHARE
        });
        match (entering, staying) {
            (Some(building), Some(shown)) if building == shown.building => Some(shown),
            (Some(building), _) => self.street_floor(building),
            (None, staying) => staying,
        }
    }

    /// The places a search query names, best first.
    pub(super) fn search(&self, query: &str) -> Vec<Found> {
        self.search.search(query)
    }

    /// The floor a room is on, `hint` where it is on several. Directory-only
    /// rooms can have a floor without a unit polygon.
    pub(super) fn room_floor(&self, room: usize, hint: Option<usize>) -> Option<Floor> {
        let room = &self.export.rooms[room];
        if let Some(id) = &room.level_id {
            return Some(self.levels[id]);
        }
        let units = room.unit_ids.iter().map(|id| self.units[id]);
        let floors = units.map(|unit| self.levels[&self.export.units[unit].level_id]);
        floors.min_by_key(|floor| {
            let level = &self.export.buildings[floor.building].levels[floor.level];
            (Some(floor.level) != hint, level.ordinal)
        })
    }

    /// A target of `previous` on this map. One only its building was known
    /// of is read again: a newer table may list the room.
    pub(super) fn rebind_room(
        &self,
        previous: &Map,
        target: &Target,
        language: ContentLanguage,
    ) -> Option<Target> {
        let old_building = &previous.export.buildings[target.building];
        if let CampusMapPlace::Room { id } = &target.place {
            let level = target.level.map(|l| old_building.levels[l].name.as_str());
            let room = *self.rooms.get(id)?;
            return Some(self.room_target(room, level, language));
        }
        let building = *self.buildings.get(&old_building.id)?;
        self.locate(&target.label, language)
            .targets
            .into_iter()
            .find(|target| target.building == building)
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

    pub(super) fn room_building(&self, room: usize) -> usize {
        self.buildings[&self.export.rooms[room].building_id]
    }

    /// What the room is called (`app_rules::rooms`), without the building the map
    /// shows beside it; before a table is
    /// stored, as its floor plan prints it.
    pub(super) fn room_label(&self, room: usize, language: ContentLanguage) -> String {
        if let Some(entry) = self.entries[room] {
            return self.table.rooms()[entry].plain_label(language).to_owned();
        }
        self.export.rooms[room]
            .unit_ids
            .iter()
            .find_map(|id| self.export.units[self.units[id]].label.clone())
            .unwrap_or_default()
    }

    /// Where the rooms and buildings a room string names are, in its order:
    /// every room of an ambiguous spelling, and of a string read in part,
    /// the parts that are read. A building already shown for a room gets no
    /// row of its own.
    fn places(&self, raw: &str) -> Named {
        let parts = self.table.read(raw);
        let whole = parts.len() == 1;
        let mut named = Named::default();
        for part in &parts {
            let text = if whole { raw.trim() } else { &part.key };
            let is_list = matches!(part.meaning, Some(Meaning::List(_)));
            let places = self.places_of(part.meaning, &part.key, text);
            named.undecided |= places.len() > 1 && !is_list;
            named.places.extend(places);
        }

        let with_room: HashSet<usize> = named
            .places
            .iter()
            .filter_map(|place| match place {
                Place::Room { room } => Some(self.room_building(*room)),
                Place::Building { .. } => None,
            })
            .collect();
        let mut seen = HashSet::new();
        named.places.retain(|place| match place {
            Place::Room { room } => seen.insert(Found::Room(*room)),
            Place::Building { building, .. } => {
                !with_room.contains(building) && seen.insert(Found::Building(*building))
            }
        });
        named
    }

    /// The places one part of a room string names, `text` as it is shown.
    ///
    /// A part the table cannot read still gives its building by the code it
    /// starts with (`W3`, `S6-305A`). The table lists rooms and buildings,
    /// not how a number that is in neither is built.
    fn places_of(&self, meaning: Option<&Meaning>, key: &str, text: &str) -> Vec<Place> {
        match meaning {
            Some(Meaning::Room(rooms) | Meaning::List(rooms)) => rooms
                .iter()
                .filter_map(|room| self.rooms.get(&self.table.rooms()[*room].id))
                .map(|room| Place::Room { room: *room })
                .collect(),
            Some(Meaning::Building(buildings)) => buildings
                .iter()
                .filter_map(|index| self.buildings.get(&self.table.buildings()[*index].id))
                .map(|building| Place::Building { building: *building, room: None })
                .collect(),
            Some(Meaning::NotRoom) => Vec::new(),
            None => {
                let (code, room) = match key.split_once('-') {
                    Some((code, _)) => (code, Some(text.to_owned())),
                    None => (key, None),
                };
                let has_code =
                    |record: &Building| record.codes.iter().any(|own| rooms_key(own) == code);
                let records = self.export.buildings.iter().enumerate();
                records
                    .filter(|(_, record)| has_code(record))
                    .map(|(building, _)| Place::Building { building, room: room.clone() })
                    .collect()
            }
        }
    }

    pub(super) fn has(&self, raw: &str) -> bool {
        !self.places(raw).places.is_empty()
    }

    pub(super) fn locate(&self, raw: &str, language: ContentLanguage) -> Located {
        let Named { places, undecided } = self.places(raw);
        Located {
            undecided: undecided && places.len() > 1,
            targets: places
                .into_iter()
                .map(|place| match place {
                    Place::Room { room } => self.room_target(room, None, language),
                    Place::Building { building, room } => {
                        self.building_target(building, room, language)
                    }
                })
                .collect(),
        }
    }

    /// The level named `name` in `building`, if any.
    fn named_level(&self, building: usize, name: Option<&str>) -> Option<usize> {
        let name = name?;
        let mut levels = self.export.buildings[building].levels.iter();
        levels.position(|level| level.name == name)
    }

    /// A room as a target, as if a room string named it alone: on the level
    /// named `level` when it is there.
    pub(super) fn room_target(
        &self,
        room: usize,
        level: Option<&str>,
        language: ContentLanguage,
    ) -> Target {
        let building = self.room_building(room);
        let hinted = self.named_level(building, level);
        let level = self
            .room_floor(room, hinted)
            .map(|floor| floor.level)
            .or(hinted);

        let record = &self.export.rooms[room];
        let level_id = level.map(|level| self.level_id(Floor { building, level }));
        let units = record.unit_ids.iter().map(|id| self.units[id]);
        let units: Vec<_> = units
            .filter(|unit| Some(self.export.units[*unit].level_id.as_str()) == level_id)
            .collect();
        let focus = geometry::bounds(units.iter().flat_map(|u| &self.export.units[*u].polygon));
        Target {
            kind: CampusMapCardKind::Room,
            place: CampusMapPlace::Room { id: record.id.clone() },
            label: self.room_label(room, language),
            building,
            building_name: self.name(building, language),
            level,
            units,
            focus: focus.unwrap_or_else(|| self.building_bounds(building)),
        }
    }

    /// A building as a target, for the text of a `room` when only its building
    /// is known.
    fn building_target(
        &self,
        building: usize,
        room: Option<String>,
        language: ContentLanguage,
    ) -> Target {
        let name = self.name(building, language);
        let kind = match room {
            Some(_) => CampusMapCardKind::Room,
            None => CampusMapCardKind::Building,
        };
        Target {
            kind,
            place: CampusMapPlace::Building {
                id: self.export.buildings[building].id.clone(),
            },
            label: room.unwrap_or_else(|| name.clone()),
            building,
            building_name: name,
            level: None,
            units: Vec::new(),
            focus: self.building_bounds(building),
        }
    }
}

/// A floor no plan names: `B1`, `2F`.
fn floor_name(ordinal: i32) -> String {
    if ordinal < 0 {
        format!("B{}", -ordinal)
    } else {
        format!("{}F", ordinal + 1)
    }
}

fn add_building_names(search: &mut Index, export: &Export) {
    for (index, building) in export.buildings.iter().enumerate() {
        for code in &building.codes {
            search.add_code(code, Found::Building(index));
        }
        for name in [&building.name.ja, &building.name.en].into_iter().flatten() {
            search.add_alias(name, Found::Building(index));
        }
    }
}

/// Every spelling of the table whose room or building the map has.
fn add_spellings(
    search: &mut Index,
    table: &RoomTable,
    buildings: &HashMap<String, usize>,
    rooms: &HashMap<String, usize>,
) {
    for (spelling, meaning) in table.spellings() {
        match meaning {
            Meaning::Room(named) | Meaning::List(named) => {
                for index in named
                    .iter()
                    .filter_map(|room| rooms.get(&table.rooms()[*room].id))
                {
                    search.add_alias(spelling, Found::Room(*index));
                }
            }
            Meaning::Building(named) => {
                let named = named
                    .iter()
                    .map(|building| &table.buildings()[*building].id);
                for index in named.filter_map(|id| buildings.get(id)) {
                    search.add_alias(spelling, Found::Building(*index));
                }
            }
            Meaning::NotRoom => {}
        }
    }
}

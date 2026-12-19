//! One open map page: what the person chose and tapped, which building and
//! floor the camera shows, and the scene drawn from them. Shells keep none of
//! it; they forward intents and draw each scene by role.
use super::{
    export::{LineTone, UnitCategory},
    geometry::{self, Viewport},
    map::{maps_url, point, polygon, rect_bounds, Located, Map, MapsApp, Target, TAP_SLOP_POINTS},
    search::Found,
    CampusMapCamera, CampusMapCandidate, CampusMapCard, CampusMapCardKind, CampusMapEntranceRow,
    CampusMapFraming, CampusMapIntent, CampusMapLayer, CampusMapLayerRole, CampusMapMark,
    CampusMapMarkKind, CampusMapPlace, CampusMapPoint, CampusMapPolygon, CampusMapScene,
    CampusMapSearchResult, CampusMapStackHit,
};
use app_rules::text::locale::ContentLanguage;
use std::sync::Arc;

/// However far in, a framed room keeps some of its surroundings in view.
const LEAST_FRAMED_SIDE_M: f64 = 60.0;
/// How far from a footprint the person may stand for "locate" to pick its
/// building: across a plaza, not from the station.
const LOCATE_REACH_M: f64 = 300.0;
/// Around a position no building is near, what "locate" frames.
const LOCATE_VIEW_M: f64 = 200.0;
/// A page opened on no room string starts over this campus.
const HOME_CAMPUS: &str = "ookayama";
mod scene;
pub(super) use scene::search;

/// What a page reads from the settings when it opens.
#[derive(Clone, Copy, Debug)]
pub(super) struct Preferences {
    pub(super) language: ContentLanguage,
    pub(super) maps: MapsApp,
    /// A room picked by name (a course's room, a search result, a card's
    /// link) shows in the building overview rather than the flat map: the
    /// `campusMapRoomView` setting.
    pub(super) rooms_in_overview: bool,
}

/// What the card describes. Each keeps the building (and floor) it was
/// picked on, wherever the camera goes after.
#[derive(Clone, Debug, PartialEq)]
enum Selection {
    None,
    /// A room resolved from any entry point.
    Room(Target),
    /// A building tapped or picked by search.
    Building(usize),
    /// A unit tapped on the floor shown then.
    Unit {
        unit: usize,
        building: usize,
        level: usize,
    },
    /// An entrance tapped on the map.
    Entrance {
        building: usize,
        entrance: usize,
    },
}

/// Everything a scene is drawn from: an unchanged one draws the same scene.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    floor: Option<(usize, usize)>,
    selection: Selection,
    framing: u64,
    stacked: bool,
    has_candidates: bool,
}

pub(super) struct Page {
    map: Arc<Map>,
    preferences: Preferences,
    targets: Vec<Target>,
    /// The building whose floor is shown, and that floor.
    floor: Option<(usize, usize)>,
    selection: Selection,
    /// Retained only while resolving an ambiguous course location.
    course: Option<String>,
    framing: Option<CampusMapFraming>,
    /// In overview the current building stays in focus through camera gestures.
    stacked: bool,
    revision: u64,
    shown: Option<Shown>,
}

impl Page {
    /// A page on a room string, its first target chosen, or all of them in
    /// view where only the person knows which is meant; on none, or one the
    /// map knows nothing of, nothing selected over the main campus.
    pub(super) fn open(map: Arc<Map>, preferences: Preferences, room: Option<&str>) -> Self {
        let Located { targets, undecided } =
            map.locate(room.unwrap_or_default(), preferences.language);
        let mut page = Self {
            map,
            preferences,
            floor: None,
            selection: Selection::None,
            course: (targets.len() > 1).then(|| room.unwrap_or_default().to_owned()),
            targets,
            framing: None,
            stacked: false,
            revision: 0,
            shown: None,
        };
        if page.targets.is_empty() {
            if let Some(campus) = page.map.campus_bounds(HOME_CAMPUS) {
                page.frame(campus, None);
            }
        } else if undecided {
            let corners = page.targets.iter().flat_map(|target| {
                let [west, south, east, north] = target.focus;
                [[west, south], [east, north]]
            });
            if let Some(all) = geometry::bounds([&corners.collect()]) {
                page.frame(all, None);
            }
        } else {
            page.choose(0);
            page.room_view();
        }
        page
    }

    pub(super) fn apply(&mut self, intent: CampusMapIntent) {
        match intent {
            CampusMapIntent::Choose { index } => {
                self.choose(index as usize);
                self.room_view();
            }
            CampusMapIntent::Camera { camera } => self.camera(&camera),
            CampusMapIntent::Level { id } => self.pick_level(&id),
            CampusMapIntent::Tap {
                point,
                level_id,
                metres_per_point,
                mark,
            } => self.tap(point, level_id.as_deref(), metres_per_point, mark),
            CampusMapIntent::StackTap { level_id, hit } => self.stack_tap(&level_id, hit),
            CampusMapIntent::Activate { place, level_id } => {
                self.activate(&place, level_id.as_deref())
            }
            CampusMapIntent::Select { place } => {
                self.select(&place);
                self.room_view();
            }
            CampusMapIntent::Clear => self.clear(),
            CampusMapIntent::Refresh => {}
            CampusMapIntent::Locate { point } => self.locate(&point),
            CampusMapIntent::Stack { on } => self.stack(on),
        }
    }

    fn clear(&mut self) {
        self.selection = Selection::None;
        self.targets.clear();
        self.course = None;
    }

    fn set_floor(&mut self, floor: Option<(usize, usize)>) {
        if self.floor == floor {
            return;
        }
        // A question stays while the person looks around for the answer.
        if self.selection != Selection::None {
            self.clear();
        }
        self.stacked &= floor.is_some();
        self.floor = floor;
    }

    /// The scene, when anything drawn changed since the last one.
    pub(super) fn scene(&mut self, page: u64) -> Option<CampusMapScene> {
        let shown = Shown {
            floor: self.floor,
            selection: self.selection.clone(),
            framing: self.framing.as_ref().map_or(0, |framing| framing.key),
            stacked: self.stacked,
            has_candidates: self.course.is_some(),
        };
        if self.shown.as_ref() == Some(&shown) {
            return None;
        }
        self.shown = Some(shown);
        self.revision += 1;
        Some(self.render(page))
    }

    // MARK: Intents

    /// Asks the shell to bring `rect` into view and shows `floor` at once
    /// (`None` shows none): the shell never reports the move back.
    fn frame(&mut self, rect: geometry::Rect, floor: Option<(usize, usize)>) {
        let key = self.framing.as_ref().map_or(0, |framing| framing.key) + 1;
        self.framing = Some(CampusMapFraming {
            key,
            bounds: rect_bounds(geometry::at_least(rect, LEAST_FRAMED_SIDE_M)),
            reveal: false,
        });
        self.set_floor(floor);
    }

    /// Asks the shell to bring `rect` into view without zooming, panning
    /// only if the card or the controls cover it. The floor stays.
    fn reveal(&mut self, rect: geometry::Rect) {
        if self.stacked {
            return;
        }
        let key = self.framing.as_ref().map_or(0, |framing| framing.key) + 1;
        self.framing = Some(CampusMapFraming {
            key,
            bounds: rect_bounds(rect),
            reveal: true,
        });
    }

    fn select_target(&mut self, target: Target, reveal: bool) {
        let floor = target
            .level
            .or_else(|| self.map.street_level(target.building))
            .map(|level| (target.building, level));
        if target.kind == CampusMapCardKind::Building {
            self.pick_building(target.building, target.level);
            return;
        }
        let rect = target.focus;
        self.set_floor(floor);
        if reveal {
            if matches!(&self.selection, Selection::Room(current) if current == &target) {
                return;
            }
            self.reveal(rect);
        } else if self.stacked {
            self.frame(self.map.building_bounds(target.building), floor);
        } else {
            self.frame(rect, floor);
        }
        self.selection = Selection::Room(target);
    }

    fn choose(&mut self, index: usize) {
        let Some(target) = self.targets.get(index).cloned() else {
            return;
        };
        let course = self.course.take();
        let targets = std::mem::take(&mut self.targets);
        self.select_target(target, false);
        if course.is_some() {
            self.course = course;
            self.targets = targets;
        }
    }

    fn pick_building(&mut self, building: usize, hint: Option<usize>) {
        let level = hint.or_else(|| self.map.street_level(building));
        self.frame(
            self.map.building_bounds(building),
            level.map(|level| (building, level)),
        );
        self.selection = Selection::Building(building);
    }

    /// One way in for every pick: a search result, a mark, a building.
    fn select(&mut self, place: &CampusMapPlace) {
        let map = self.map.clone();
        match place {
            CampusMapPlace::Building { id } => {
                if let Some(building) = map.buildings.get(id).copied() {
                    self.clear();
                    self.pick_building(building, None);
                }
            }
            CampusMapPlace::Room { id } => {
                let Some(target) = map
                    .rooms
                    .get(id)
                    .map(|room| map.room_target(*room, None, self.preferences.language))
                else {
                    return;
                };
                self.clear();
                self.select_target(target, false);
            }
            CampusMapPlace::Unit { id } => {
                // A unit mark is drawn only on the floor shown; one from a
                // floor since left changes nothing.
                let Some(unit) = map.units.get(id).copied() else {
                    return;
                };
                let floor = map.levels.get(&map.export.units[unit].level_id).copied();
                if floor != self.floor {
                    return;
                }
                let Some((building, level)) = floor else {
                    return;
                };
                self.course = None;
                self.targets.clear();
                let record = &map.export.units[unit];
                if let Some(room) = record.room_id.as_ref().and_then(|id| map.rooms.get(id)) {
                    let hint = map.export.buildings[building].levels[level].name.clone();
                    let target = map.room_target(*room, Some(hint), self.preferences.language);
                    self.select_target(target, true);
                    return;
                }
                let picked = Selection::Unit {
                    unit,
                    building,
                    level,
                };
                if self.selection == picked {
                    return;
                }
                self.selection = picked;
                if let Some(rect) = geometry::bounds(&map.export.units[unit].polygon) {
                    self.reveal(rect);
                }
            }
            CampusMapPlace::Entrance { id } => {
                if let Some((building, entrance)) = map.entrances.get(id).copied() {
                    let picked = Selection::Entrance { building, entrance };
                    if self.selection == picked {
                        return;
                    }
                    self.clear();
                    let record = &map.export.buildings[building].entrances[entrance];
                    let floor = record
                        .level_id
                        .as_deref()
                        .and_then(|id| map.levels.get(id).copied())
                        .filter(|(owner, _)| *owner == building);
                    // Picked from the building's card, on another floor: that
                    // floor shows over the whole building. Tapped on the map,
                    // where it is drawn already: only revealed.
                    if floor.is_some() && floor != self.floor {
                        self.frame(map.building_bounds(building), floor);
                    } else {
                        let [lng, lat] = record.point;
                        self.reveal([lng, lat, lng, lat]);
                    }
                    self.selection = picked;
                }
            }
        }
    }

    /// The person's own building, or the nearest one, picked as a tap on
    /// it would; with none near, only the position comes into view.
    fn locate(&mut self, at: &CampusMapPoint) {
        let position = [at.longitude, at.latitude];
        self.clear();
        match self.map.building_tapped(position, LOCATE_REACH_M) {
            Some(building) => self.pick_building(building, None),
            None => {
                let rect = geometry::at_least(
                    [position[0], position[1], position[0], position[1]],
                    LOCATE_VIEW_M,
                );
                self.frame(rect, None);
            }
        }
    }

    /// Only user navigation reaches the focus rule.
    fn camera(&mut self, camera: &CampusMapCamera) {
        if self.stacked {
            return;
        }
        let corner = |at: &CampusMapPoint| [at.longitude, at.latitude];
        let Some(view) = Viewport::new(
            [
                corner(&camera.top_left),
                corner(&camera.top_right),
                corner(&camera.bottom_right),
                corner(&camera.bottom_left),
            ],
            corner(&camera.center),
        ) else {
            return;
        };
        let next = self.map.focus(&view, self.floor);
        if self.floor.is_none() && next.is_none() {
            if let Some(building) = self.selected_building() {
                if !self.map.in_view(&view, building) {
                    self.clear();
                }
            }
        }
        self.set_floor(next);
    }

    /// A floor of the building shown; a stale pick of another building's
    /// floor changes nothing.
    fn pick_level(&mut self, id: &str) {
        let Some((building, level)) = self.map.levels.get(id).copied() else {
            return;
        };
        if self.floor.is_some_and(|(shown, _)| shown == building) {
            self.set_floor(Some((building, level)));
        }
    }

    /// A confirmed single tap in the flat scene. Native symbol hits take priority.
    fn tap(
        &mut self,
        at: CampusMapPoint,
        level_id: Option<&str>,
        metres_per_point: f64,
        mark: Option<CampusMapPlace>,
    ) {
        if self.stacked || level_id != self.level_id() {
            return;
        }
        if let Some(place) = mark {
            self.activate(&place, level_id);
            return;
        }
        if self.pick_unit_at(at) {
            return;
        }
        let slop = TAP_SLOP_POINTS * metres_per_point;
        if let Some(building) = self.map.building_tapped([at.longitude, at.latitude], slop) {
            let id = self.map.export.buildings[building].id.clone();
            self.select(&CampusMapPlace::Building { id });
        } else {
            self.clear();
        }
    }

    fn stack_tap(&mut self, level_id: &str, hit: CampusMapStackHit) {
        if !self.stacked || self.level_id() != Some(level_id) {
            return;
        }
        match hit {
            CampusMapStackHit::Amenity => {}
            CampusMapStackHit::Label { unit_id } => {
                self.select(&CampusMapPlace::Unit { id: unit_id })
            }
            CampusMapStackHit::Floor { point } if self.pick_unit_at(point) => {}
            CampusMapStackHit::Ground { point } => {
                let at = [point.longitude, point.latitude];
                if let Some(building) = self.map.building_containing(at, false) {
                    if self.floor.is_some_and(|(shown, _)| shown != building) {
                        self.pick_building(building, None);
                        return;
                    }
                }
                self.clear();
            }
            _ => self.clear(),
        }
    }

    fn pick_unit_at(&mut self, at: CampusMapPoint) -> bool {
        let Some(unit) = self.floor.and_then(|(b, l)| self.map.unit_at(b, l, at)) else {
            return false;
        };
        let id = self.map.export.units[unit].id.clone();
        self.select(&CampusMapPlace::Unit { id });
        true
    }

    fn activate(&mut self, place: &CampusMapPlace, level_id: Option<&str>) {
        if self.level_id() != level_id
            || self.stacked && !matches!(place, CampusMapPlace::Unit { .. })
        {
            return;
        }
        if let CampusMapPlace::Entrance { id } = place {
            let Some(&(building, entrance)) = self.map.entrances.get(id) else {
                return;
            };
            let record = &self.map.export.buildings[building].entrances[entrance];
            if self.entrance_building() != Some(building)
                || level_id.is_some() && record.level_id.as_deref() != level_id
            {
                return;
            }
        }
        self.select(place);
    }

    /// A room picked by name shows in the view the person chose for rooms;
    /// a tap on the map keeps the view it was made in.
    fn room_view(&mut self) {
        if matches!(self.selection, Selection::Room(_) | Selection::Unit { .. }) {
            self.stack(self.preferences.rooms_in_overview);
        }
    }

    fn stack(&mut self, on: bool) {
        let Some((building, _)) = self.floor else {
            return;
        };
        if on == self.stacked {
            return;
        }
        self.stacked = on;
        // The selection stays across the switch, so the room picked stays
        // highlighted: the overview frames its building, the flat map the room.
        let bounds = match &self.selection {
            _ if on => self.map.building_bounds(building),
            Selection::Room(target) => target.focus,
            Selection::Unit { unit, .. } => geometry::bounds(&self.map.export.units[*unit].polygon)
                .unwrap_or_else(|| self.map.building_bounds(building)),
            _ => self.map.building_bounds(building),
        };
        self.frame(bounds, self.floor);
    }

    /// Whether this page is drawn from `map`, its room names included.
    pub(super) fn draws(&self, map: &Arc<Map>) -> bool {
        Arc::ptr_eq(&self.map, map)
    }

    pub(super) fn data_hash(&self) -> &str {
        &self.map.hash
    }

    pub(super) fn search(&self, page: u64, query: &str) -> super::CampusMapSearch {
        super::CampusMapSearch {
            page,
            data_hash: self.map.hash.clone(),
            query: query.to_owned(),
            results: search(&self.map, self.preferences.language, query),
        }
    }

    fn level_id(&self) -> Option<&str> {
        self.floor
            .map(|(b, l)| self.map.export.buildings[b].levels[l].id.as_str())
    }

    fn selected_place(&self) -> Option<CampusMapPlace> {
        Some(match &self.selection {
            Selection::None => return None,
            Selection::Room(target) => target.place.clone(),
            Selection::Building(b) => CampusMapPlace::Building {
                id: self.map.export.buildings[*b].id.clone(),
            },
            Selection::Unit { unit, .. } => CampusMapPlace::Unit {
                id: self.map.export.units[*unit].id.clone(),
            },
            Selection::Entrance { building, entrance } => CampusMapPlace::Entrance {
                id: self.map.export.buildings[*building].entrances[*entrance]
                    .id
                    .clone(),
            },
        })
    }

    /// Rebind only surviving IDs; export indexes never cross file versions.
    pub(super) fn replace_map(&mut self, map: Arc<Map>) {
        let place = self.selected_place();
        let floor = self.level_id().map(str::to_owned);
        let building = self
            .entrance_building()
            .map(|b| self.map.export.buildings[b].id.clone());
        let room = match &self.selection {
            Selection::Room(target) => {
                map.rebind_room(&self.map, target, self.preferences.language)
            }
            _ => None,
        };
        let course = self.course.take();
        let framing = self.framing.clone();
        self.map = map;
        self.clear();
        self.floor = building.and_then(|id| {
            let b = *self.map.buildings.get(&id)?;
            floor
                .as_ref()
                .and_then(|id| self.map.levels.get(id).copied())
                .filter(|(owner, _)| *owner == b)
                .or_else(|| self.map.street_level(b).map(|l| (b, l)))
        });
        if let Some(target) = room {
            self.select_target(target, false);
        } else if let Some(CampusMapPlace::Building { id }) = &place {
            if let Some(&b) = self.map.buildings.get(id) {
                self.selection = Selection::Building(b);
            }
        } else if let Some(place) = &place {
            self.select(place);
        }
        if let Some(raw) = course {
            let targets = self.map.locate(&raw, self.preferences.language).targets;
            let selected = self.selected_place();
            if targets.len() > 1
                && (selected.is_none()
                    || targets.iter().any(|t| Some(&t.place) == selected.as_ref()))
            {
                self.course = Some(raw);
                self.targets = targets;
            }
        }
        self.stacked &= self.floor.is_some();
        self.framing = framing;
        self.shown = None;
    }

    /// The building the card describes, never the camera's.
    fn selected_building(&self) -> Option<usize> {
        match &self.selection {
            Selection::None => None,
            Selection::Room(target) => Some(target.building),
            Selection::Building(building)
            | Selection::Unit { building, .. }
            | Selection::Entrance { building, .. } => Some(*building),
        }
    }

    /// Units drawn highlighted, on whichever floor they are.
    fn highlighted(&self) -> Vec<usize> {
        match &self.selection {
            Selection::Unit { unit, .. } => vec![*unit],
            Selection::Room(target) => target.units.clone(),
            _ => Vec::new(),
        }
    }

    /// The building whose entrances are drawn: the one in focus, else the
    /// selection's.
    fn entrance_building(&self) -> Option<usize> {
        self.floor
            .map(|(building, _)| building)
            .or_else(|| self.selected_building())
    }
}

#[cfg(all(test, campus_map_export, rooms_export))]
#[path = "../tests/campus_map__page.rs"]
mod tests;

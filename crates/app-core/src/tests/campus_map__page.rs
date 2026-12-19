//! The page's rules over the published export and the room table published with
//! it, by fixed real places, through its contract: intents in, the rendered
//! scene out. The files are not in this repository: `ISCT_CAMPUS_MAP_EXPORT`
//! and `ISCT_ROOMS_EXPORT` name a downloaded `campus-map.json.gz` and
//! `rooms.json`, and these tests compile only when both files exist
//! (`campus_map_export` and `rooms_export` in `build.rs`).
//!
//! `ISCT_CAMPUS_MAP_EXPORT=/path/to/campus-map.json.gz ISCT_ROOMS_EXPORT=/path/to/rooms.json cargo test -p app-core --features campus-map campus_map`
use super::*;
use crate::campus_map::{
    export,
    geometry::Rect,
    map::{FOCUS_ENTER_SHARE, FOCUS_EXIT_SHARE},
};
use app_rules::text::locale::ContentLanguage;

/// 大岡山西9号館.
const W9: &str = "a10026fc-4e59-55a7-9d89-0193f1749620";
/// 本館: the export lists its eight entrances out of order.
const MAIN_BUILDING: &str = "2af6a38b-1caa-5516-a54b-c748494f14a9";
/// 屋内運動場, south-west of W9 and smaller.
const SPORTS_CENTER: &str = "3a605ae0-88df-4574-aadf-56da13339a23";
/// Inside W9's footprint, 6 m from the sports center's.
const BY_THE_SPORTS_CENTER: [f64; 2] = [139.6821654, 35.6057532];
const PREFERENCES: Preferences = Preferences {
    language: ContentLanguage::Ja,
    maps: MapsApp::Apple,
    rooms_in_overview: false,
};

fn map() -> Arc<Map> {
    let path = env!("ISCT_CAMPUS_MAP_EXPORT");
    let gz = std::fs::read(path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    let export = export::read(&gz).expect("format 3");
    let rooms = Arc::new(
        app_rules::rooms::RoomTable::parse(include_str!(env!("ISCT_ROOMS_EXPORT"))).unwrap(),
    );
    Arc::new(Map::new(export, rooms, String::new()))
}

/// A view of `rect`, upright.
fn view(rect: Rect) -> Viewport {
    let [west, south, east, north] = rect;
    Viewport::new(
        [[west, north], [east, north], [east, south], [west, south]],
        [(west + east) / 2.0, (north + south) / 2.0],
    )
    .expect("a view with area")
}

/// A square view centred on `at` in which `building`'s footprint spans `share`.
fn view_at(map: &Map, building: &str, at: [f64; 2], share: f64) -> Viewport {
    let footprint = &map.export.buildings[map.buildings[building]].footprint;
    let probe = view(geometry::at_least([at[0], at[1], at[0], at[1]], 100.0));
    let side = 100.0 * probe.share(footprint) / share;
    view(geometry::at_least([at[0], at[1], at[0], at[1]], side))
}

/// The person moved the camera to `view`; the scene drawn after.
fn look(page: &mut Page, view: &Viewport) -> CampusMapScene {
    let corner = |index: usize| CampusMapPoint {
        latitude: view.ring[index][1],
        longitude: view.ring[index][0],
    };
    page.apply(CampusMapIntent::Camera {
        camera: CampusMapCamera {
            center: point(view.center),
            top_left: corner(0),
            top_right: corner(1),
            bottom_right: corner(2),
            bottom_left: corner(3),
        },
    });
    page.render(1)
}

fn send(page: &mut Page, intent: CampusMapIntent) -> CampusMapScene {
    page.apply(intent);
    page.render(1)
}

fn select(page: &mut Page, place: CampusMapPlace) -> CampusMapScene {
    send(page, CampusMapIntent::Select { place })
}

fn tap(
    page: &mut Page,
    at: [f64; 2],
    level_id: Option<String>,
    metres_per_point: f64,
) -> CampusMapScene {
    let point = CampusMapPoint {
        latitude: at[1],
        longitude: at[0],
    };
    send(
        page,
        CampusMapIntent::Tap {
            point,
            level_id,
            metres_per_point,
            mark: None,
        },
    )
}

fn building(id: &str) -> CampusMapPlace {
    CampusMapPlace::Building { id: id.to_owned() }
}

fn room(map: &Map, code: &str) -> CampusMapPlace {
    map.locate(code, ContentLanguage::Ja)
        .targets
        .remove(0)
        .place
}

fn building_of(map: &Map, level_id: Option<&str>) -> Option<usize> {
    level_id.map(|id| map.levels[id].0)
}

#[test]
fn focus_holds_through_small_zooms_and_enters_on_the_street_floor() {
    let map = map();
    let center = map.export.buildings[map.buildings[W9]].center;
    let mut page = Page::open(map.clone(), PREFERENCES, None);
    let at = |share: f64| view_at(&map, W9, center, share);
    // The whole campus in view, its centre inside W9: no floor.
    let campus = map.campus_bounds("ookayama").expect("ookayama");
    let (half_w, half_h) = ((campus[2] - campus[0]) / 2.0, (campus[3] - campus[1]) / 2.0);
    let whole = view([
        center[0] - half_w,
        center[1] - half_h,
        center[0] + half_w,
        center[1] + half_h,
    ]);
    assert_eq!(look(&mut page, &whole).level_id, None);
    // The shares sit around the thresholds, so retuning them keeps this
    // passing while the gap between entering and leaving stays.
    let between = (FOCUS_ENTER_SHARE + FOCUS_EXIT_SHARE) / 2.0;
    assert_eq!(look(&mut page, &at(between)).level_id, None);
    let entered = look(&mut page, &at(FOCUS_ENTER_SHARE * 1.1));
    // W9 opens on the floor its main entrance is on, which the picker marks.
    let street: Vec<_> = entered.levels.iter().filter(|level| level.street).collect();
    assert_eq!(street.len(), 1);
    assert_eq!(entered.level_id.as_deref(), Some(street[0].id.as_str()));
    assert_eq!(look(&mut page, &at(between)).level_id, entered.level_id);
    assert_eq!(look(&mut page, &at(FOCUS_EXIT_SHARE * 0.9)).level_id, None);
}

#[test]
fn the_building_holding_a_point_wins_over_a_smaller_one_nearby() {
    let map = map();
    let footprint = |id: &str| &map.export.buildings[map.buildings[id]].footprint;
    let point = BY_THE_SPORTS_CENTER;
    assert!(geometry::multipolygon_contains(footprint(W9), point));
    assert!(geometry::distance_to_edges(footprint(SPORTS_CENTER), point) < 10.0);
    assert!(
        geometry::multipolygon_area(footprint(SPORTS_CENTER))
            < geometry::multipolygon_area(footprint(W9))
    );

    let mut page = Page::open(map.clone(), PREFERENCES, None);
    // At a scale whose slop reaches the sports center.
    let tapped = tap(&mut page, point, None, 2.0);
    let w9 = map.buildings[W9];
    assert_eq!(
        tapped.card.map(|card| card.title),
        Some(map.name(w9, ContentLanguage::Ja))
    );
    let focused = look(&mut page, &view_at(&map, W9, point, 0.8));
    assert_eq!(building_of(&map, focused.level_id.as_deref()), Some(w9));
}

#[test]
fn search_and_course_rooms_open_the_places_named_by_the_export() {
    let map = map();
    let preferences = Preferences {
        language: ContentLanguage::En,
        ..PREFERENCES
    };
    let first = |query: &str| {
        search(&map, preferences.language, query)
            .into_iter()
            .next()
            .expect(query)
    };
    let mut page = Page::open(map.clone(), preferences, None);
    for code in ["MI1", "MI3", "W9", "CIC"] {
        let coded = map
            .export
            .buildings
            .iter()
            .find(|record| record.codes.iter().any(|known| known == code))
            .expect(code);
        let found = first(code);
        assert_eq!(found.place, building(&coded.id));
        let searched = select(&mut page, found.place).card.expect(code);
        let course = Page::open(map.clone(), preferences, Some(code)).render(1);
        assert_eq!(course.card, Some(searched));
    }
    assert_eq!(first("w9-202").place, room(&map, "W9-202"));

    // The directory places 310 on 3F and 610 only in the CIC building.
    for (code, floor) in [("CIC-310", Some("3F")), ("CIC-610", None)] {
        let found = first(code);
        assert_eq!(found.campus_name, "Tamachi");
        assert_eq!(found.level_name.as_deref(), floor);
        assert!(found.no_floor_plan);
        let searched = select(&mut page, found.place);
        let course = Page::open(map.clone(), preferences, Some(&code.replace('-', ""))).render(1);
        assert_eq!(searched.card, course.card);
        assert_eq!(searched.level_id, course.level_id);
        let card = searched.card.expect(code);
        assert_eq!(card.title, code);
        assert_eq!(card.level_name.as_deref(), floor);
        assert!(card.room_unplaced);
        let marked = searched
            .levels
            .iter()
            .find(|level| Some(&level.id) == searched.marked_level_id.as_ref());
        assert_eq!(marked.map(|level| level.name.as_str()), floor);
        if floor.is_some() {
            assert_eq!(searched.level_id, searched.marked_level_id);
            assert!(
                searched
                    .layers
                    .iter()
                    .any(|layer| layer.role == CampusMapLayerRole::WallLine
                        && !layer.lines.is_empty())
            );
        }
        assert!(!searched
            .layers
            .iter()
            .any(|layer| layer.role == CampusMapLayerRole::Highlight));
    }
}

#[test]
fn explicit_building_picks_replace_the_room_and_its_label() {
    let map = map();
    let w9 = map.buildings[W9];
    let lit = |scene: &CampusMapScene| {
        scene
            .layers
            .iter()
            .any(|layer| layer.role == CampusMapLayerRole::Highlight && !layer.polygons.is_empty())
    };
    let title = |scene: &CampusMapScene| scene.card.as_ref().map(|card| card.title.clone());
    // The name a building carries on the map, when it carries one.
    let named = |scene: &CampusMapScene, id: &str| {
        scene.marks.iter().find_map(|mark| match &mark.kind {
            CampusMapMarkKind::Building { building_id, label } if building_id == id => {
                Some(label.clone())
            }
            _ => None,
        })
    };
    let mut page = Page::open(map.clone(), PREFERENCES, Some("W9-202"));
    // The room's floor shows at once with the room lit, marked in the picker.
    let opened = page.render(1);
    let room_floor = opened.level_id.clone();
    assert_eq!(building_of(&map, room_floor.as_deref()), Some(w9));
    assert_eq!(opened.marked_level_id, room_floor);
    assert!(lit(&opened) && opened.framing.is_some());
    assert_eq!(title(&opened).as_deref(), Some("W9-202"));

    // A tap on a part of W9's footprint no named unit covers picks W9 and
    // frames it again, though it is in focus; the room highlight goes away.
    let [west, south, east, north] = map.building_bounds(w9);
    let level = map.levels[room_floor.as_deref().expect("a floor")].1;
    let at = (1..100)
        .flat_map(|x| (1..100).map(move |y| (x, y)))
        .map(|(x, y)| {
            let share = |step: i32| f64::from(step) / 100.0;
            [
                west + (east - west) * share(x),
                south + (north - south) * share(y),
            ]
        })
        .find(|at| {
            let point = CampusMapPoint {
                latitude: at[1],
                longitude: at[0],
            };
            map.building_containing(*at, false) == Some(w9)
                && map.unit_at(w9, level, point).is_none()
        })
        .expect("an unnamed part of W9's footprint");
    let tapped = tap(&mut page, at, room_floor.clone(), 0.1);
    assert_eq!(title(&tapped), Some(map.name(w9, ContentLanguage::Ja)));
    assert_eq!(tapped.level_id, room_floor);
    assert!(!lit(&tapped));
    // Search picks the same place the same way, and frames it again though
    // it is in focus.
    let searched = select(&mut page, building(W9));
    let (framed, again) = (
        tapped.framing.expect("a framing"),
        searched.framing.expect("a framing"),
    );
    assert_eq!(framed.bounds, again.bounds);
    assert_ne!(framed, again);

    // Another building shows at once, its own card.
    let sports = select(&mut page, building(SPORTS_CENTER));
    let sports_center = map.buildings[SPORTS_CENTER];
    assert_eq!(
        building_of(&map, sports.level_id.as_deref()),
        Some(sports_center)
    );
    assert_eq!(
        title(&sports),
        Some(map.name(sports_center, ContentLanguage::Ja))
    );
    // The selected building is named by its card, the others on the map,
    // without the campus name the Japanese names start with.
    assert_eq!(named(&sports, SPORTS_CENTER), None);
    assert_eq!(named(&sports, W9).as_deref(), Some("西9号館"));

    // A blank tap dismisses the card without choosing another place.
    let cleared = tap(&mut page, [139.0, 35.0], sports.level_id.clone(), 0.1);
    assert!(cleared.card.is_none());
}

#[test]
fn every_polygon_of_a_room_and_its_accessible_marks_select_the_same_room() {
    let map = map();
    let code = "I3-統合創造工房";
    let mut page = Page::open(map.clone(), PREFERENCES, Some(code));
    let opened = page.render(1);
    let CampusMapPlace::Room { id } = room(&map, code) else {
        panic!("{code} is a room")
    };
    let record = &map.export.rooms[map.rooms[&id]];
    let highlight = |scene: &CampusMapScene| {
        scene
            .layers
            .iter()
            .find(|l| l.role == CampusMapLayerRole::Highlight)
            .unwrap()
            .polygons
            .clone()
    };
    assert_eq!(highlight(&opened).len(), record.unit_ids.len());
    for id in &record.unit_ids {
        send(&mut page, CampusMapIntent::Clear);
        let tapped = tap(
            &mut page,
            map.export.units[map.units[id]].center,
            opened.level_id.clone(),
            0.1,
        );
        assert_eq!(tapped.card, opened.card);
        assert_eq!(highlight(&tapped), highlight(&opened));
        send(&mut page, CampusMapIntent::Clear);
        let mark = send(
            &mut page,
            CampusMapIntent::Activate {
                place: CampusMapPlace::Unit { id: id.clone() },
                level_id: opened.level_id.clone(),
            },
        );
        assert_eq!(mark.card, opened.card);
        assert_eq!(highlight(&mark), highlight(&opened));
    }
    // W2's physics lab spans 2F and 3F. Opened by name it starts below; a hit
    // on the upper floor selects it there.
    let lab = "W2-物理学実験室";
    let mut page = Page::open(map.clone(), PREFERENCES, Some(lab));
    let lower = page.render(1);
    assert_eq!(
        lower.card.as_ref().unwrap().level_name.as_deref(),
        Some("2F")
    );
    let id = lower
        .levels
        .iter()
        .find(|level| level.name == "3F")
        .unwrap()
        .id
        .clone();
    send(&mut page, CampusMapIntent::Level { id: id.clone() });
    let unit = map.units_by_level[&id]
        .iter()
        .map(|&u| &map.export.units[u])
        .find(|u| u.label.as_deref() == Some(lab))
        .unwrap();
    let picked = tap(&mut page, unit.center, Some(id), 0.1);
    let upper = picked.card.unwrap();
    assert_eq!(upper.title, lower.card.unwrap().title);
    assert_eq!(upper.level_name.as_deref(), Some("3F"));
}

#[test]
fn an_entrance_picked_on_the_building_card_shows_its_floor_in_the_map() {
    let map = map();
    let w9 = map.buildings[W9];
    let mut page = Page::open(map.clone(), PREFERENCES, None);
    let card = select(&mut page, building(W9)).card.expect("W9's card");
    assert_eq!(card.kind, CampusMapCardKind::Building);
    assert_eq!(card.building, None);
    // A build that can send photos offers the upload on the building card.
    assert_eq!(
        card.photo_building_id.as_deref(),
        crate::campus_map::photos::available().then_some(W9)
    );
    let record = &map.export.buildings[w9];
    assert_eq!(card.entrances.len(), record.entrances.len());
    // An entrance on a floor other than the one W9 opened on, else any.
    let shown = page.render(1).level_id;
    let entrance = record
        .entrances
        .iter()
        .find(|entrance| entrance.level_id.is_some() && entrance.level_id != shown)
        .or_else(|| record.entrances.first())
        .expect("W9 has entrances");
    let picked = select(
        &mut page,
        CampusMapPlace::Entrance {
            id: entrance.id.clone(),
        },
    );
    if entrance.level_id.is_some() {
        assert_eq!(picked.level_id, entrance.level_id);
    }
    // Still W9's one card, the entrance's row checked.
    let card = picked.card.expect("W9's card");
    assert_eq!(card.kind, CampusMapCardKind::Building);
    assert_eq!(card.building, None);
    let checked: Vec<_> = card.entrances.iter().filter(|row| row.selected).collect();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].entrance_id, entrance.id);
    // Its one way out pins the entrance, not the building.
    let [lng, lat] = entrance.point;
    assert!(
        card.maps_url.contains(&format!("{lat:.7}"))
            && card.maps_url.contains(&format!("{lng:.7}"))
    );
    assert!(picked.marks.iter().any(|mark| matches!(
        &mark.kind,
        CampusMapMarkKind::Entrance { entrance_id, selected: true, .. } if *entrance_id == entrance.id
    )));
    // A card lists the entrances by number, and with none picked its way
    // out pins the first.
    let mut page = Page::open(map.clone(), PREFERENCES, None);
    let card = select(&mut page, building(MAIN_BUILDING))
        .card
        .expect("本館's card");
    let names: Vec<_> = card
        .entrances
        .iter()
        .map(|row| row.name.as_deref().unwrap_or_default())
        .collect();
    assert_eq!(
        names,
        ["玄関1", "玄関2", "玄関3", "玄関4", "玄関5", "玄関6", "玄関7", "玄関8"]
    );
    let first = map.export.buildings[map.buildings[MAIN_BUILDING]]
        .entrances
        .iter()
        .find(|entrance| entrance.id == card.entrances[0].entrance_id)
        .expect("a row is one of its entrances");
    let [lng, lat] = first.point;
    assert!(
        card.maps_url.contains(&format!("{lat:.7}"))
            && card.maps_url.contains(&format!("{lng:.7}"))
    );
}

#[test]
fn locate_picks_the_building_the_person_stands_in_or_near() {
    let map = map();
    let w9 = map.buildings[W9];
    let mut page = Page::open(map.clone(), PREFERENCES, None);
    // Inside W9: W9's card, its floor shown, the camera on it.
    let inside = send(
        &mut page,
        CampusMapIntent::Locate {
            point: point(BY_THE_SPORTS_CENTER),
        },
    );
    assert_eq!(
        inside.card.as_ref().map(|card| card.title.clone()),
        Some(map.name(w9, ContentLanguage::Ja))
    );
    assert_eq!(building_of(&map, inside.level_id.as_deref()), Some(w9));
    let framed = inside.framing.clone().expect("a framing");
    assert!(!framed.reveal);

    // Far from campus: leave the building and frame the position.
    let far = send(
        &mut page,
        CampusMapIntent::Locate {
            point: point([139.0, 35.0]),
        },
    );
    assert!(far.card.is_none() && far.level_id.is_none());
    let around = far.framing.expect("a framing");
    assert_ne!(around.key, framed.key);
    assert!(around.bounds.west < 139.0 && around.bounds.east > 139.0);
}

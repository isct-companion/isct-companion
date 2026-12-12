//! Real export changes through the same store, reserve/open, search and send
//! boundaries used by the mobile shells.
use super::*;
use sha2::{Digest, Sha256};

fn publish(store: &DataStore, gz: Vec<u8>) {
    let hash = data_encoding::HEXLOWER.encode(&Sha256::digest(&gz));
    let file = CampusMapFile::read(gz, hash).unwrap();
    store
        .write(None, |tx| {
            crate::data::put_campus_map(tx, &file.hash, &file.gz, file.units)
        })
        .unwrap();
}

fn with_map(run: impl FnOnce(&CampusMapService)) {
    let path = std::env::temp_dir().join(format!("campus-map-{}", uuid::Uuid::new_v4()));
    let (store, _) = DataStore::initialize_dir(path.clone()).unwrap();
    publish(
        &store,
        std::fs::read(env!("ISCT_CAMPUS_MAP_EXPORT")).unwrap(),
    );
    store
        .write(None, |tx| {
            let rooms = std::fs::read_to_string(env!("ISCT_ROOMS_EXPORT")).unwrap();
            crate::data::put_room_table(tx, &rooms, 0)
        })
        .unwrap();
    run(&CampusMapService::new(store));
    std::fs::remove_dir_all(path).unwrap();
}

fn send(
    service: &CampusMapService,
    scene: &CampusMapScene,
    intent: CampusMapIntent,
) -> CampusMapScene {
    service
        .send(scene.page, &scene.data_hash, intent)
        .unwrap()
        .expect("changed scene")
}

fn find(service: &CampusMapService, page: u64, query: &str) -> CampusMapPlace {
    service
        .search(page, query)
        .unwrap()
        .results
        .into_iter()
        .next()
        .expect(query)
        .place
}

fn camera(bounds: CampusMapBounds) -> CampusMapIntent {
    let at = |longitude, latitude| CampusMapPoint {
        latitude,
        longitude,
    };
    CampusMapIntent::Camera {
        camera: CampusMapCamera {
            center: at(
                (bounds.west + bounds.east) / 2.0,
                (bounds.south + bounds.north) / 2.0,
            ),
            top_left: at(bounds.west, bounds.north),
            top_right: at(bounds.east, bounds.north),
            bottom_right: at(bounds.east, bounds.south),
            bottom_left: at(bounds.west, bounds.south),
        },
    }
}

#[test]
fn course_and_browse_share_places_and_the_overview_keeps_its_floor_and_room() {
    with_map(|service| {
        let course = service.open(service.reserve(), Some("W9-324")).unwrap();
        assert!(!course.stacked);
        assert_eq!(
            course.card.as_ref().unwrap().level_name.as_deref(),
            Some("3F")
        );
        let in_w9 = course.framing.as_ref().unwrap().bounds;
        let browse = service.open(service.reserve(), None).unwrap();
        let room = find(service, browse.page, "W9-324");
        let found = send(
            service,
            &browse,
            CampusMapIntent::Select {
                place: room.clone(),
            },
        );
        assert_eq!(found.card, course.card);
        assert_eq!(found.level_id, course.level_id);
        // The room picked stays across the switch: its card, and its
        // highlight on the floor plan.
        let overview = send(service, &found, CampusMapIntent::Stack { on: true });
        assert!(overview.stacked);
        assert_eq!(overview.card, found.card);
        assert!(
            overview
                .levels
                .iter()
                .filter_map(|level| level.plan.as_ref())
                .flat_map(|plan| &plan.layers)
                .any(|layer| layer.role == CampusMapLayerRole::Highlight
                    && !layer.polygons.is_empty())
        );
        let drawings: Vec<_> = overview
            .levels
            .iter()
            .filter_map(|level| level.plan.as_ref().map(|plan| (&level.id, plan)))
            .collect();
        let [(level, plan)] = drawings.as_slice() else {
            panic!("only the selected floor has a plan")
        };
        assert_eq!(Some(*level), found.level_id.as_ref());
        for role in [CampusMapLayerRole::Classroom, CampusMapLayerRole::WallLine] {
            let flat = found
                .layers
                .iter()
                .find(|layer| layer.role == role)
                .unwrap();
            let raised = plan.layers.iter().find(|layer| layer.role == role).unwrap();
            assert_eq!(raised.polygons, flat.polygons);
            assert_eq!(raised.lines, flat.lines);
        }
        let flat_icons: Vec<_> = found
            .marks
            .iter()
            .filter(|mark| matches!(mark.kind, CampusMapMarkKind::Amenity { .. }))
            .collect();
        assert!(!flat_icons.is_empty(), "W9-324's floor has facilities");
        // The raised floor draws the same icons first, then the room names over them.
        let (icons, names) = plan.labels.split_at(flat_icons.len());
        assert!(flat_icons.into_iter().all(|icon| icons.contains(icon)));
        assert!(names
            .iter()
            .all(|mark| matches!(mark.kind, CampusMapMarkKind::Room { .. })));
        assert!(overview.marks.is_empty());
        assert!(!overview.stack_ground.is_empty());
        assert!(overview
            .layers
            .iter()
            .all(|layer| layer.role != CampusMapLayerRole::FocusedFootprint));
        assert_eq!(
            overview.levels.iter().find(|l| l.street).unwrap().base_m,
            0.0
        );
        assert!(overview
            .levels
            .windows(2)
            .all(|pair| pair[0].base_m > pair[1].base_m));
        assert!(overview.levels.iter().filter(|l| l.entered).count() > 1);
        let level_id = level.to_string();
        let label = plan
            .labels
            .iter()
            .find_map(|mark| match &mark.kind {
                CampusMapMarkKind::Room { unit_id, label, .. } if label == "W9-324" => {
                    Some((unit_id.clone(), mark.point))
                }
                _ => None,
            })
            .unwrap();
        for intent in [
            CampusMapIntent::StackTap {
                level_id: level_id.clone(),
                hit: CampusMapStackHit::Amenity,
            },
            CampusMapIntent::Level {
                id: level_id.clone(),
            },
            camera(browse.framing.as_ref().unwrap().bounds),
        ] {
            assert!(service
                .send(overview.page, &overview.data_hash, intent)
                .unwrap()
                .is_none());
        }
        let tap = |hit| CampusMapIntent::StackTap {
            level_id: level_id.clone(),
            hit,
        };
        let floor = |point| CampusMapStackHit::Floor { point };
        let ground = |latitude, longitude| CampusMapStackHit::Ground {
            point: CampusMapPoint {
                latitude,
                longitude,
            },
        };
        // The room is still picked in the overview, so a tap on it changes
        // nothing.
        assert!(service
            .send(overview.page, &overview.data_hash, tap(floor(label.1)))
            .unwrap()
            .is_none());
        let mut picked = overview;
        // W9-221 is selectable on 2F. The same location on 3F has no room to pick.
        let lower_room = CampusMapPoint {
            latitude: 35.605974,
            longitude: 139.6831135,
        };
        for (blank, pick) in [
            (
                floor(lower_room),
                tap(CampusMapStackHit::Label {
                    unit_id: label.0.clone(),
                }),
            ),
            (
                CampusMapStackHit::Covered,
                CampusMapIntent::Activate {
                    place: CampusMapPlace::Unit { id: label.0 },
                    level_id: Some(level_id.clone()),
                },
            ),
        ] {
            let cleared = send(service, &picked, tap(blank));
            assert!(cleared.stacked && cleared.card.is_none());
            picked = send(service, &cleared, pick);
            assert!(picked.stacked && picked.card == course.card);
        }
        let flat = send(service, &picked, CampusMapIntent::Stack { on: false });
        assert_eq!(flat.card, course.card);
        assert_eq!(flat.level_id, course.level_id);
        assert!(!flat.stacked);
        let overview = send(service, &flat, CampusMapIntent::Stack { on: true });
        // Only exposed ground can switch buildings. W2 is drawn at this published centre.
        let w2 = ground(35.6046243, 139.6825825);
        let another = send(service, &overview, tap(w2.clone()));
        assert!(another.stacked);
        assert_eq!(
            another.card.as_ref().unwrap().kind,
            CampusMapCardKind::Building
        );
        assert_eq!(
            another.level_id.as_ref(),
            another
                .levels
                .iter()
                .find(|level| level.street)
                .map(|level| &level.id)
        );
        assert_eq!(
            service
                .send(another.page, &another.data_hash, tap(w2.clone()))
                .unwrap(),
            None
        );
        let on_w2 = |hit| CampusMapIntent::StackTap {
            level_id: another.level_id.clone().unwrap(),
            hit,
        };
        let same = send(service, &another, on_w2(w2));
        assert!(same.stacked && same.card.is_none() && same.level_id == another.level_id);
        let by_search = send(
            service,
            &same,
            CampusMapIntent::Select {
                place: find(service, same.page, "W2"),
            },
        );
        assert!(by_search.stacked && by_search.card == another.card);
        // A room picked by search shows in the view chosen for rooms, the
        // flat map by default; the overview then keeps it.
        let searched = send(service, &by_search, CampusMapIntent::Select { place: room });
        assert_eq!(searched.card, course.card);
        assert!(!searched.stacked);
        let searched = send(service, &searched, CampusMapIntent::Stack { on: true });
        assert!(searched.stacked && searched.card == course.card);
        let street = searched.levels.iter().find(|l| l.street).unwrap();
        let changed = send(
            service,
            &searched,
            CampusMapIntent::Level {
                id: street.id.clone(),
            },
        );
        assert!(changed.stacked && changed.card.is_none() && changed.marked_level_id.is_none());
        assert!(service
            .send(changed.page, &changed.data_hash, tap(floor(label.1)))
            .unwrap()
            .is_none());

        // One room is meant, and the string does not say which: the person
        // chooses, and may look at the map first. A list means all its rooms.
        let ambiguous = service.open(service.reserve(), Some("M112")).unwrap();
        let chosen = |scene: &CampusMapScene| -> Vec<_> {
            let card = scene.card.as_ref().unwrap();
            card.candidates.iter().map(|row| row.chosen).collect()
        };
        assert_eq!(chosen(&ambiguous), [false, false]);
        assert!(ambiguous.level_id.is_none() && ambiguous.marked_level_id.is_none());
        let looked = send(service, &ambiguous, camera(in_w9));
        assert!(looked.level_id.is_some());
        assert_eq!(looked.card, ambiguous.card);
        let picked = send(service, &looked, CampusMapIntent::Choose { index: 1 });
        assert_eq!(chosen(&picked), [false, true]);
        assert!(picked.level_id.is_some());
        let left = send(
            service,
            &picked,
            CampusMapIntent::Locate {
                point: CampusMapPoint {
                    latitude: 35.0,
                    longitude: 139.0,
                },
            },
        );
        assert!(left.card.is_none() && left.level_id.is_none());
        assert!(service
            .send(
                left.page,
                &left.data_hash,
                CampusMapIntent::Choose { index: 1 }
            )
            .unwrap()
            .is_none());

        let campuses = service.open(service.reserve(), Some("S8-109")).unwrap();
        assert_eq!(chosen(&campuses), [false, false]);
        let list = service.open(service.reserve(), Some("S8-108,109")).unwrap();
        assert_eq!(chosen(&list), [true, false]);

        let course = service.open(service.reserve(), Some("W9-324")).unwrap();
        let left = send(
            service,
            &course,
            camera(browse.framing.as_ref().unwrap().bounds),
        );
        assert!(left.level_id.is_none() && !left.stacked);
        let returned = send(
            service,
            &left,
            camera(course.framing.as_ref().unwrap().bounds),
        );
        assert_eq!(returned.level_id.as_ref(), Some(&street.id));
        assert!(returned.card.is_none());
        let overview = send(service, &returned, CampusMapIntent::Stack { on: true });
        let no_plan = send(
            service,
            &overview,
            CampusMapIntent::StackTap {
                level_id: overview.level_id.clone().unwrap(),
                hit: ground(35.6062837, 139.6834866), // サークル棟2, without floor plans.
            },
        );
        assert!(no_plan.card.unwrap().no_floor_plans);
        assert!(!no_plan.stacked && no_plan.level_id.is_none());
        let again = send(
            service,
            &course,
            CampusMapIntent::Select {
                place: find(service, course.page, "W9"),
            },
        );
        assert_eq!(again.level_id.as_deref(), Some(street.id.as_str()));
        assert_eq!(street.name, "2F");
        assert_eq!(again.card.unwrap().kind, CampusMapCardKind::Building);

        let w3 = service.open(service.reserve(), Some("W3")).unwrap();
        let w3 = send(service, &w3, CampusMapIntent::Stack { on: true });
        let gap = w3.levels.iter().find(|l| !l.has_plan).unwrap();
        assert!(service
            .send(
                w3.page,
                &w3.data_hash,
                CampusMapIntent::Level { id: gap.id.clone() }
            )
            .unwrap()
            .is_none());

        crate::workspace::WorkspaceService::new(service.store.clone())
            .mutate_commit(crate::workspace::WorkspaceIntent::SetPreferences {
                changes: vec![crate::schedule::Preference::CampusMapRoomView {
                    value: "overview".into(),
                }],
            })
            .unwrap();
        let preferred = service.open(service.reserve(), Some("W9-324")).unwrap();
        assert!(preferred.stacked);
        assert_eq!(preferred.card, course.card);
        assert_eq!(preferred.level_id, course.level_id);
        let browse = service.open(service.reserve(), None).unwrap();
        let room = find(service, browse.page, "W9-324");
        let picked = send(service, &browse, CampusMapIntent::Select { place: room });
        assert!(picked.stacked && picked.card == course.card);
    });
}

#[test]
fn a_reloaded_export_keeps_the_room_and_rejects_previous_hit_and_search_results() {
    with_map(|service| {
        let old = service.open(service.reserve(), Some("W9-324")).unwrap();
        // A room the table does not list, typed by the person, still opens
        // its building.
        let unlisted = CampusMapService::new(service.store.clone());
        let before = unlisted.open(unlisted.reserve(), Some("S6-999")).unwrap();
        let card = before.card.as_ref().unwrap();
        assert_eq!(card.title, "S6-999");
        assert!(card.room_unplaced);
        let search = |code| service.search(old.page, code).unwrap();
        let previous = search("W9-720");
        let room = previous
            .results
            .iter()
            .find(|r| r.title == "W9-720")
            .unwrap()
            .place
            .clone();

        // Stable IDs survive a new export even if every array index moves.
        let file = std::fs::File::open(env!("ISCT_CAMPUS_MAP_EXPORT")).unwrap();
        let mut export: serde_json::Value =
            serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
        for field in ["buildings", "rooms", "units"] {
            export[field].as_array_mut().unwrap().reverse();
        }
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        serde_json::to_writer(&mut gz, &export).unwrap();
        publish(&service.store, gz.finish().unwrap());
        let after = send(&unlisted, &before, CampusMapIntent::Refresh);
        assert_eq!(after.card, before.card);
        assert_eq!(after.level_id, before.level_id);
        let updated = search(&previous.query);
        // A delayed blank tap must neither close the selected room nor hit the new geometry.
        let new = send(
            service,
            &old,
            CampusMapIntent::Tap {
                point: CampusMapPoint {
                    latitude: 35.0,
                    longitude: 139.0,
                },
                level_id: old.level_id.clone(),
                metres_per_point: 1.0,
                mark: None,
            },
        );
        assert_ne!(old.data_hash, new.data_hash);
        assert_eq!(old.level_id, new.level_id);
        assert_eq!(old.card, new.card);
        let highlight = |scene: &CampusMapScene| {
            scene
                .layers
                .iter()
                .find(|layer| layer.role == CampusMapLayerRole::Highlight)
                .unwrap()
                .polygons
                .clone()
        };
        assert_eq!(highlight(&old), highlight(&new));
        assert_eq!(updated.data_hash, new.data_hash);
        assert_eq!(updated.results, previous.results);
        assert!(service
            .send(
                old.page,
                &previous.data_hash,
                CampusMapIntent::Select {
                    place: room.clone()
                }
            )
            .unwrap()
            .is_none());
        let picked = send(service, &new, CampusMapIntent::Select { place: room });
        assert_eq!(picked.card.as_ref().unwrap().title, "W9-720");

        // So does a newer room table, which may read a string otherwise.
        let mut rooms: serde_json::Value =
            serde_json::from_str(include_str!(env!("ISCT_ROOMS_EXPORT"))).unwrap();
        rooms["rooms"].as_array_mut().unwrap().reverse();
        service
            .store
            .write(None, |tx| {
                crate::data::put_room_table(tx, &rooms.to_string(), 1)
            })
            .unwrap();
        let late = send(service, &picked, CampusMapIntent::Clear);
        assert_ne!(late.data_hash, picked.data_hash);
        assert_eq!(late.card, picked.card);
    });
}

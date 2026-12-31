//! Draw the floor and the current place from the page selection.
use super::*;
use crate::campus_map::CampusMapAmenityTone;
use app_rules::campus_map::{AmenityCategory, Entrance, Position};

/// The badge colour class (slotledger `approach/campus-map-icons`).
fn amenity_tone(category: AmenityCategory) -> CampusMapAmenityTone {
    use CampusMapAmenityTone as Tone;
    match category {
        AmenityCategory::Aed => Tone::Aed,
        AmenityCategory::Restroom
        | AmenityCategory::RestroomMale
        | AmenityCategory::RestroomFemale
        | AmenityCategory::RestroomWheelchair => Tone::Restroom,
        AmenityCategory::Lounge
        | AmenityCategory::LoungeWomen
        | AmenityCategory::LoungeInternational
        | AmenityCategory::RestRoom
        | AmenityCategory::CalmDown
        | AmenityCategory::StudyRoom => Tone::Stay,
        AmenityCategory::Elevator | AmenityCategory::Stairs => Tone::Passage,
    }
}

/// The key shells name an amenity's icon and text by: the iOS asset
/// `CampusMap/<key>` and the catalog key `campusMap.amenity.<key>`.
fn amenity_key(category: AmenityCategory) -> &'static str {
    match category {
        AmenityCategory::Elevator => "elevator",
        AmenityCategory::Stairs => "stairs",
        AmenityCategory::Restroom => "restroom",
        AmenityCategory::RestroomMale => "restroom-male",
        AmenityCategory::RestroomFemale => "restroom-female",
        AmenityCategory::RestroomWheelchair => "restroom-accessible",
        AmenityCategory::Aed => "aed",
        AmenityCategory::Lounge => "lounge",
        AmenityCategory::LoungeWomen => "lounge-women",
        AmenityCategory::LoungeInternational => "lounge-international",
        AmenityCategory::RestRoom => "rest-room",
        AmenityCategory::CalmDown => "calm-down",
        AmenityCategory::StudyRoom => "study-room",
    }
}

impl Page {
    pub(in crate::campus_map) fn render(&self, page: u64) -> CampusMapScene {
        let map = &self.map;
        let stacked = self.stacked;
        let mut levels = match self.floor {
            Some(floor) => map.floors(floor.building, stacked),
            None => Vec::new(),
        };
        let level_id = self.level_id().map(str::to_owned);
        let marked_level_id = match &self.selection {
            Selection::Room(target) => target.level.map(|level| {
                let building = target.building;
                map.level_id(Floor { building, level }).to_owned()
            }),
            Selection::Unit { .. } => level_id.clone(),
            _ => None,
        };
        let mut layers = self.footprints();
        if let Some(floor) = self.floor {
            let record = &map.export.buildings[floor.building].levels[floor.level];
            let interior = self.interior_layers(&record.id);
            if stacked {
                if let Some(plate) = levels.iter_mut().find(|plate| plate.id == record.id) {
                    // No names or icons on the raised floor: the stack shows
                    // where the room is at a glance, and the card names it.
                    plate.plan = Some(crate::campus_map::CampusMapFloorPlan {
                        bounds: rect_bounds(map.building_bounds(floor.building)),
                        layers: interior,
                    });
                }
            } else {
                let mut outline =
                    Self::layer(format!("outline/{}", record.id), CampusMapLayerRole::LevelOutline);
                outline.polygons = record.outline.iter().map(polygon).collect();
                layers.push(outline);
                layers.extend(interior);
            }
        }
        for layer in &mut layers {
            layer.id = format!("{}/{}", map.hash, layer.id);
        }
        CampusMapScene {
            page,
            data_hash: map.hash.clone(),
            revision: self.revision,
            layers,
            marks: if stacked { Vec::new() } else { self.marks() },
            levels,
            level_id,
            marked_level_id,
            card: self.card(),
            framing: self.framing.clone(),
            attribution: map.export.attribution.clone(),
            stacked,
            stack_ground: self.stack_ground(),
        }
    }

    /// The ground the stacked building stands in: its footprint, at the
    /// street floor.
    fn stack_ground(&self) -> Vec<CampusMapPolygon> {
        let Some(floor) = self.floor.filter(|_| self.stacked) else {
            return Vec::new();
        };
        let building = &self.map.export.buildings[floor.building];
        building.footprint.iter().map(polygon).collect()
    }

    fn layer(id: impl Into<String>, role: CampusMapLayerRole) -> CampusMapLayer {
        CampusMapLayer {
            id: id.into(),
            role,
            polygons: Vec::new(),
            lines: Vec::new(),
            width_m: 0.0,
        }
    }

    /// Every footprint; the building in focus, else the selection's,
    /// stands out.
    fn footprints(&self) -> Vec<CampusMapLayer> {
        let emphasized = self.entrance_building();
        let focus_id =
            emphasized.map_or("none", |index| self.map.export.buildings[index].id.as_str());
        let mut plain =
            Self::layer(format!("footprints/{focus_id}"), CampusMapLayerRole::Footprint);
        let mut focused = Self::layer(
            format!("focused-footprint/{focus_id}"),
            CampusMapLayerRole::FocusedFootprint,
        );
        for (index, building) in self.map.export.buildings.iter().enumerate() {
            let layer = if Some(index) == emphasized {
                // The overview paints this footprint at street height itself.
                if self.stacked {
                    continue;
                }
                &mut focused
            } else {
                &mut plain
            };
            layer
                .polygons
                .extend(building.footprint.iter().map(polygon));
        }
        [plain, focused]
            .into_iter()
            .filter(|layer| !layer.polygons.is_empty())
            .collect()
    }

    /// The indoor drawing shared by the flat view and the selected overview plate.
    fn interior_layers(&self, level_id: &str) -> Vec<CampusMapLayer> {
        let map = &self.map;
        let lit = self.highlighted();
        let units: &[usize] = map.units_by_level.get(level_id).map_or(&[], Vec::as_slice);
        let shape = |unit: &usize| polygon(&map.export.units[*unit].polygon);

        // Every classroom, lit or not: the highlight is drawn over it, so a
        // new selection replaces the highlight alone and the floor's
        // classrooms stay drawn.
        let mut classrooms =
            Self::layer(format!("classrooms/{level_id}"), CampusMapLayerRole::Classroom);
        let rooms = units.iter();
        classrooms.polygons = rooms
            .filter(|unit| map.export.units[**unit].category == UnitCategory::Classroom)
            .map(shape)
            .collect();

        let highlighted: Vec<_> = units.iter().filter(|unit| lit.contains(unit)).collect();
        let ids: Vec<_> = highlighted.iter().map(|unit| unit.to_string()).collect();
        let mut highlight = Self::layer(
            format!("highlight/{level_id}/{}", ids.join(",")),
            CampusMapLayerRole::Highlight,
        );
        highlight.polygons = highlighted.into_iter().map(shape).collect();

        [classrooms]
            .into_iter()
            .chain(self.line_layers(level_id, units))
            .chain([highlight])
            .filter(|layer| !layer.polygons.is_empty() || !layer.lines.is_empty())
            .collect()
    }

    /// The plan's strokes, fittings under walls: a layer for each width.
    fn line_layers(&self, level_id: &str, units: &[usize]) -> Vec<CampusMapLayer> {
        let map = &self.map;
        let linework = map.linework_by_level.get(level_id).into_iter().flatten();
        let mut layers: Vec<CampusMapLayer> = Vec::new();
        for (tone, role, name) in [
            (LineTone::Detail, CampusMapLayerRole::DetailLine, "detail-lines"),
            (LineTone::Wall, CampusMapLayerRole::WallLine, "wall-lines"),
        ] {
            let sources = linework.clone().map(|index| &map.export.linework[*index]);
            for source in sources.filter(|source| source.tone == tone) {
                let width = source.width_m.to_bits();
                let same =
                    |layer: &CampusMapLayer| layer.role == role && layer.width_m.to_bits() == width;
                let index = layers.iter().position(same).unwrap_or_else(|| {
                    let mut layer = Self::layer(format!("{name}/{level_id}/{width:016x}"), role);
                    layer.width_m = source.width_m;
                    layers.push(layer);
                    layers.len() - 1
                });
                layers[index]
                    .lines
                    .extend(source.lines.iter().map(|line| points(line)));
            }
        }
        // Some plans publish unit polygons without separate wall strokes.
        let has_walls = layers
            .iter()
            .any(|layer| layer.role == CampusMapLayerRole::WallLine);
        if !units.is_empty() && !has_walls {
            let mut boundaries =
                Self::layer(format!("unit-boundaries/{level_id}"), CampusMapLayerRole::WallLine);
            let rings = units
                .iter()
                .flat_map(|unit| &map.export.units[*unit].polygon);
            boundaries.lines = rings.map(|ring| points(ring)).collect();
            layers.push(boundaries);
        }
        layers
    }

    fn room_marks<'a>(&'a self, level_id: &str) -> impl Iterator<Item = CampusMapMark> + 'a {
        let lit = self.highlighted();
        self.map
            .units_by_level
            .get(level_id)
            .into_iter()
            .flatten()
            .filter_map(move |index| {
                let unit = &self.map.export.units[*index];
                Some(CampusMapMark {
                    id: format!("unit/{}", unit.id),
                    point: point(unit.center),
                    kind: CampusMapMarkKind::Room {
                        unit_id: unit.id.clone(),
                        label: unit.label.clone()?,
                        highlighted: lit.contains(index),
                    },
                })
            })
    }

    fn amenity_marks<'a>(&'a self, level_id: &str) -> impl Iterator<Item = CampusMapMark> + 'a {
        self.map
            .amenities_by_level
            .get(level_id)
            .into_iter()
            .flatten()
            .map(|index| {
                let amenity = &self.map.export.amenities[*index];
                CampusMapMark {
                    id: format!("amenity/{}", amenity.id),
                    point: point(amenity.point),
                    kind: CampusMapMarkKind::Amenity {
                        key: amenity_key(amenity.category).to_owned(),
                        tone: amenity_tone(amenity.category),
                    },
                }
            })
    }

    /// Icons below names. Entrances belong to the shown floor, or to the
    /// selected building as a whole when it has no floor plan.
    fn marks(&self) -> Vec<CampusMapMark> {
        let map = &self.map;
        let named_elsewhere = [
            self.selected_building(),
            self.floor.map(|floor| floor.building),
        ];
        let buildings = (0..map.export.buildings.len())
            .filter(|building| !named_elsewhere.contains(&Some(*building)))
            .map(|building| {
                let record = &map.export.buildings[building];
                CampusMapMark {
                    id: format!("building/{}", record.id),
                    point: point(record.center),
                    kind: CampusMapMarkKind::Building {
                        building_id: record.id.clone(),
                        label: map.map_label(building, self.preferences.language),
                    },
                }
            });
        let level_id = self.level_id();
        level_id
            .into_iter()
            .flat_map(|id| self.amenity_marks(id))
            .chain(self.entrance_marks())
            .chain(buildings)
            .chain(level_id.into_iter().flat_map(|id| self.room_marks(id)))
            .collect()
    }

    fn entrance_marks(&self) -> Vec<CampusMapMark> {
        let Some(building) = self.entrance_building() else {
            return Vec::new();
        };
        let level_id = self.level_id();
        let entrances = &self.map.export.buildings[building].entrances;
        entrances
            .iter()
            .enumerate()
            .filter(|(_, entrance)| level_id.is_none() || entrance.level_id.as_deref() == level_id)
            .map(|(index, entrance)| CampusMapMark {
                id: format!("entrance/{}", entrance.id),
                point: point(entrance.point),
                kind: CampusMapMarkKind::Entrance {
                    entrance_id: entrance.id.clone(),
                    name: self.entrance_name(entrance),
                    selected: self.selection == Selection::Entrance { building, entrance: index },
                },
            })
            .collect()
    }

    fn entrance_name(&self, entrance: &Entrance) -> Option<String> {
        let name = entrance.name.as_ref()?;
        name.pick(self.preferences.language).map(str::to_owned)
    }

    /// Where only the person knows which place is meant, the card asks.
    fn question(&self) -> Option<CampusMapCard> {
        Some(CampusMapCard {
            title: self.course.clone()?,
            kind: CampusMapCardKind::Question,
            building_name: String::new(),
            campus_name: String::new(),
            level_name: None,
            room_unplaced: false,
            no_floor_plans: false,
            maps_url: String::new(),
            building: None,
            entrances: Vec::new(),
            photo_building_id: None,
            candidates: self.candidates(),
        })
    }

    /// Every place the string the page opened on names, when several.
    fn candidates(&self) -> Vec<CampusMapCandidate> {
        if self.targets.len() < 2 {
            return Vec::new();
        }
        self.targets
            .iter()
            .map(|candidate| CampusMapCandidate {
                label: candidate.label.clone(),
                building_name: candidate.building_name.clone(),
                chosen: self.selected_place().as_ref() == Some(&candidate.place),
            })
            .collect()
    }

    fn card(&self) -> Option<CampusMapCard> {
        let Some(building) = self.selected_building() else {
            return self.question();
        };
        let map = &self.map;
        let record = &map.export.buildings[building];
        let building_name = map.name(building, self.preferences.language);
        // An entrance is picked within its building's card.
        let kind = match self.selection {
            Selection::Building(_) | Selection::Entrance { .. } => CampusMapCardKind::Building,
            _ => CampusMapCardKind::Room,
        };
        let is_building = kind == CampusMapCardKind::Building;
        let (title, level) = match &self.selection {
            Selection::Room(target) => (target.label.clone(), target.level),
            Selection::Unit { unit, floor } => {
                let label = map.export.units[*unit].label.clone();
                (label.unwrap_or_else(|| building_name.clone()), Some(floor.level))
            }
            _ => (building_name.clone(), None),
        };

        let entrances = self.sorted_entrances(building);
        let photos = is_building && crate::campus_map::photos::available();
        Some(CampusMapCard {
            title,
            kind,
            campus_name: map.campus_name(building, self.preferences.language),
            level_name: level.map(|level| record.levels[level].name.clone()),
            room_unplaced: matches!(&self.selection, Selection::Room(target) if target.units.is_empty()),
            no_floor_plans: record.levels.is_empty(),
            maps_url: self.maps_link(building, &building_name, &entrances),
            building_name,
            building: (!is_building).then(|| CampusMapPlace::Building { id: record.id.clone() }),
            entrances: if is_building {
                self.entrance_rows(building, &entrances)
            } else {
                Vec::new()
            },
            photo_building_id: photos.then(|| record.id.clone()),
            candidates: self.candidates(),
        })
    }

    /// The export lists a building's entrances in no particular order: the
    /// card lists them by name, 玄関2 before 玄関10, unnamed last.
    fn sorted_entrances(&self, building: usize) -> Vec<usize> {
        let entrances = &self.map.export.buildings[building].entrances;
        let mut order: Vec<usize> = (0..entrances.len()).collect();
        order.sort_by_cached_key(|index| match self.entrance_name(&entrances[*index]) {
            Some(name) => (false, name_order(&name)),
            None => (true, Vec::new()),
        });
        order
    }

    fn chosen_entrance(&self) -> Option<usize> {
        match self.selection {
            Selection::Entrance { entrance, .. } => Some(entrance),
            _ => None,
        }
    }

    /// The pin the card opens in the maps app: the entrance chosen, else the
    /// first on the card, else the building's centre.
    fn maps_link(&self, building: usize, building_name: &str, entrances: &[usize]) -> String {
        let record = &self.map.export.buildings[building];
        let maps = self.preferences.maps;
        let Some(entrance) = self.chosen_entrance().or(entrances.first().copied()) else {
            return maps_url(maps, record.center, building_name);
        };
        let entrance = &record.entrances[entrance];
        let label = match self.entrance_name(entrance) {
            Some(name) => format!("{building_name} {name}"),
            None => building_name.to_owned(),
        };
        maps_url(maps, entrance.point, &label)
    }

    fn entrance_rows(&self, building: usize, entrances: &[usize]) -> Vec<CampusMapEntranceRow> {
        let map = &self.map;
        let chosen = self.chosen_entrance();
        let row = |&index: &usize| {
            let entrance = &map.export.buildings[building].entrances[index];
            let floor = entrance.level_id.as_ref();
            let floor = floor.and_then(|id| map.levels.get(id).copied());
            let floor = floor.filter(|floor| floor.building == building);
            CampusMapEntranceRow {
                entrance_id: entrance.id.clone(),
                name: self.entrance_name(entrance),
                level_name: floor.map(|floor| map.level_name(floor).to_owned()),
                selected: chosen == Some(index),
            }
        };
        entrances.iter().map(row).collect()
    }
}

fn points(line: &[Position]) -> Vec<CampusMapPoint> {
    line.iter().copied().map(point).collect()
}

/// A search box's answers: each place's title, building, campus and floor,
/// and whether the plans show it.
pub(in crate::campus_map) fn search(
    map: &Map,
    language: ContentLanguage,
    query: &str,
) -> Vec<CampusMapSearchResult> {
    map.search(query)
        .into_iter()
        .map(|found| match found {
            Found::Building(building) => {
                let record = &map.export.buildings[building];
                let name = map.name(building, language);
                CampusMapSearchResult {
                    place: CampusMapPlace::Building { id: record.id.clone() },
                    title: name.clone(),
                    building_name: name,
                    campus_name: map.campus_name(building, language),
                    level_name: None,
                    no_floor_plan: record.levels.is_empty(),
                }
            }
            Found::Room(room) => {
                let record = &map.export.rooms[room];
                let building = map.room_building(room);
                let floor = map.room_floor(room, None);
                CampusMapSearchResult {
                    place: CampusMapPlace::Room { id: record.id.clone() },
                    title: map.room_label(room, language),
                    building_name: map.name(building, language),
                    campus_name: map.campus_name(building, language),
                    level_name: floor.map(|floor| map.level_name(floor).to_owned()),
                    no_floor_plan: record.unit_ids.is_empty(),
                }
            }
        })
        .collect()
}

/// One run of a name: text, or a number compared by its value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum NamePart {
    Number(u64),
    Text(String),
}

/// A name's order key: runs of digits compare as numbers, so 玄関2 comes
/// before 玄関10 and 玄関1-2 between 玄関1 and 玄関2.
fn name_order(name: &str) -> Vec<NamePart> {
    let mut parts = Vec::new();
    let mut run = String::new();
    let mut digits = false;
    let flush = |run: &mut String, digits: bool, parts: &mut Vec<NamePart>| {
        if run.is_empty() {
            return;
        }
        let taken = std::mem::take(run);
        parts.push(match taken.parse() {
            Ok(number) if digits => NamePart::Number(number),
            _ => NamePart::Text(taken),
        });
    };
    for character in name.chars() {
        let digit = character.is_ascii_digit();
        if digit != digits {
            flush(&mut run, digits, &mut parts);
            digits = digit;
        }
        run.push(character);
    }
    flush(&mut run, digits, &mut parts);
    parts
}

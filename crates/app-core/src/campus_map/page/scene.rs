//! Draw the floor and the current place from the page selection.
use super::*;
use crate::campus_map::CampusMapAmenityTone;
use app_rules::campus_map::AmenityCategory;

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
        let floor = self.floor;
        let stacked = self.stacked;
        let mut levels = floor.map_or_else(Vec::new, |(building, _)| map.floors(building, stacked));
        let level_id = self.level_id().map(str::to_owned);
        let marked_level_id = match self.selection {
            Selection::Room(ref target) => target.level.map(|level| {
                map.export.buildings[target.building].levels[level]
                    .id
                    .clone()
            }),
            Selection::Unit { .. } => level_id.clone(),
            _ => None,
        };
        let mut layers = self.footprints();
        if let Some((building, level)) = floor {
            let record = &map.export.buildings[building].levels[level];
            let interior = self.interior_layers(&record.id);
            if stacked {
                if let Some(plate) = levels.iter_mut().find(|plate| plate.id == record.id) {
                    // The stack shows where the room is at a glance, so the
                    // raised floor carries no names or icons: only the floor
                    // and the picked room's highlight. The card names it.
                    plate.plan = Some(crate::campus_map::CampusMapFloorPlan {
                        bounds: rect_bounds(map.building_bounds(building)),
                        layers: interior,
                    });
                }
            } else {
                let mut outline = Self::layer(
                    format!("outline/{}", record.id),
                    CampusMapLayerRole::LevelOutline,
                );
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
        self.floor
            .filter(|_| self.stacked)
            .map(|(building, _)| {
                self.map.export.buildings[building]
                    .footprint
                    .iter()
                    .map(polygon)
                    .collect()
            })
            .unwrap_or_default()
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
        let mut plain = Self::layer(
            format!("footprints/{focus_id}"),
            CampusMapLayerRole::Footprint,
        );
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
        let on_level = |index: &std::collections::HashMap<String, Vec<usize>>| {
            index.get(level_id).cloned().unwrap_or_default()
        };
        let units = on_level(&map.units_by_level);
        let highlighted_id = units
            .iter()
            .filter(|unit| lit.contains(unit))
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",");
        // Every classroom, lit or not: the highlight is drawn over it, so a
        // new selection replaces the highlight alone and the floor's
        // classrooms stay drawn.
        let mut classrooms = Self::layer(
            format!("classrooms/{}", level_id),
            CampusMapLayerRole::Classroom,
        );
        let mut highlight = Self::layer(
            format!("highlight/{}/{}", level_id, highlighted_id),
            CampusMapLayerRole::Highlight,
        );
        for unit in &units {
            let shape = polygon(&map.export.units[*unit].polygon);
            if map.export.units[*unit].category == UnitCategory::Classroom {
                classrooms.polygons.push(shape.clone());
            }
            if lit.contains(unit) {
                highlight.polygons.push(shape);
            }
        }
        let linework = on_level(&map.linework_by_level);
        let mut line_layers: Vec<CampusMapLayer> = Vec::new();
        for tone in [LineTone::Detail, LineTone::Wall] {
            let role = match tone {
                LineTone::Detail => CampusMapLayerRole::DetailLine,
                LineTone::Wall => CampusMapLayerRole::WallLine,
            };
            for index in linework.iter().copied() {
                let source = &map.export.linework[index];
                if source.tone != tone {
                    continue;
                }
                let width = source.width_m;
                let existing = line_layers.iter().position(|layer| {
                    layer.role == role && layer.width_m.to_bits() == width.to_bits()
                });
                let layer = match existing {
                    Some(index) => &mut line_layers[index],
                    None => {
                        let name = match tone {
                            LineTone::Detail => "detail-lines",
                            LineTone::Wall => "wall-lines",
                        };
                        let mut layer = Self::layer(
                            format!("{name}/{}/{:016x}", level_id, width.to_bits()),
                            role,
                        );
                        layer.width_m = width;
                        let index = line_layers.len();
                        line_layers.push(layer);
                        &mut line_layers[index]
                    }
                };
                layer.lines.extend(
                    source
                        .lines
                        .iter()
                        .map(|line| line.iter().copied().map(point).collect::<Vec<_>>()),
                );
            }
        }
        // Some plans publish unit polygons without separate wall strokes.
        if !units.is_empty()
            && !line_layers
                .iter()
                .any(|layer| layer.role == CampusMapLayerRole::WallLine)
        {
            let mut boundaries = Self::layer(
                format!("unit-boundaries/{level_id}"),
                CampusMapLayerRole::WallLine,
            );
            boundaries.lines = units
                .iter()
                .flat_map(|&unit| &map.export.units[unit].polygon)
                .map(|ring| ring.iter().copied().map(point).collect())
                .collect();
            line_layers.push(boundaries);
        }
        [classrooms]
            .into_iter()
            .chain(line_layers)
            .chain([highlight])
            .filter(|layer| !layer.polygons.is_empty() || !layer.lines.is_empty())
            .collect()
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
            self.floor.map(|(building, _)| building),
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
        let mut entrances = Vec::new();
        if let Some(building) = self.entrance_building() {
            for (index, entrance) in map.export.buildings[building].entrances.iter().enumerate() {
                if level_id.is_some() && entrance.level_id.as_deref() != level_id {
                    continue;
                }
                entrances.push(CampusMapMark {
                    id: format!("entrance/{}", entrance.id),
                    point: point(entrance.point),
                    kind: CampusMapMarkKind::Entrance {
                        entrance_id: entrance.id.clone(),
                        name: entrance
                            .name
                            .as_ref()
                            .and_then(|name| name.pick(self.preferences.language))
                            .map(str::to_owned),
                        selected: self.selection
                            == Selection::Entrance {
                                building,
                                entrance: index,
                            },
                    },
                });
            }
        }
        level_id
            .into_iter()
            .flat_map(|id| self.amenity_marks(id))
            .chain(entrances)
            .chain(buildings)
            .chain(level_id.into_iter().flat_map(|id| self.room_marks(id)))
            .collect()
    }

    fn level_name(&self, building: usize, id: Option<&str>) -> Option<String> {
        let (owner, level) = *self.map.levels.get(id?)?;
        (owner == building).then(|| {
            self.map.export.buildings[building].levels[level]
                .name
                .clone()
        })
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
        let language = self.preferences.language;
        let record = &map.export.buildings[building];
        let place = map.name(building, language);
        let entrance_name = |index: usize| {
            record.entrances[index]
                .name
                .as_ref()
                .and_then(|name| name.pick(language))
                .map(str::to_owned)
        };
        let (title, level_name) = match &self.selection {
            Selection::None => return None,
            Selection::Room(target) => (
                target.label.clone(),
                target.level.map(|level| record.levels[level].name.clone()),
            ),
            Selection::Unit { unit, level, .. } => (
                map.export.units[*unit]
                    .label
                    .clone()
                    .unwrap_or_else(|| place.clone()),
                Some(record.levels[*level].name.clone()),
            ),
            // An entrance is picked within its building's card.
            Selection::Building(_) | Selection::Entrance { .. } => (place.clone(), None),
        };
        let chosen = match self.selection {
            Selection::Entrance { entrance, .. } => Some(entrance),
            _ => None,
        };
        // The export lists a building's entrances in no particular order:
        // the card lists them by name, 玄関2 before 玄関10, unnamed last.
        let mut order: Vec<usize> = (0..record.entrances.len()).collect();
        order.sort_by_cached_key(|index| match entrance_name(*index) {
            Some(name) => (false, name_order(&name)),
            None => (true, Vec::new()),
        });
        let maps = self.preferences.maps;
        let pin = |index: usize| {
            let label = match entrance_name(index) {
                Some(name) => format!("{place} {name}"),
                None => place.clone(),
            };
            maps_url(maps, record.entrances[index].point, &label)
        };
        let kind = match self.selection {
            Selection::Building(_) | Selection::Entrance { .. } => CampusMapCardKind::Building,
            _ => CampusMapCardKind::Room,
        };
        let maps_url = match chosen {
            Some(entrance) => pin(entrance),
            None if record.entrances.is_empty() => maps_url(maps, record.center, &place),
            None => pin(order[0]),
        };
        let parent = (kind != CampusMapCardKind::Building).then(|| CampusMapPlace::Building {
            id: record.id.clone(),
        });
        let entrances = if kind == CampusMapCardKind::Building {
            order
                .iter()
                .map(|&index| (index, &record.entrances[index]))
                .map(|(index, entrance)| CampusMapEntranceRow {
                    entrance_id: entrance.id.clone(),
                    name: entrance_name(index),
                    level_name: self.level_name(building, entrance.level_id.as_deref()),
                    selected: chosen == Some(index),
                })
                .collect()
        } else {
            Vec::new()
        };
        let photos = kind == CampusMapCardKind::Building && crate::campus_map::photos::available();
        Some(CampusMapCard {
            title,
            building_name: place,
            campus_name: map.campus_name(building, language),
            level_name,
            room_unplaced: matches!(&self.selection, Selection::Room(target) if target.units.is_empty()),
            no_floor_plans: record.levels.is_empty(),
            kind,
            maps_url,
            building: parent,
            entrances,
            photo_building_id: photos.then(|| record.id.clone()),
            candidates: self.candidates(),
        })
    }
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
                    place: CampusMapPlace::Building {
                        id: record.id.clone(),
                    },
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
                let floor = map.room_level(room, None);
                CampusMapSearchResult {
                    place: CampusMapPlace::Room {
                        id: record.id.clone(),
                    },
                    title: map.room_label(room, language),
                    building_name: map.name(building, language),
                    campus_name: map.campus_name(building, language),
                    level_name: floor.map(|(building, level)| {
                        map.export.buildings[building].levels[level].name.clone()
                    }),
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

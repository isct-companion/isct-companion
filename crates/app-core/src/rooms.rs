//! Which room a printed room string names: Isct-Data's room table
//! (`rooms/v1/rooms.json`, its `docs/rooms.md`) and its one lookup.
//!
//! The school spells a room many ways, and the syllabus, the exam timetable
//! and the map each print their own. Stored records keep the school's text;
//! every reader asks this table what the text names: the code shown on
//! timetables, reminders and widgets, whether two strings are the same room,
//! where the map opens, and what a search finds. A spelling the table cannot
//! read is added to the table, never guessed here.
use crate::locale::{pick, ContentLanguage};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use unicode_normalization::UnicodeNormalization;

/// The format this app reads, and its `index.json` key (`rooms["1"]`).
pub(crate) const FORMAT_VERSION: u32 = 1;

/// The form a string is looked up by, and the one the table's spellings are
/// written in: NFKC, one kind of hyphen, no whitespace, upper case. `ー` is a
/// letter and stays.
pub(crate) fn key(text: &str) -> String {
    text.nfkc()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            c => c,
        })
        .collect::<String>()
        .to_uppercase()
}

/// What separates the rooms of one string, once it is a [`key`].
const SEPARATORS: [char; 5] = [',', '、', ';', '/', '・'];

/// The published file. Fields this version does not know are ignored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    format_version: u32,
    buildings: Vec<Building>,
    rooms: Vec<Room>,
    lists: Vec<List>,
    not_rooms: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Building {
    pub(crate) id: String,
    name: Value,
    pub(crate) aliases: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Room {
    pub(crate) id: String,
    building_id: String,
    /// Its number (`W9-324`), unique on its campus; none for a room the
    /// school only names.
    pub(crate) code: Option<String>,
    name: Option<Value>,
    /// Every spelling, as [`key`]s, its own code among them.
    pub(crate) aliases: Vec<String>,
}

impl Room {
    /// Its code in every language, else its name, for a place that shows the
    /// building beside it; everywhere else `RoomTable::label`.
    pub(crate) fn plain_label(&self, language: ContentLanguage) -> &str {
        self.code
            .as_deref()
            .or_else(|| pick(self.name.as_ref(), language))
            .unwrap_or_default()
    }

    /// Its name in each language it has one in.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        ["ja", "en"]
            .into_iter()
            .filter_map(|language| self.name.as_ref()?.get(language)?.as_str())
    }
}

/// One spelling that names several rooms no separator divides.
#[derive(Deserialize)]
struct List {
    alias: String,
    rooms: Vec<String>,
}

/// What one spelling means, rooms and buildings by their place in the table.
#[derive(Debug, PartialEq)]
pub(crate) enum Meaning {
    /// One room; several when the spelling is ambiguous, which is never
    /// decided for the person.
    Room(Vec<usize>),
    /// All of these rooms.
    List(Vec<usize>),
    Building(Vec<usize>),
    /// Known to name no particular room (`オンライン`).
    NotRoom,
}

/// A string, or one part of it, with what the table says it means.
pub(crate) struct Part<'a> {
    pub(crate) key: String,
    pub(crate) meaning: Option<&'a Meaning>,
}

impl<'a> Part<'a> {
    /// The rooms it surely names.
    fn rooms(&self) -> Option<&'a [usize]> {
        match self.meaning? {
            Meaning::Room(rooms) if rooms.len() == 1 => Some(rooms),
            Meaning::List(rooms) => Some(rooms),
            _ => None,
        }
    }
}

/// A room as two strings are compared by: the table's, or, where the table
/// cannot tell, the normalized text itself.
#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum Named {
    Room(usize),
    Printed(String),
}

/// The parsed table. Empty until one is downloaded: then every string is
/// unknown and reads as the school wrote it.
#[derive(Debug, Default)]
pub(crate) struct RoomTable {
    buildings: Vec<Building>,
    rooms: Vec<Room>,
    /// The building of each room, by place.
    building_of: Vec<usize>,
    /// Whether another room has the same code (`S8-109` on two campuses).
    shared: Vec<bool>,
    meanings: HashMap<String, Meaning>,
}

impl RoomTable {
    /// Parses the published file and checks what its lookups rest on: known
    /// ids, a label for every room, and no spelling of two kinds.
    pub(crate) fn parse(raw: &str) -> Result<Self, String> {
        let document: Document =
            serde_json::from_str(raw).map_err(|error| format!("invalid room table: {error}"))?;
        if document.format_version != FORMAT_VERSION {
            return Err(format!("room table formatVersion must be {FORMAT_VERSION}"));
        }
        let places = |ids: Vec<&String>| -> Result<HashMap<String, usize>, String> {
            let count = ids.len();
            let places: HashMap<_, _> = ids.into_iter().cloned().zip(0..).collect();
            if places.len() == count {
                Ok(places)
            } else {
                Err("the room table lists an id twice".into())
            }
        };
        let buildings = places(document.buildings.iter().map(|row| &row.id).collect())?;
        let rooms = places(document.rooms.iter().map(|row| &row.id).collect())?;
        let building_of = document
            .rooms
            .iter()
            .map(|room| {
                if room.plain_label(ContentLanguage::Ja).is_empty() {
                    return Err(format!("room {} has neither a code nor a name", room.id));
                }
                buildings
                    .get(&room.building_id)
                    .copied()
                    .ok_or_else(|| format!("room {} has no building", room.id))
            })
            .collect::<Result<_, String>>()?;
        let mut coded = HashMap::<&str, usize>::new();
        for code in document
            .rooms
            .iter()
            .filter_map(|room| room.code.as_deref())
        {
            *coded.entry(code).or_default() += 1;
        }
        let shared = document
            .rooms
            .iter()
            .map(|room| room.code.as_deref().is_some_and(|code| coded[code] > 1))
            .collect();
        let mut meanings = HashMap::<String, Meaning>::new();
        for (index, room) in document.rooms.iter().enumerate() {
            for alias in &room.aliases {
                match meanings
                    .entry(alias.clone())
                    .or_insert_with(|| Meaning::Room(Vec::new()))
                {
                    Meaning::Room(rooms) => rooms.push(index),
                    _ => return Err(format!("{alias} has two meanings in the room table")),
                }
            }
        }
        for (index, building) in document.buildings.iter().enumerate() {
            for alias in &building.aliases {
                match meanings
                    .entry(alias.clone())
                    .or_insert_with(|| Meaning::Building(Vec::new()))
                {
                    Meaning::Building(buildings) => buildings.push(index),
                    _ => return Err(format!("{alias} has two meanings in the room table")),
                }
            }
        }
        let lists = document.lists.into_iter().map(|list| {
            let named = list.rooms.iter().map(|id| rooms.get(id).copied());
            let named = named
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| format!("{} names a room the table lacks", list.alias))?;
            Ok((list.alias, Meaning::List(named)))
        });
        let not_rooms = document
            .not_rooms
            .into_iter()
            .map(|alias| Ok((alias, Meaning::NotRoom)));
        for entry in lists.chain(not_rooms) {
            let (alias, meaning) = entry.map_err(|error: String| error)?;
            if meanings.insert(alias.clone(), meaning).is_some() {
                return Err(format!("{alias} has two meanings in the room table"));
            }
        }
        Ok(Self {
            buildings: document.buildings,
            rooms: document.rooms,
            building_of,
            shared,
            meanings,
        })
    }

    pub(crate) fn rooms(&self) -> &[Room] {
        &self.rooms
    }

    /// What the app calls a room everywhere: its code in every language, else
    /// its name; with its building where another room has the same code.
    pub(crate) fn label(&self, room: usize, language: ContentLanguage) -> String {
        let label = self.rooms[room].plain_label(language);
        if self.shared[room] {
            format!("{label} ({})", self.building_name(room, language))
        } else {
            label.to_owned()
        }
    }

    fn building_name(&self, room: usize, language: ContentLanguage) -> &str {
        let building = &self.buildings[self.building_of[room]];
        pick(Some(&building.name), language).unwrap_or_default()
    }

    #[cfg(feature = "campus-map")]
    pub(crate) fn buildings(&self) -> &[Building] {
        &self.buildings
    }

    /// Every spelling with what it means, in no order.
    #[cfg(feature = "campus-map")]
    pub(crate) fn spellings(&self) -> impl Iterator<Item = (&str, &Meaning)> {
        self.meanings
            .iter()
            .map(|(spelling, meaning)| (spelling.as_str(), meaning))
    }

    /// What `raw` means: as one spelling when the table knows it whole,
    /// otherwise part by part.
    pub(crate) fn read(&self, raw: &str) -> Vec<Part<'_>> {
        let part = |key: String| Part {
            meaning: self.meanings.get(&key),
            key,
        };
        let whole = part(key(raw));
        if whole.meaning.is_none() {
            let parts: Vec<_> = whole
                .key
                .split(SEPARATORS)
                .filter(|part| !part.is_empty())
                .map(|key| part(key.to_owned()))
                .collect();
            if parts.len() > 1 {
                return parts;
            }
        }
        vec![whole]
    }

    /// The rooms `raw` names, in its order, when every part of it is read:
    /// a string read in part would hide the rest.
    fn resolve(&self, raw: &str) -> Option<Vec<usize>> {
        let mut seen = HashSet::new();
        let rooms: Option<Vec<_>> = self.read(raw).iter().map(Part::rooms).collect();
        let rooms = rooms?.concat();
        Some(
            rooms
                .into_iter()
                .filter(|room| seen.insert(*room))
                .collect(),
        )
    }

    fn named(&self, raw: &str) -> Vec<Named> {
        self.read(raw)
            .into_iter()
            .filter(|part| !part.key.is_empty())
            .flat_map(|part| match part.rooms() {
                Some(rooms) => rooms.iter().copied().map(Named::Room).collect(),
                None => vec![Named::Printed(part.key)],
            })
            .collect()
    }

    /// Whether `a` and `b` name the same rooms, whatever their spelling and
    /// order. Where the table cannot read one, its text decides.
    pub(crate) fn same(&self, a: &str, b: &str) -> bool {
        let [a, b] = [a, b].map(|raw| BTreeSet::from_iter(self.named(raw)));
        a == b
    }
}

/// A room as a read model carries it.
pub(crate) struct RoomText {
    /// The text as the school printed it or the person typed it: what an edit
    /// form holds and the map is opened with.
    pub(crate) raw: String,
    /// What every compact place shows.
    pub(crate) label: String,
    /// What a detail view adds under the label: the building, the room's
    /// name, and the school's own text where it differs from the label.
    pub(crate) place: Option<String>,
}

impl RoomText {
    /// Text shown as it is: typed by the person, or unknown to the table.
    pub(crate) fn typed(raw: &str) -> Self {
        Self {
            raw: raw.to_owned(),
            label: raw.to_owned(),
            place: None,
        }
    }
}

/// The room table with the language names read in: what read models name
/// rooms with.
#[derive(Clone, Debug)]
pub(crate) struct Rooms {
    table: Arc<RoomTable>,
    language: ContentLanguage,
}

impl Default for Rooms {
    fn default() -> Self {
        Self::new(Arc::default(), ContentLanguage::Ja)
    }
}

impl Rooms {
    pub(crate) fn new(table: Arc<RoomTable>, language: ContentLanguage) -> Self {
        Self { table, language }
    }

    pub(crate) fn language(&self) -> ContentLanguage {
        self.language
    }

    pub(crate) fn table(&self) -> &RoomTable {
        &self.table
    }

    fn join(&self, rooms: &[usize]) -> String {
        let labels: Vec<_> = rooms
            .iter()
            .map(|room| self.table.label(*room, self.language))
            .collect();
        labels.join(", ")
    }

    /// The text every compact place shows for the school's `raw`: the codes
    /// of its rooms, or `raw` itself unless all of it is read.
    pub(crate) fn label(&self, raw: &str) -> String {
        self.table
            .resolve(raw)
            .map_or_else(|| raw.to_owned(), |rooms| self.join(&rooms))
    }

    /// How a room the school printed shows.
    pub(crate) fn printed(&self, raw: &str) -> RoomText {
        let Some(rooms) = self.table.resolve(raw) else {
            return RoomText::typed(raw);
        };
        let table = &self.table;
        let label = self.join(&rooms);
        let mut place: Vec<String> = Vec::new();
        // A label that already has the building needs it no second time.
        for room in rooms.iter().filter(|room| !table.shared[**room]) {
            let building = table.building_name(*room, self.language);
            if !place.iter().any(|known| known == building) {
                place.push(building.to_owned());
            }
        }
        let mut place: Vec<_> = place
            .first()
            .map(|_| place.join(", "))
            .into_iter()
            .collect();
        if let [room] = rooms.as_slice() {
            let room = &table.rooms[*room];
            let name = pick(room.name.as_ref(), self.language);
            place.extend(name.filter(|_| room.code.is_some()).map(str::to_owned));
        }
        if key(raw) != key(&label) {
            place.push(raw.trim().to_owned());
        }
        RoomText {
            raw: raw.to_owned(),
            label,
            place: (!place.is_empty()).then(|| place.join(" · ")),
        }
    }

    /// How a room of `course` shows: the person typed those of their own
    /// courses, the school printed every other.
    pub(crate) fn of_course(&self, course: &Value, raw: &str) -> RoomText {
        if course["source"]["provider"] == "manual" {
            RoomText::typed(raw)
        } else {
            self.printed(raw)
        }
    }

    /// Whether any room of `held` is none of `usual`'s. Without a room on
    /// either side there is nothing to compare.
    pub(crate) fn elsewhere(&self, held: &str, usual: &[&str]) -> bool {
        let held = self.table.named(held);
        let usual: BTreeSet<_> = usual.iter().flat_map(|raw| self.table.named(raw)).collect();
        !usual.is_empty() && held.iter().any(|room| !usual.contains(room))
    }

    /// Every way to write the rooms `raw` may name, as [`key`]s, with its own
    /// text and their buildings: what a search for a room is matched against.
    pub(crate) fn spellings(&self, raw: &str) -> Vec<String> {
        let mut found = vec![key(raw)];
        for part in self.table.read(raw) {
            let (Meaning::Room(rooms) | Meaning::List(rooms)) =
                part.meaning.unwrap_or(&Meaning::NotRoom)
            else {
                continue;
            };
            for place in rooms {
                let building = &self.table.buildings[self.table.building_of[*place]];
                found.extend(building.aliases.iter().cloned());
                let room = &self.table.rooms[*place];
                found.extend(room.aliases.iter().cloned());
                found.extend(room.names().map(key));
            }
        }
        found
    }
}

/// The table published with the map the campus-map tests read.
#[cfg(all(test, rooms_export))]
pub(crate) fn published() -> RoomTable {
    RoomTable::parse(include_str!(env!("ISCT_ROOMS_EXPORT"))).expect("the published room table")
}

#[cfg(all(test, rooms_export))]
#[path = "tests/rooms.rs"]
mod tests;

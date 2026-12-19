//! Isct-Data's room table (`crate::rooms`) as published: one cache row with
//! the file's text. The reference read writes it in the transaction that marks
//! its key fresh; a cache reset drops it, and the file is downloaded again.

use super::*;
use app_rules::rooms::{RoomTable, RoomTableFile, FORMAT_VERSION};

/// The table the room table is stored in. A view that names rooms does not
/// read it itself, yet depends on it (`DataStore::shared_rooms`).
pub(super) const ROOM_TABLE: &str = "room_table";

/// Stores the file, replacing the previous one. Returns 1 when it changed.
pub(crate) fn put_room_table(
    transaction: &Transaction<'_>,
    file: &RoomTableFile,
) -> Result<usize, DataError> {
    Ok(transaction.execute(
        "INSERT INTO room_table(format, data, rooms) VALUES(?1, ?2, ?3)
         ON CONFLICT(format) DO UPDATE SET data=excluded.data, rooms=excluded.rooms
           WHERE room_table.data <> excluded.data",
        params![
            FORMAT_VERSION,
            serde_json::to_string(file)?,
            file.rooms.len()
        ],
    )?)
}

/// Rooms the stored file lists; 0 without one.
pub(crate) fn room_table_rooms(connection: &Connection) -> Result<usize, DataError> {
    Ok(connection
        .query_row(
            "SELECT rooms FROM room_table WHERE format=?1",
            [FORMAT_VERSION],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// The stored table; empty until one is downloaded.
pub(super) fn read_room_table(connection: &Connection) -> Result<RoomTable, DataError> {
    let data: Option<String> = connection
        .query_row(
            "SELECT data FROM room_table WHERE format=?1",
            [FORMAT_VERSION],
            |row| row.get(0),
        )
        .optional()?;
    data.map_or_else(
        || Ok(RoomTable::default()),
        |data| RoomTable::parse(&data).map_err(DataError::from),
    )
}

/// The table as of a commit, parsed once per change to it.
pub(super) type SharedRooms = Mutex<Option<(u64, Arc<RoomTable>)>>;

impl DataStore {
    /// The stored room table as `connection` sees it, which is at least
    /// commit `as_of`. No user intent changes it, so every reader shares it
    /// until it does.
    pub(super) fn shared_rooms(
        &self,
        connection: &Connection,
        as_of: u64,
    ) -> Result<Arc<RoomTable>, DataError> {
        let mut shared = self
            .rooms
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, table)) = shared
            .as_ref()
            .filter(|(read_at, _)| self.room_table_version() <= *read_at)
        {
            return Ok(table.clone());
        }
        let table = Arc::new(read_room_table(connection)?);
        *shared = Some((as_of, table.clone()));
        Ok(table)
    }

    /// The stored room table, for the readers beside the workspace views.
    pub(crate) fn room_table(&self) -> Result<Arc<RoomTable>, DataError> {
        let as_of = self.commit_seq.get();
        self.shared_rooms(&*self.open()?, as_of)
    }

    /// The latest commit to the table, for caches built from it.
    pub(crate) fn room_table_version(&self) -> u64 {
        self.table_versions.latest([ROOM_TABLE])
    }
}

//! The campus map's page and its search.
use crate::{
    json::{project, project_input},
    types::{CampusMapIntent, CampusMapScene, CampusMapSearch},
    SdkError, Session,
};

/// The campus map over the file Core downloaded. Each call runs off the
/// caller's thread like every other read: the first one unpacks the file.
/// Until the file is stored `has` answers false, so shells show no map, and
/// `open` and `search` fail as unavailable.
///
/// The page is Core's, one per session: the shell opens it (replacing any
/// other), sends each intent with the page from the scene, draws the scene
/// with the highest `revision` it has seen, and closes the page when it
/// leaves the screen. Intents for a replaced page answer `None`.
#[uniffi::export]
impl Session {
    /// Whether the locally committed export can place a course room.
    pub async fn campus_map_has(&self, room: String) -> Result<bool, SdkError> {
        self.run_blocking(move |inner| Ok(inner.core.campus_map.has(&room)?))
            .await
    }

    /// Opens a map page on a room string, or on none to browse, replacing
    /// any other; answers its first scene. The page's id is taken now,
    /// before the file loads, so a close or a later open that comes first
    /// supersedes this one.
    pub async fn campus_map_open(&self, room: Option<String>) -> Result<CampusMapScene, SdkError> {
        let page = self.inner.core.campus_map.reserve();
        self.run_blocking(move |inner| project(inner.core.campus_map.open(page, room.as_deref())?))
            .await
    }

    /// The places a search box's text names; the answer carries the text,
    /// so a shell drops answers to text since changed.
    pub async fn campus_map_search(
        &self,
        page: u64,
        query: String,
    ) -> Result<CampusMapSearch, SdkError> {
        self.run_blocking(move |inner| project(inner.core.campus_map.search(page, &query)?))
            .await
    }

    /// One intent on an open page; answers the new scene, or `None` when
    /// nothing drawn changed.
    pub async fn campus_map_send(
        &self,
        page: u64,
        data_hash: String,
        intent: CampusMapIntent,
    ) -> Result<Option<CampusMapScene>, SdkError> {
        self.run_blocking(move |inner| {
            let intent = project_input(intent)?;
            project(inner.core.campus_map.send(page, &data_hash, intent)?)
        })
        .await
    }

    /// Sends one photo of the card's `photo_building_id`. `jpeg` is
    /// re-encoded from the camera's pixels, so it carries no EXIF; Core
    /// refuses anything else. Returns once the inbox stored it.
    pub async fn campus_map_upload_photo(
        &self,
        building_id: String,
        jpeg: Vec<u8>,
    ) -> Result<(), SdkError> {
        self.run(move |inner| async move {
            let upload = inner.core.campus_map.upload_photo(&building_id, jpeg);
            Ok(upload.await?)
        })
        .await
    }

    /// Forgets the page, and any open still loading; their scenes name
    /// nothing afterwards.
    pub fn campus_map_close(&self) {
        self.inner.core.campus_map.close();
    }
}

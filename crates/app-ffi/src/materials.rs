//! Course files, and the pictures in LMS text.
use crate::{
    json::project,
    types::{LmsBlock, Material},
    SdkError, Session,
};

/// LMS text as a read model gives it (`bodyHtml`), cut at its pictures.
#[uniffi::export]
pub fn lms_blocks(html: String) -> Result<Vec<LmsBlock>, SdkError> {
    project(app_core::views::lms_blocks(&html))
}

#[uniffi::export]
impl Session {
    /// What `source` opens as, for the course `course_id`.
    pub async fn open_material(
        &self,
        course_id: String,
        source: String,
        download: bool,
        read_text: bool,
        limit: Option<u64>,
    ) -> Result<Material, SdkError> {
        self.run(move |inner| async move {
            let materials = inner.core.course_files.materials()?;
            let opened = materials.open(course_id, source, download, read_text, limit);
            project(opened.await?)
        })
        .await
    }

    /// A picture of the course's text (`LmsBlock::Picture`), from the course
    /// folder or downloaded within the automatic download limit.
    pub async fn load_picture(
        &self,
        course_id: String,
        source: String,
    ) -> Result<Material, SdkError> {
        self.run(move |inner| async move {
            let materials = inner.core.course_files.materials()?;
            project(materials.preview(course_id, source, false, false).await?)
        })
        .await
    }
}

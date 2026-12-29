//! The read models a shell asks for, and the widgets that show two of them.
use super::Core;
use crate::{
    read_models::{
        schedule::{self, ScheduleQuerySnapshot},
        ReadModelError,
    },
    widgets::{self, WidgetPort, WidgetRoute},
};
use app_jobs::public::{references::ReferenceError, syllabus};
use app_rules::{
    finder::{FinderPage, FinderRequest},
    text::locale::ContentLanguage,
    views::{query::WorkspaceQuery, syllabus::CourseSyllabus, widgets::WidgetDestination},
};
use std::sync::Arc;

impl Core {
    /// Evaluate a page's related queries against one coherent database snapshot.
    pub fn schedule_query(
        &self,
        queries: Vec<WorkspaceQuery>,
    ) -> Result<ScheduleQuerySnapshot, ReadModelError> {
        schedule::answer(&self.store, queries)
    }

    pub fn finder_query(&self, request: FinderRequest) -> Result<FinderPage, ReadModelError> {
        self.finder.query(&self.store, request)
    }

    /// Builds the course finder for the quarter the planner opens on, which
    /// the first search would otherwise wait for. A shell that shows the
    /// finder calls it once its first page has rendered; a search that comes
    /// in while it runs waits for this build, not its own.
    pub fn prepare_finder(&self) -> Result<(), ReadModelError> {
        self.finder.prepare(&self.store)
    }

    /// The structured syllabus behind a syllabus link Core gave out
    /// (`syllabus_url`), in the content language: Isct-Data's file of the
    /// course, downloaded when this device has no current copy, or why there
    /// is none.
    pub async fn course_syllabus(&self, url: &str) -> Result<CourseSyllabus, ReferenceError> {
        let Some(offering) = app_rules::school::syllabus::syllabus_offering(url) else {
            return Ok(CourseSyllabus::SchoolPage);
        };
        let language = ContentLanguage::of(&*self.store.load_fields(&[])?);
        syllabus::read(&self.store, &offering, language).await
    }

    pub fn attach_widgets(&self, port: Arc<dyn WidgetPort>, render_boundaries: bool) {
        self.widgets.attach(port, render_boundaries);
    }

    pub fn refresh_widgets(&self) {
        self.widgets.refresh();
    }

    pub fn widget_route(
        &self,
        destination: WidgetDestination,
    ) -> Result<WidgetRoute, ReadModelError> {
        widgets::route(&self.store, destination)
    }
}

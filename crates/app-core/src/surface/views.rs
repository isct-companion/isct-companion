//! What a page reads: the queries with their answers, LMS text cut at its
//! pictures, the course finder, and where a widget leads. Changing anything is a `workspace` intent.

pub use crate::read_models::{schedule::ScheduleQuerySnapshot, ReadModelError};
pub use crate::widgets::WidgetRoute;
pub use app_rules::{
    error::RuleError,
    finder::{
        FinderPage, FinderRequest, RequiredCourses, RequiredCoursesRequest, YearChoices, YearPlan,
        YearPlanRequest,
    },
    views::{
        lms_html::lms_blocks,
        query::WorkspaceQuery,
        widgets::{WidgetDestination, WidgetKind},
    },
    workspace::periods::default_teaching_periods,
};

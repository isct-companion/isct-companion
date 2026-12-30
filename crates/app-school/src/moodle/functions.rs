//! The closed, read-only list of Moodle functions this app reads with.
//!
//! The school's mobile service also grants write functions (assignment
//! submission, `mod_ttws_*` evaluations, …). Both read transports take a
//! [`MoodleFunction`], never a function name string, so no read path can
//! express a write. The submission writes are a separate closed list in
//! `submission`, reachable only through the submission service's grant.

use app_rules::freshness::Dataset;

/// One read-only Moodle external function.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MoodleFunction {
    SiteInfo,
    DashboardBlocks,
    EnrolledCoursesByTimeline,
    CourseContents,
    /// AJAX only: the mobile service does not include it, so the token
    /// transport reads `CourseContents` instead.
    CourseformatState,
    ActionEventsByTimesort,
    CalendarUpcomingView,
    CalendarMonthlyView,
    AssignGetAssignments,
    AssignGetSubmissionStatus,
    QuizGetQuizzesByCourses,
    QuizGetUserAttempts,
    QuizGetUserBestGrade,
    /// The quiz's active access rules (password, Safe Exam Browser, time
    /// limit); `QuizGetQuizzesByCourses` hides the password from students.
    #[cfg(test)]
    QuizGetQuizAccessInformation,
    ForumGetForumsByCourses,
    ForumGetForumDiscussions,
    PageGetPagesByCourses,
    ResourceGetResourcesByCourses,
    FolderGetFoldersByCourses,
    UrlGetUrlsByCourses,
}

impl MoodleFunction {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::SiteInfo => "core_webservice_get_site_info",
            Self::DashboardBlocks => "core_block_get_dashboard_blocks",
            Self::EnrolledCoursesByTimeline => {
                "core_course_get_enrolled_courses_by_timeline_classification"
            }
            Self::CourseContents => "core_course_get_contents",
            Self::CourseformatState => "core_courseformat_get_state",
            Self::ActionEventsByTimesort => "core_calendar_get_action_events_by_timesort",
            Self::CalendarUpcomingView => "core_calendar_get_calendar_upcoming_view",
            Self::CalendarMonthlyView => "core_calendar_get_calendar_monthly_view",
            Self::AssignGetAssignments => "mod_assign_get_assignments",
            Self::AssignGetSubmissionStatus => "mod_assign_get_submission_status",
            Self::QuizGetQuizzesByCourses => "mod_quiz_get_quizzes_by_courses",
            Self::QuizGetUserAttempts => "mod_quiz_get_user_attempts",
            Self::QuizGetUserBestGrade => "mod_quiz_get_user_best_grade",
            #[cfg(test)]
            Self::QuizGetQuizAccessInformation => "mod_quiz_get_quiz_access_information",
            Self::ForumGetForumsByCourses => "mod_forum_get_forums_by_courses",
            Self::ForumGetForumDiscussions => "mod_forum_get_forum_discussions",
            Self::PageGetPagesByCourses => "mod_page_get_pages_by_courses",
            Self::ResourceGetResourcesByCourses => "mod_resource_get_resources_by_courses",
            Self::FolderGetFoldersByCourses => "mod_folder_get_folders_by_courses",
            Self::UrlGetUrlsByCourses => "mod_url_get_urls_by_courses",
        }
    }

    /// Offered by the `moodle_mobile_app` service (REST + token).
    pub(crate) const fn via_rest(self) -> bool {
        !matches!(self, Self::CourseformatState)
    }

    /// Marked `ajax => true` and therefore callable with a session cookie and
    /// sesskey. Measured 2026-10-20: the module getters and
    /// `core_course_get_contents` answer `servicenotavailable` there.
    pub(crate) const fn via_ajax(self) -> bool {
        matches!(
            self,
            Self::EnrolledCoursesByTimeline
                | Self::CourseformatState
                | Self::ActionEventsByTimesort
                | Self::CalendarUpcomingView
                | Self::CalendarMonthlyView
        )
    }
}

/// The token functions a read of `dataset` calls (`site_info` proves the
/// token first). When the token is known unable to serve any of them, the
/// key reads with the session cookie only (`app_jobs::school::holds::usable_path`).
pub fn token_functions(dataset: Dataset) -> &'static [MoodleFunction] {
    use MoodleFunction as F;
    match dataset {
        Dataset::LmsEnrolment => &[
            F::SiteInfo,
            F::EnrolledCoursesByTimeline,
            F::DashboardBlocks,
        ],
        Dataset::LmsDeadlines => &[
            F::SiteInfo,
            F::ActionEventsByTimesort,
            F::CalendarUpcomingView,
        ],
        Dataset::LmsCourse => &[
            F::SiteInfo,
            F::CourseContents,
            F::PageGetPagesByCourses,
            F::ResourceGetResourcesByCourses,
            F::FolderGetFoldersByCourses,
            F::UrlGetUrlsByCourses,
            F::AssignGetAssignments,
            F::ForumGetForumsByCourses,
            F::ForumGetForumDiscussions,
        ],
        Dataset::LmsAssign => &[
            F::SiteInfo,
            F::AssignGetAssignments,
            F::QuizGetQuizzesByCourses,
            F::AssignGetSubmissionStatus,
            F::QuizGetUserAttempts,
            F::QuizGetUserBestGrade,
        ],
        Dataset::LmsHistory => &[F::SiteInfo, F::CalendarMonthlyView],
        Dataset::KyomuPage | Dataset::Reference | Dataset::Announcements => &[],
    }
}

/// The canonical `sync_runs.source` of an LMS key: the function that reads
/// its inventory.
pub fn source(dataset: Dataset) -> &'static str {
    match dataset {
        Dataset::LmsEnrolment => MoodleFunction::EnrolledCoursesByTimeline.name(),
        Dataset::LmsDeadlines => MoodleFunction::ActionEventsByTimesort.name(),
        Dataset::LmsAssign => MoodleFunction::AssignGetSubmissionStatus.name(),
        Dataset::LmsHistory => MoodleFunction::CalendarMonthlyView.name(),
        _ => MoodleFunction::CourseContents.name(),
    }
}

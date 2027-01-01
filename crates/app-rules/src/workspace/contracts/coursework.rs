//! What a course hands out and asks for: its materials and its assignments, and
//! the person's marks on them.
use super::{SourceRef, SyncMeta};
use crate::school::lms::{ForumPost, Submission};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

contract!(Assignment {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"assignment\""))] pub kind: String, pub course_id: String, pub title: String, pub details: String,
    pub due_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub lms_cmid: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub lms_course_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "\"unknown\" | \"open\" | \"submitted\" | \"graded\""))] pub submission: Option<Submission>,
    /// The grade as displayed by the LMS.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub grade: Option<String>,
    /// When a read of the LMS first found the grade.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub graded_at: Option<String>,
    /// Whether a read of the assignment's state has landed: a later one
    /// compares the grade.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub state_read: Option<bool>,
    /// Whether the LMS still takes work after the deadline, once it said so.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub accepts_submission: Option<bool>,
    /// Whether the assignment is handed in as files, once its settings said so.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub takes_files: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "\"unknown\" | \"draft\" | \"submitted\" | \"late\" | \"not-submitted\""))] pub submission_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub completed_at: Option<String>,
    pub source: SourceRef,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});

// What the LMS's reader gives as `null` when there is nothing is written as
// `null`; what it leaves out is left out.
//
// One file of an LMS folder, as its folder page lists it.
contract!(FolderFile { pub name: String, pub url: String });

contract!(Material {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"material\""))] pub kind: String, pub course_id: String, pub session: i32, pub title: String,
    #[serde(rename = "type")] #[cfg_attr(feature = "ts", ts(type = "\"pdf\" | \"link\" | \"video\""))] pub material_type: String,
    /// The module's name as the LMS gives it; `title` is what is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub cmid: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub lms_course_id: Option<u64>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub section_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub section_number: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub section_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub module: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub visible: Option<bool>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub body_html: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub resource_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub forum_posts: Option<Vec<ForumPost>>,
    /// A folder's files, kept from its last successful read.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub folder_files: Option<Vec<FolderFile>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub url: Option<String>,
    /// The time of its newest file, in Unix seconds, when the LMS gives one.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional, type = "number"))] pub modified: Option<i64>,
    /// When a read of the LMS first saw it in a course read before.
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub new_at: Option<String>,
    pub source: SourceRef,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] #[cfg_attr(feature = "ts", ts(optional))] pub missing_since: Option<String>,
});

contract!(AssignmentMark {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub source_key: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub assignment_id: Option<String>,
    pub hidden: bool,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub pinned: Option<bool>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub completed_at: Option<String>,
});

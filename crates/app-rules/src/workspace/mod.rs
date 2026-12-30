//! The workspace document: its records, the settings among them, and what each
//! must be. It is one JSON document from the store to the shells; what its
//! records mean together is the modules' above.
pub mod dates;
pub mod records;

pub mod class_groups;
pub mod course_ids;
pub mod fields;
pub mod periods;

pub mod contracts;
pub mod courses;
pub mod rows;
pub mod school_records;
pub mod study_profile;

pub mod academic_profile;
pub mod changes;
pub mod checks;
pub mod colors;
pub mod initial;
pub mod notifications;
pub mod settings;
pub mod versions;

pub mod backup;
pub mod retention;

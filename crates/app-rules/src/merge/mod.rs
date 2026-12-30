//! What becomes of records that meet: two copies of the person's own, and the
//! school's records with the person's. Reading and storing them is the
//! callers'.
pub mod document;
pub mod local_edit;
pub mod old_copy;
pub mod units;

pub mod overlays;

pub mod catalog;
pub mod drafts;

pub mod courses;
pub mod shown;

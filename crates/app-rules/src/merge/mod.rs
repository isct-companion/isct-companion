//! What becomes of records that meet: two copies of the person's own, and the
//! school's records with the person's. Reading and storing them is the
//! callers'.
pub mod order;

pub mod cloud;
pub mod edit_history;
pub mod local_edit;

pub mod overlays;

pub mod catalog;
pub mod drafts;

pub mod courses;
pub mod shown;

pub mod layered;
pub mod session_diff;

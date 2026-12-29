//! Text: the language school text reads in, plain text from school HTML, and
//! how two versions of a text are compared and merged. Nothing here knows a
//! record of the workspace but its language settings.
pub mod html;
pub mod locale;
pub mod merge;
pub mod search;
pub(crate) mod spelling;

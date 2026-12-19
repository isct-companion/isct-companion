//! What happens without anyone asking: the plan engine and the jobs it runs.
//! Nothing here faces the person; a command or a page asks `crate::facade`.
//!
//! Declared lowest first: a module uses those before it, never after. The
//! blank lines keep rustfmt from sorting them.
pub(crate) mod engine;

pub(crate) mod school;

pub(crate) mod public;

pub mod cloud;

pub(crate) mod reminders;

pub mod exports;

pub(crate) mod cleanup;

pub(crate) mod status;

pub(crate) mod sync;

//! The campus printer as the person's own app sees it, the same answer as
//! the printer setting and `campus-printer.status`.
use super::reads::NoArgs;
use super::registry::{Effect, Tool};
use super::{runtime, AgentError, Context};
use crate::campus_printer::{status, CampusPrinterStatus};

pub(super) struct CampusPrinter;

impl Tool for CampusPrinter {
    const NAME: &'static str = "campus_printer";
    const DESCRIPTION: &'static str = "Whose student ID campus print jobs bill, whether the printer answers on this network (one short connect to it), and whether the system has the app's printer queue.";
    const EFFECT: Effect = Effect::Read;
    const OPEN_WORLD: bool = true;
    type Args = NoArgs;
    type Output = CampusPrinterStatus;

    fn run(cx: &Context<'_>, _: NoArgs) -> Result<CampusPrinterStatus, AgentError> {
        Ok(runtime()?.block_on(status(cx.sessions)))
    }
}

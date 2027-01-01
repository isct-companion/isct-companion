//! The operations Core offers its entries, in one list: what each is called,
//! what it takes, how far it reaches and how it runs
//! (`approach/agent-tool-registry`). The command line is made from this list,
//! and so are the MCP tools for changes, notes and course files;
//! `tests/operations.rs` holds every desktop command and phone SDK method
//! against it. What an operation does is `Core`'s; this is only the list.
//!
//! A query or change added to [`WorkspaceQuery`] or [`WorkspaceIntent`] is an
//! operation here by itself: its name, arguments and their descriptions come
//! from the type.
mod accounts;
mod from_type;
mod list;
pub(crate) mod schema;

pub use accounts::Question;
pub use from_type::kebab;
pub use list::operations;

use crate::{course_files::CourseFiles, workspace::WorkspaceIntent, Core};
use app_rules::error::{Coded, CoreFailure, ErrorCode};
use futures_util::future::BoxFuture;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};

/// How far an operation reaches (slotledger `j3cqr0`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    /// Reads what is on this device.
    Read,
    /// Changes the person's own data on this device.
    Local,
    /// Signs in to the school, or reads from it, or from the published data,
    /// what this device does not have yet.
    Network,
    /// Cannot be taken back: the person is told what it does and agrees each
    /// time (`Operation::call`). No argument answers for them.
    Confirmed,
}

/// The person at the entry that runs an operation. An entry without one
/// answers with a failure, never in their place.
pub trait Person: Send + Sync {
    fn ask(&self, question: Question) -> Result<String, CoreFailure>;
    /// Whether the person agrees to `action`, which says what will happen.
    fn confirm(&self, action: &str) -> Result<bool, CoreFailure>;
}

type Answer = Result<Value, CoreFailure>;
type RunOnCore = Box<
    dyn for<'a> Fn(&'a Core, &'a dyn Person, Map<String, Value>) -> BoxFuture<'a, Answer>
        + Send
        + Sync,
>;
type RunInFolder =
    Box<dyn Fn(CourseFiles, Map<String, Value>) -> BoxFuture<'static, Answer> + Send + Sync>;

enum Runs {
    OnCore(RunOnCore),
    /// Needs the person's course folder and nothing else of Core, so the
    /// agent's tools run it as it is.
    InFolder(RunInFolder),
}

#[derive(Serialize)]
pub struct Operation {
    pub domain: &'static str,
    pub action: String,
    pub about: String,
    pub level: Level,
    /// The JSON Schema of each argument.
    pub arguments: Map<String, Value>,
    pub required: Vec<String>,
    /// The variant of the domain's type this operation is.
    #[serde(skip)]
    kind: Option<String>,
    #[serde(skip)]
    run: Runs,
}

impl Operation {
    /// `domain.action`, the name every entry knows it by.
    pub fn name(&self) -> String {
        format!("{}.{}", self.domain, self.action)
    }

    /// Runs it with its arguments by name, once the person agreed where its
    /// level asks for that. One it does not take is refused, and a `now` left
    /// out is Core's own clock.
    pub async fn call(
        &self,
        core: &Core,
        person: &dyn Person,
        arguments: Map<String, Value>,
    ) -> Answer {
        let arguments = self.taken(arguments)?;
        if self.level == Level::Confirmed {
            let given = Value::Object(arguments.clone());
            if !person.confirm(&format!("{} {given}\n{}.", self.name(), self.about))? {
                return Err(CoreFailure::new(ErrorCode::Cancelled, "the person did not agree"));
            }
        }
        match &self.run {
            Runs::OnCore(run) => run(core, person, arguments).await,
            Runs::InFolder(run) => run(core.course_files.clone(), arguments).await,
        }
    }

    /// Runs an operation on the course folder for an entry that holds no
    /// whole Core (an agent's tools).
    #[cfg(feature = "agent")]
    pub(crate) async fn call_in_folder(
        &self,
        files: &CourseFiles,
        arguments: Map<String, Value>,
    ) -> Answer {
        match &self.run {
            Runs::InFolder(run) => run(files.clone(), self.taken(arguments)?).await,
            Runs::OnCore(_) => Err(CoreFailure::new(
                ErrorCode::Internal,
                format!("{} needs all of Core", self.name()),
            )),
        }
    }

    /// The change a `commit` operation makes with these arguments, for an
    /// entry that commits it on its own terms (an agent's tools).
    #[cfg(feature = "agent")]
    pub(crate) fn intent(
        &self,
        arguments: Map<String, Value>,
    ) -> Result<WorkspaceIntent, CoreFailure> {
        let intent = parse(self.taken(arguments)?)?;
        check_draft(&intent)?;
        Ok(intent)
    }

    fn taken(&self, mut arguments: Map<String, Value>) -> Result<Map<String, Value>, CoreFailure> {
        if let Some(unknown) = arguments
            .keys()
            .find(|name| !self.arguments.contains_key(*name))
        {
            return Err(invalid(format!("{} takes no {unknown}", self.name())));
        }
        if self.arguments.contains_key("now") {
            arguments
                .entry("now")
                .or_insert_with(|| app_infra::clock::now().to_rfc3339().into());
        }
        if let Some(kind) = &self.kind {
            arguments.insert("kind".into(), kind.as_str().into());
        }
        Ok(arguments)
    }
}

fn parse<T: DeserializeOwned>(arguments: Map<String, Value>) -> Result<T, CoreFailure> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| invalid(error.to_string()))
}

fn check_draft(intent: &WorkspaceIntent) -> Result<(), CoreFailure> {
    intent
        .check_draft()
        .map_err(|error| invalid(format!("draft: {error}")))
}

fn answer(value: &impl Serialize) -> Answer {
    serde_json::to_value(value)
        .map_err(|error| CoreFailure::new(ErrorCode::Internal, error.to_string()))
}

fn coded(error: impl Coded) -> CoreFailure {
    CoreFailure::of(&error)
}

fn invalid(detail: String) -> CoreFailure {
    CoreFailure::new(ErrorCode::InvalidInput, detail)
}

#[cfg(test)]
#[path = "tests/operations.rs"]
mod tests;

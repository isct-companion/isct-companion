//! Every tool's contract in one list: name, description, side effect,
//! argument and answer types, and the changes it reads. The HTTP adapter
//! serves this list as `tools/list`; the JSON Schemas come from the Rust
//! types themselves.
#[cfg(debug_assertions)]
use super::school;
use super::{
    assignments, calendar, campus_printer, content, courses, files, logs, records, submissions,
    sync, timetable, writes,
};
use super::{runtime, AgentError, Context};
use crate::operations::{
    operations,
    schema::{input_schema, schema},
    Level, Operation,
};
use app_rules::workspace::changes::WorkspaceChange;
use schemars::{generate::SchemaSettings, JsonSchema};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

/// What a call does besides answering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    /// Reads; changes nothing.
    Read,
    /// Changes the person's own local data (plans, weekly events, hidden
    /// assignments).
    LocalWrite,
    /// Changes the school's LMS: hands work in or removes it. Needs the
    /// person's LMS switch, and asks every client to confirm with the person
    /// each time, whatever its approval mode.
    LmsWrite,
    /// Dev builds only: any request other than GET or HEAD to a school site
    /// (`approach/mcp-dev-school-fetch`). Asks every client to confirm with
    /// the person each time.
    #[cfg(debug_assertions)]
    SchoolSend,
}

/// Whether every call asks the person, whatever the client's approval mode.
const fn asks(effect: Effect) -> bool {
    match effect {
        Effect::LmsWrite => true,
        #[cfg(debug_assertions)]
        Effect::SchoolSend => true,
        Effect::Read | Effect::LocalWrite => false,
    }
}

/// The `_meta` key that has Claude Code ask the person before every call,
/// even in bypass mode (`approach/mcp-local-server`).
const REQUIRES_INTERACTION: &str = "anthropic/requiresUserInteraction";

pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub effect: Effect,
    /// Changes nothing (MCP `readOnlyHint`).
    pub read_only: bool,
    /// May remove or overwrite what is there (MCP `destructiveHint`).
    pub destructive: bool,
    /// Repeating the call with the same arguments changes nothing more
    /// (MCP `idempotentHint`).
    pub idempotent: bool,
    /// Reaches beyond this device, to the school (MCP `openWorldHint`).
    pub open_world: bool,
    /// The tool's MCP `_meta`, as the adapter lists it.
    pub meta: Map<String, Value>,
    pub input_schema: Map<String, Value>,
    pub output_schema: Map<String, Value>,
    pub(super) reads: &'static [WorkspaceChange],
    run: Run,
}

type Run = Box<dyn Fn(&Context<'_>, Value) -> Result<Value, AgentError> + Send + Sync>;
type RunOperation<Output> =
    fn(&Context<'_>, &Operation, Map<String, Value>) -> Result<Output, AgentError>;

impl ToolSpec {
    pub(super) fn run(&self, cx: &Context<'_>, args: Value) -> Result<Value, AgentError> {
        (self.run)(cx, args)
    }
}

/// One tool. `Args` and `Output` are its whole contract: unknown arguments
/// are rejected, and only the fields `Output` names reach a client.
pub(super) trait Tool {
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    const EFFECT: Effect;
    const DESTRUCTIVE: bool = false;
    /// Reads are idempotent by nature; a write says so itself.
    const IDEMPOTENT: bool = false;
    /// Sends requests of the agent's own to the school.
    const OPEN_WORLD: bool = false;
    /// The changes its answer is computed from, as the shared queries
    /// declare theirs; a tool that reads tables directly loads no view.
    const READS: &'static [WorkspaceChange] = &[];
    type Args: DeserializeOwned + JsonSchema;
    type Output: Serialize + JsonSchema;
    fn run(cx: &Context<'_>, args: Self::Args) -> Result<Self::Output, AgentError>;
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct NoArgs {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct IdArgs {
    pub(super) id: String,
}

/// A change of the app's that is a tool as it is: Core's own operation, with
/// its name, arguments and rules (`approach/agent-tool-registry`).
struct Change {
    /// The operation, in its `commit` domain.
    action: &'static str,
    /// Where a caller finds what the arguments name.
    source: &'static str,
    destructive: bool,
    idempotent: bool,
}

/// Changes nothing the person typed, and the same call again changes nothing.
const fn mark(action: &'static str, source: &'static str) -> Change {
    Change {
        action,
        source,
        destructive: false,
        idempotent: true,
    }
}

/// Replaces or removes what the person entered.
const fn replace(action: &'static str, source: &'static str) -> Change {
    Change {
        action,
        source,
        destructive: true,
        idempotent: false,
    }
}

const CHANGES: &[Change] = &[
    mark("mark-session", "`key` is an occurrence's in `schedule`."),
    replace(
        "decide-session",
        "`review` and `version` are a review's `id` and `version` in `session_reviews`; an `attach` names one of its `candidates`. Ask the person first: it settles what their own change meant.",
    ),
    replace(
        "set-class-room",
        "`key` is an occurrence's in `schedule`; one class or every week of it, as `scope` says.",
    ),
    replace(
        "edit-exam",
        "`examKey` is an exam's `key` in `exams`. Send every field that should differ from the published one.",
    ),
    mark(
        "link-exam",
        "`examKey` is an exam's `key` in `exams`, `courseId` a course's `id` in `courses`.",
    ),
    replace("remove-exam", "`examKey` is an exam's `key` in `exams`."),
    mark(
        "record-lesson",
        "`occurrence` is a class's and `sectionId` a lesson's in `course_content`.",
    ),
    replace(
        "remove-lesson-mark",
        "`occurrence` is a class's in `course_content`.",
    ),
    replace(
        "edit-class-days",
        "Use it to add a make-up class. `key` is one of a class's `keys` in `course_content`.",
    ),
    mark(
        "set-assignment-mark",
        "Only the fields given change. The LMS is not touched.",
    ),
    replace(
        "save-course",
        "To change a course, `editing` is its `id` and, as `version`, its `editVersion` in `courses`; leave it out for a new one.",
    ),
    replace(
        "delete-course-batch",
        "Each course is its `id` and, as `version`, its `editVersion` in `courses`; one from the school is left as it is.",
    ),
    mark(
        "set-course-on-timetable",
        "`courseId` is a course's `id` in `courses`.",
    ),
    replace(
        "save-calendar-exception",
        "To change one, `editing` is the `exception` of its day in `academic_year`; leave it out for a new one.",
    ),
    replace(
        "delete-calendar-exception",
        "`exception` is that of its day in `academic_year`.",
    ),
    replace(
        "save-intensive-schedule",
        "To change one, `editing` is the `id` and, as `version`, the `editVersion` of `intensive` in `course`; leave it out for a first one.",
    ),
    Change {
        destructive: false,
        ..replace("copy-events", "Terms are YYYY-nQ.")
    },
];

static TOOLS: LazyLock<Vec<ToolSpec>> = LazyLock::new(|| {
    let mut tools = vec![
        entry::<timetable::Today>(),
        entry::<timetable::Schedule>(),
        entry::<timetable::Courses>(),
        entry::<timetable::Exams>(),
        entry::<timetable::SessionReviews>(),
        entry::<courses::Course>(),
        entry::<content::CourseContent>(),
        entry::<courses::LectureSearch>(),
        entry::<calendar::AcademicYear>(),
        entry::<courses::SearchCatalog>(),
        entry::<records::Registration>(),
        entry::<records::Grades>(),
        entry::<records::Gpa>(),
        entry::<records::Requirements>(),
        entry::<courses::Recommended>(),
        entry::<assignments::Assignment>(),
        entry::<assignments::WorkspaceStatus>(),
        entry::<sync::SyncStatus>(),
        entry::<logs::ApplicationLogs>(),
        entry::<campus_printer::CampusPrinter>(),
        entry::<writes::PlanAdd>(),
        entry::<writes::PlanRemove>(),
        entry::<writes::WeeklyEventCreate>(),
        entry::<writes::WeeklyEventUpdate>(),
        entry::<writes::WeeklyEventDelete>(),
        entry::<sync::SyncRefresh>(),
        entry::<assignments::WorkspaceCreate>(),
        entry::<submissions::SubmissionPrepare>(),
        entry::<submissions::SubmissionSave>(),
        entry::<submissions::SubmissionRemove>(),
        entry::<submissions::SubmissionStatus>(),
        #[cfg(debug_assertions)]
        entry::<school::SchoolFetch>(),
        #[cfg(debug_assertions)]
        entry::<school::SchoolSend>(),
    ];
    for operation in operations() {
        let tool = match (operation.domain, operation.action.as_str()) {
            ("commit", action) => {
                let Some(change) = CHANGES.iter().find(|change| change.action == action) else {
                    continue;
                };
                changed_by(operation, change)
            }
            ("materials", "open") => limited(in_folder::<files::Opened, files::Opened>(
                operation,
                "`source` is the `url` of an item in `course_content`, of an attachment, or of a file in an earlier answer. If a large download outlasts the call, call again: it goes on, and the file is kept.",
            )),
            ("notes", "list") => in_folder::<Vec<files::Note>, files::Notes>(
                operation,
                "`sectionIds` are lessons' in `course_content`.",
            ),
            ("notes", "read") => in_folder::<files::Note, files::Note>(
                operation,
                "`id` is a note's in `notes_list`.",
            ),
            ("notes", "save") => ToolSpec {
                destructive: true,
                ..in_folder::<files::Note, files::Note>(
                    operation,
                    "`id` is a note's in `notes_list`; read it first, since its whole text is replaced.",
                )
            },
            _ => continue,
        };
        tools.push(tool);
    }
    tools
});

#[derive(Serialize, JsonSchema)]
struct Committed {
    /// Whether the call changed anything: false when it was so already.
    changed: bool,
}

fn changed_by(operation: Operation, change: &Change) -> ToolSpec {
    ToolSpec {
        destructive: change.destructive,
        idempotent: change.idempotent,
        ..generated::<Committed>(
            operation.action.replace('-', "_"),
            operation,
            change.source,
            |cx, operation, args| {
                let changed =
                    crate::workspace::commit_for_agent(cx.store, operation.intent(args)?)?;
                Ok(Committed { changed })
            },
        )
    }
}

/// The tool of one of Core's operations on the course folder. `Fields` names
/// what of its answer reaches a client, as `Output` does for a `Tool`.
fn in_folder<Fields, Output>(operation: Operation, source: &str) -> ToolSpec
where
    Fields: DeserializeOwned + Into<Output> + 'static,
    Output: Serialize + JsonSchema + 'static,
{
    generated::<Output>(
        operation.name().replace('.', "_"),
        operation,
        source,
        |cx, operation, args| {
            let answer = runtime()?.block_on(operation.call_in_folder(cx.files, args))?;
            let named = Fields::deserialize(&answer)
                .map_err(|error| AgentError::Compatibility(error.to_string()))?;
            Ok(named.into())
        },
    )
}

/// Holds a tool to the person's size limit for automatic downloads until a
/// call says `large`. The operation's own default is for a person, who asked
/// for that file.
fn limited(mut tool: ToolSpec) -> ToolSpec {
    if let Some(large) = tool
        .input_schema
        .get_mut("properties")
        .and_then(|arguments| arguments.get_mut("large"))
    {
        large["default"] = json!(false);
    }
    let run = tool.run;
    tool.run = Box::new(move |cx, mut args| {
        if let Some(args) = args.as_object_mut() {
            args.entry("large").or_insert(json!(false));
        }
        run(cx, args)
    });
    tool
}

/// A tool that is an operation of Core's as it is: its name, arguments and
/// description, and the effect its level says. `source` adds where a caller
/// finds what the arguments name.
fn generated<Output: Serialize + JsonSchema + 'static>(
    name: String,
    operation: Operation,
    source: &str,
    run: RunOperation<Output>,
) -> ToolSpec {
    let local = operation.level == Level::Local;
    ToolSpec {
        name,
        description: format!(
            "{}. {source}",
            operation.about.replace('\n', " ").trim_end_matches('.')
        ),
        effect: if local {
            Effect::LocalWrite
        } else {
            Effect::Read
        },
        read_only: !local,
        destructive: false,
        idempotent: !local,
        open_world: operation.level == Level::Network,
        meta: Map::new(),
        input_schema: Map::from_iter([
            ("type".into(), json!("object")),
            ("properties".into(), json!(operation.arguments)),
            ("required".into(), json!(operation.required)),
            ("additionalProperties".into(), json!(false)),
        ]),
        output_schema: schema::<Output>(SchemaSettings::draft2020_12().for_serialize()),
        reads: &[],
        run: Box::new(move |cx, args| {
            let Value::Object(args) = args else {
                return Err("arguments must be an object".into());
            };
            serde_json::to_value(run(cx, &operation, args)?)
                .map_err(|error| AgentError::Compatibility(error.to_string()))
        }),
    }
}

/// Every tool, in the order `tools/list` shows them.
pub fn tools() -> &'static [ToolSpec] {
    &TOOLS
}

pub(super) fn find(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The side effect decides the hints and `_meta`; a tool adds only whether
/// it overwrites and whether repeating it is safe.
fn entry<T: Tool + 'static>() -> ToolSpec {
    let lms_write = T::EFFECT == Effect::LmsWrite;
    let asks = asks(T::EFFECT);
    ToolSpec {
        name: T::NAME.into(),
        description: T::DESCRIPTION.into(),
        effect: T::EFFECT,
        read_only: T::EFFECT == Effect::Read,
        destructive: T::DESTRUCTIVE || asks,
        idempotent: T::EFFECT == Effect::Read || T::IDEMPOTENT,
        open_world: lms_write || T::OPEN_WORLD,
        meta: if asks {
            Map::from_iter([(REQUIRES_INTERACTION.to_string(), Value::Bool(true))])
        } else {
            Map::new()
        },
        input_schema: input_schema::<T::Args>(),
        output_schema: schema::<T::Output>(SchemaSettings::draft2020_12().for_serialize()),
        reads: T::READS,
        run: Box::new(run::<T>),
    }
}

fn run<T: Tool>(cx: &Context<'_>, args: Value) -> Result<Value, AgentError> {
    let args = serde_json::from_value::<T::Args>(args)
        .map_err(|error| AgentError::InvalidInput(error.to_string()))?;
    serde_json::to_value(T::run(cx, args)?)
        .map_err(|error| AgentError::Compatibility(error.to_string()))
}

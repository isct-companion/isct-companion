//! Every tool's contract in one list: name, description, side effect,
//! argument and answer types, and the changes it reads. The HTTP adapter
//! serves this list as `tools/list`; the JSON Schemas come from the Rust
//! types themselves.
#[cfg(debug_assertions)]
use super::school;
use super::{
    accounts, assignments, content, dto::pick, files, logs, reads, submissions, sync, writes,
};
use super::{runtime, AgentError, Context, ThroughClient};
pub(super) use crate::operations::Level;
use crate::operations::{
    operations,
    schema::{input_schema, schema},
    Operation,
};
use app_rules::workspace::changes::WorkspaceChange;
use app_school::printer::CampusPrinterStatus;
use schemars::{generate::SchemaSettings, JsonSchema};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

/// The `_meta` key that has Claude Code ask the person before every call,
/// even in bypass mode (`approach/mcp-local-server`).
const REQUIRES_INTERACTION: &str = "anthropic/requiresUserInteraction";

pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// Also needs the person's LMS switch.
    pub(super) lms_switch: bool,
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
    const LEVEL: Level;
    /// Whether the client asks the person before every call, whatever its
    /// approval mode.
    const ASKS: bool = matches!(Self::LEVEL, Level::Confirmed);
    /// Changes the school's LMS, which needs the person's switch as well.
    const LMS_SWITCH: bool = false;
    /// What cannot be taken back is destructive by its level.
    const DESTRUCTIVE: bool = matches!(Self::LEVEL, Level::Confirmed);
    /// Reads are idempotent by nature; a write says so itself.
    const IDEMPOTENT: bool = false;
    /// Reaches the school.
    const OPEN_WORLD: bool = matches!(Self::LEVEL, Level::Confirmed);
    /// The changes its answer is computed from, as the shared queries
    /// declare theirs; a tool that reads tables directly loads no view.
    const READS: &'static [WorkspaceChange] = &[];
    type Args: DeserializeOwned + JsonSchema;
    type Output: Serialize + JsonSchema;
    fn run(cx: &Context<'_>, args: Self::Args) -> Result<Self::Output, AgentError>;
}

/// Runs the operation and answers what an agent may see of it.
type RunOffer = fn(&Context<'_>, &Operation, Map<String, Value>) -> Result<Value, AgentError>;

/// An operation of Core's offered as a tool as it is, with its own name,
/// arguments, level and rules (`approach/agent-tool-registry`). Offering one
/// more is one entry of [`OFFERS`].
pub(super) struct Offer {
    /// `domain.action`.
    operation: &'static str,
    /// Where a caller finds what the arguments name.
    source: &'static str,
    destructive: bool,
    idempotent: bool,
    open_world: bool,
    /// An argument that is `false` unless the call gives it, where the
    /// operation's own default is for a person.
    off: Option<&'static str>,
    /// Runs it, and names what of its answer reaches a client.
    run: RunOffer,
    output: fn() -> Map<String, Value>,
}

/// An operation whose answer reaches a client as `Output`, made from its
/// `Fields`: a field neither names stays in the app.
const fn answers<Fields, Output>(operation: &'static str, source: &'static str) -> Offer
where
    Fields: DeserializeOwned + Into<Output>,
    Output: Serialize + JsonSchema,
{
    Offer {
        operation,
        source,
        destructive: false,
        idempotent: true,
        open_world: false,
        off: None,
        run: |cx, operation, args| {
            let answer = runtime()?.block_on(operation.call(cx.core, &ThroughClient, args))?;
            answered::<Output>(&pick::<Fields>(&answer)?.into())
        },
        output: output_schema::<Output>,
    }
}

/// A change that touches nothing the person typed, and the same call again
/// changes nothing.
const fn mark(operation: &'static str, source: &'static str) -> Offer {
    Offer {
        operation,
        source,
        destructive: false,
        idempotent: true,
        open_world: false,
        off: None,
        run: |cx, operation, args| {
            let changed =
                crate::workspace::commit_for_agent(&cx.core.store, operation.intent(args)?)?;
            answered(&Committed { changed })
        },
        output: output_schema::<Committed>,
    }
}

/// A change that replaces or removes what the person entered.
const fn replace(operation: &'static str, source: &'static str) -> Offer {
    Offer {
        destructive: true,
        idempotent: false,
        ..mark(operation, source)
    }
}

const OFFERS: &[Offer] = &[
    answers::<accounts::Accounts, accounts::Accounts>(
        "accounts.status",
        "It also says how the last Connect ended and how far the person got in the app's account form; it never tells a username, password, code or letter. Read it once the person says they finished a step.",
    ),
    answers::<sync::Snapshot, sync::SyncAnswer>("sync.status", ""),
    Offer {
        open_world: true,
        ..answers::<CampusPrinterStatus, CampusPrinterStatus>("campus-printer.status", "")
    },
    Offer {
        open_world: true,
        off: Some("large"),
        ..answers::<files::Opened, files::Opened>(
            "materials.open",
            "`source` is the `url` of an item in `course_content`, of an attachment, or of a file in an earlier answer. If a large download outlasts the call, call again: it goes on, and the file is kept.",
        )
    },
    answers::<Vec<files::Note>, files::Notes>(
        "notes.list",
        "`sectionIds` are lessons' in `course_content`.",
    ),
    answers::<files::Note, files::Note>("notes.read", "`id` is a note's in `notes_list`."),
    Offer {
        destructive: true,
        idempotent: false,
        ..answers::<files::Note, files::Note>(
            "notes.save",
            "`id` is a note's in `notes_list`; read it first, since its whole text is replaced.",
        )
    },
    mark("commit.mark-session", "`key` is an occurrence's in `schedule`."),
    replace(
        "commit.set-class-room",
        "`key` is an occurrence's in `schedule`; one class or every week of it, as `scope` says.",
    ),
    replace(
        "commit.edit-exam",
        "`examKey` is an exam's `key` in `exams`. Send every field that should differ from the published one.",
    ),
    mark(
        "commit.link-exam",
        "`examKey` is an exam's `key` in `exams`, `courseId` a course's `id` in `courses`.",
    ),
    replace("commit.remove-exam", "`examKey` is an exam's `key` in `exams`."),
    mark(
        "commit.record-lesson",
        "`occurrence` is a class's and `sectionId` a lesson's in `course_content`.",
    ),
    replace(
        "commit.remove-lesson-mark",
        "`occurrence` is a class's in `course_content`.",
    ),
    replace(
        "commit.edit-class-days",
        "Use it to add a make-up class. `key` is one of a class's `keys` in `course_content`.",
    ),
    mark(
        "commit.set-assignment-mark",
        "Only the fields given change. The LMS is not touched.",
    ),
    replace(
        "commit.save-course",
        "To change a course, `editing` is its `id` and, as `version`, its `editVersion` in `courses`; leave it out for a new one.",
    ),
    replace(
        "commit.delete-course-batch",
        "Each course is its `id` and, as `version`, its `editVersion` in `courses`; one from the school is left as it is.",
    ),
    mark(
        "commit.set-course-on-timetable",
        "`courseId` is a course's `id` in `courses`.",
    ),
    replace(
        "commit.save-calendar-exception",
        "To change one, `editing` is the `exception` of its day in `academic_year`; leave it out for a new one.",
    ),
    replace(
        "commit.delete-calendar-exception",
        "`exception` is that of its day in `academic_year`.",
    ),
    replace(
        "commit.save-intensive-schedule",
        "To change one, `editing` is the `id` and, as `version`, the `editVersion` of `intensive` in `course`; leave it out for a first one.",
    ),
    Offer {
        destructive: false,
        ..replace("commit.copy-events", "Terms are YYYY-nQ.")
    },
];

static TOOLS: LazyLock<Vec<ToolSpec>> = LazyLock::new(|| {
    let mut tools = vec![
        entry::<reads::Today>(),
        entry::<reads::Schedule>(),
        entry::<reads::Courses>(),
        entry::<reads::Exams>(),
        entry::<reads::Course>(),
        entry::<content::CourseContent>(),
        entry::<content::LectureSearch>(),
        entry::<content::AcademicYear>(),
        entry::<reads::SearchCatalog>(),
        entry::<reads::Registration>(),
        entry::<reads::Grades>(),
        entry::<reads::Gpa>(),
        entry::<reads::Requirements>(),
        entry::<reads::Recommended>(),
        entry::<assignments::Assignment>(),
        entry::<assignments::WorkspaceStatus>(),
        entry::<accounts::AccountsOpen>(),
        entry::<accounts::AccountsResetOtp>(),
        entry::<logs::ApplicationLogs>(),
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
    tools.extend(operations().into_iter().filter_map(|operation| {
        let offer = offer(&operation)?;
        Some(offered(operation, offer))
    }));
    tools
});

pub(super) fn offer(operation: &Operation) -> Option<&'static Offer> {
    let name = operation.name();
    OFFERS.iter().find(|offer| offer.operation == name)
}

#[derive(Serialize, JsonSchema)]
struct Committed {
    /// Whether the call changed anything: false when it was so already.
    changed: bool,
}

fn answered<Output: Serialize>(output: &Output) -> Result<Value, AgentError> {
    serde_json::to_value(output).map_err(|error| AgentError::Compatibility(error.to_string()))
}

fn offered(operation: Operation, offer: &'static Offer) -> ToolSpec {
    // A change goes by its action; anything else would be ambiguous alone.
    let name = match operation.domain {
        "commit" => operation.action.replace('-', "_"),
        _ => operation.name().replace(['.', '-'], "_"),
    };
    let about = operation.about.replace('\n', " ");
    let mut arguments = operation.arguments.clone();
    if let Some(argument) = offer.off.and_then(|off| arguments.get_mut(off)) {
        argument["default"] = json!(false);
    }
    let confirmed = operation.level == Level::Confirmed;
    ToolSpec {
        name,
        description: format!("{}. {}", about.trim_end_matches('.'), offer.source)
            .trim_end()
            .into(),
        lms_switch: false,
        read_only: reads_only(operation.level),
        destructive: offer.destructive || confirmed,
        idempotent: offer.idempotent,
        open_world: offer.open_world || confirmed,
        meta: meta(confirmed),
        input_schema: Map::from_iter([
            ("type".into(), json!("object")),
            ("properties".into(), json!(arguments)),
            ("required".into(), json!(operation.required)),
            ("additionalProperties".into(), json!(false)),
        ]),
        output_schema: (offer.output)(),
        reads: &[],
        run: Box::new(move |cx, args| {
            let Value::Object(mut args) = args else {
                return Err("arguments must be an object".into());
            };
            if let Some(off) = offer.off {
                args.entry(off).or_insert(json!(false));
            }
            (offer.run)(cx, &operation, args)
        }),
    }
}

/// Reading what this device lacks from the school changes nothing either.
const fn reads_only(level: Level) -> bool {
    matches!(level, Level::Read | Level::Network)
}

fn meta(asks: bool) -> Map<String, Value> {
    asks.then(|| (REQUIRES_INTERACTION.to_string(), Value::Bool(true)))
        .into_iter()
        .collect()
}

/// Every tool, in the order `tools/list` shows them.
pub fn tools() -> &'static [ToolSpec] {
    &TOOLS
}

pub(super) fn find(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The level decides the hints and `_meta`, unless a tool says otherwise.
fn entry<T: Tool + 'static>() -> ToolSpec {
    let read_only = reads_only(T::LEVEL);
    ToolSpec {
        name: T::NAME.into(),
        description: T::DESCRIPTION.into(),
        lms_switch: T::LMS_SWITCH,
        read_only,
        destructive: T::DESTRUCTIVE,
        idempotent: read_only || T::IDEMPOTENT,
        open_world: T::OPEN_WORLD,
        meta: meta(T::ASKS),
        input_schema: input_schema::<T::Args>(),
        output_schema: output_schema::<T::Output>(),
        reads: T::READS,
        run: Box::new(run::<T>),
    }
}

fn output_schema<Output: JsonSchema>() -> Map<String, Value> {
    schema::<Output>(SchemaSettings::draft2020_12().for_serialize())
}

fn run<T: Tool>(cx: &Context<'_>, args: Value) -> Result<Value, AgentError> {
    let args = serde_json::from_value::<T::Args>(args)
        .map_err(|error| AgentError::InvalidInput(error.to_string()))?;
    answered(&T::run(cx, args)?)
}

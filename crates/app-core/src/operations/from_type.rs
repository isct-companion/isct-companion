//! Operations made from the type of their arguments: its fields, which of them
//! are required and what each one is for come from its schema.
use super::{answer, parse, schema::input_schema, Level, Operation, Person, Runs};
use crate::{course_files::CourseFiles, Core};
use app_rules::error::CoreFailure;
use futures_util::future::{BoxFuture, FutureExt};
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::future::Future;

type Work<T, R> = for<'a> fn(&'a Core, &'a dyn Person, T) -> BoxFuture<'a, Result<R, CoreFailure>>;

/// One operation per variant of a type tagged by `kind`.
pub(super) fn variants<T, R>(domain: &'static str, level: Level, run: Work<T, R>) -> Vec<Operation>
where
    T: DeserializeOwned + JsonSchema + 'static,
    R: Serialize + 'static,
{
    let Some(Value::Array(variants)) = input_schema::<T>().remove("oneOf") else {
        return Vec::new();
    };
    variants
        .iter()
        .filter_map(|variant| {
            let mut operation = described(domain, level, variant, runs_on_core(run));
            let kind = operation.arguments.remove("kind")?;
            let kind = kind.get("const")?.as_str()?.to_owned();
            operation.required.retain(|name| name != "kind");
            operation.action = kebab(&kind);
            operation.kind = Some(kind);
            Some(operation)
        })
        .collect()
}

/// An operation that takes all of Core.
pub(super) fn on_core<T, R>(
    domain: &'static str,
    action: &str,
    about: &str,
    level: Level,
    run: Work<T, R>,
) -> Operation
where
    T: DeserializeOwned + JsonSchema + 'static,
    R: Serialize + 'static,
{
    Operation {
        action: action.into(),
        about: about.into(),
        ..described(domain, level, &Value::Object(input_schema::<T>()), runs_on_core(run))
    }
}

fn runs_on_core<T, R>(run: Work<T, R>) -> Runs
where
    T: DeserializeOwned + 'static,
    R: Serialize + 'static,
{
    Runs::OnCore(Box::new(move |core, person, arguments| {
        let work = parse(arguments).map(|arguments| run(core, person, arguments));
        async move { answer(&work?.await?) }.boxed()
    }))
}

/// An operation that needs the course folder alone.
pub(super) fn in_folder<T, R, F>(
    domain: &'static str,
    action: &str,
    about: &str,
    level: Level,
    run: fn(CourseFiles, T) -> F,
) -> Operation
where
    T: DeserializeOwned + JsonSchema + Send + 'static,
    R: Serialize,
    F: Future<Output = Result<R, CoreFailure>> + Send + 'static,
{
    let runs = Runs::InFolder(Box::new(move |files, arguments| {
        let work = parse(arguments).map(|arguments| run(files, arguments));
        async move { answer(&work?.await?) }.boxed()
    }));
    Operation {
        action: action.into(),
        about: about.into(),
        ..described(domain, level, &Value::Object(input_schema::<T>()), runs)
    }
}

fn described(domain: &'static str, level: Level, schema: &Value, run: Runs) -> Operation {
    let names = |key: &str| {
        schema
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    Operation {
        domain,
        action: String::new(),
        about: schema
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into(),
        level,
        arguments: schema
            .get("properties")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
        required: names("required")
            .filter_map(Value::as_str)
            .filter(|name| *name != "now")
            .map(str::to_owned)
            .collect(),
        kind: None,
        run,
    }
}

/// `courseId` and `school-caches` alike as `course-id`, `school-caches`.
pub fn kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for letter in name.chars() {
        if letter.is_ascii_uppercase() {
            out.push('-');
        }
        out.push(match letter {
            '_' => '-',
            letter => letter.to_ascii_lowercase(),
        });
    }
    out
}

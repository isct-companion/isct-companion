//! The JSON Schemas of what operations and tools take and answer.
use schemars::{generate::SchemaSettings, JsonSchema};
use serde_json::{Map, Value};

pub(crate) fn input_schema<T: JsonSchema>() -> Map<String, Value> {
    schema::<T>(SchemaSettings::draft2020_12().for_deserialize())
}

/// A self-contained schema: subschemas inlined, since not every MCP client
/// resolves `$ref`.
pub(crate) fn schema<T: JsonSchema>(settings: SchemaSettings) -> Map<String, Value> {
    let generator = settings
        .with(|settings| {
            settings.inline_subschemas = true;
            settings.meta_schema = None;
        })
        .into_generator();
    match Value::from(generator.into_root_schema_for::<T>()) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

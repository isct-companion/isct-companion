//! Project the existing serde contract into foreign records without duplicating schemas.
//! Core remains independent of UniFFI. Only ABI representation changes live here.
use quote::{quote, ToTokens};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use syn::{visit_mut::VisitMut, Attribute, GenericArgument, Item, PathArguments, Type};

fn attrs(attrs: &mut Vec<Attribute>) {
    attrs.retain(|a| {
        a.path().is_ident("serde")
            || a.path().is_ident("doc")
            || a.path().is_ident("default")
            || a.path().is_ident("allow")
    });
    // Defaults affect deserializing the transport, not domain validation. Generated
    // records receive complete fields from UniFFI, so callers must supply domain
    // defaults explicitly; this does not preserve Core's custom serde defaults.
    for attr in attrs.iter_mut() {
        if attr.path().is_ident("serde") {
            let text = attr.to_token_stream().to_string();
            if text.contains("default_") {
                *attr = syn::parse_quote!(#[serde(default)]);
            }
        }
    }
}
/// `#[serde(skip)]`, which leaves a field out of the serde text both ways.
fn serde_skip(attr: &Attribute) -> bool {
    let mut skip = false;
    if attr.path().is_ident("serde") {
        let _ = attr.parse_nested_meta(|meta| {
            skip |= meta.path.is_ident("skip");
            Ok(())
        });
    }
    skip
}

/// Stored records a read model carries as they are. The shells take them as
/// JSON, as they do the contract types.
const STORED: [&str; 6] = [
    "AcademicProfile",
    "CalendarState",
    "OfficialDay",
    "OwnDay",
    "Shown",
    "SubscriptionViews",
];
fn is_stored(ident: &syn::Ident) -> bool {
    STORED.iter().any(|name| ident == name)
}

struct ForeignTypes;
impl VisitMut for ForeignTypes {
    fn visit_attribute_mut(&mut self, _: &mut Attribute) {}
    fn visit_type_mut(&mut self, ty: &mut Type) {
        match ty {
            Type::Array(array) => {
                let mut item = *array.elem.clone();
                self.visit_type_mut(&mut item);
                *ty = syn::parse_quote!(Vec<#item>);
            }
            Type::Reference(_) => *ty = syn::parse_quote!(String),
            Type::Tuple(_) => *ty = syn::parse_quote!(JsonValue),
            Type::Path(path) if path.path.is_ident("Value") => *ty = syn::parse_quote!(JsonValue),
            Type::Path(path)
                if path
                    .path
                    .segments
                    .last()
                    .is_some_and(|part| is_stored(&part.ident)) =>
            {
                *ty = syn::parse_quote!(JsonValue)
            }
            Type::Path(path)
                if path.path.segments.len() == 2
                    && path.path.segments[0].ident == "serde_json"
                    && path.path.segments[1].ident == "Value" =>
            {
                *ty = syn::parse_quote!(JsonValue)
            }
            // Timestamps cross as their RFC 3339 serde text; UniFFI has no chrono type.
            Type::Path(path)
                if path
                    .path
                    .segments
                    .last()
                    .is_some_and(|part| part.ident == "DateTime") =>
            {
                *ty = syn::parse_quote!(String)
            }
            // Persisted document inputs keep their existing SDK JSON representation.
            // Core validates them against its typed serde contracts on entry.
            Type::Path(path)
                if path
                    .path
                    .segments
                    .first()
                    .is_some_and(|part| part.ident == "crate")
                    && path
                        .path
                        .segments
                        .iter()
                        .any(|part| part.ident == "contracts") =>
            {
                *ty = syn::parse_quote!(JsonValue);
            }
            // Core shares large values behind `Arc`; serde writes the value itself.
            Type::Path(path)
                if path
                    .path
                    .segments
                    .last()
                    .is_some_and(|part| part.ident == "Arc") =>
            {
                if let Some(PathArguments::AngleBracketed(arguments)) =
                    path.path.segments.last().map(|part| &part.arguments)
                {
                    if let Some(GenericArgument::Type(inner)) = arguments.args.first() {
                        *ty = inner.clone();
                        self.visit_type_mut(ty);
                    }
                }
            }
            Type::Path(path) if path.path.is_ident("usize") => *ty = syn::parse_quote!(u64),
            Type::Path(path) if path.path.is_ident("Task") => *ty = syn::parse_quote!(CloudTask),
            Type::Path(path) => {
                for segment in &mut path.path.segments {
                    if segment.ident == "BTreeMap" {
                        segment.ident = syn::parse_quote!(HashMap);
                    }
                }
                syn::visit_mut::visit_type_mut(self, ty);
            }
            _ => syn::visit_mut::visit_type_mut(self, ty),
        }
    }
}
/// Sync names that would shadow platform types in the foreign shells
/// (SwiftUI `View`/`Label`, Apple's `Network` module, `android.net.Network`).
/// Only the Rust identifier changes; serde field and variant names, and so the
/// JSON projection, stay the same.
const SYNC_RENAMES: [(&str, &str); 5] = [
    ("View", "SyncView"),
    ("Label", "SyncLabel"),
    ("Network", "SyncNetwork"),
    ("Scope", "SyncScope"),
    ("Priority", "SyncPriority"),
];
fn sync_name(ident: &syn::Ident) -> Option<syn::Ident> {
    SYNC_RENAMES
        .iter()
        .find(|(from, _)| ident == from)
        .map(|(_, to)| syn::Ident::new(to, ident.span()))
}
/// Where the sync's wire types are, whose names get the prefix.
const SYNC_FILES: [&str; 6] = [
    "../../app-school/src/session/reach.rs",
    "../../app-jobs/src/engine/mod.rs",
    "../../app-jobs/src/engine/wake.rs",
    "../../app-jobs/src/school/intents.rs",
    "../../app-jobs/src/school/holds.rs",
    "../../app-jobs/src/status/mod.rs",
];
struct SyncRenames;
impl VisitMut for SyncRenames {
    fn visit_attribute_mut(&mut self, _: &mut Attribute) {}
    fn visit_type_path_mut(&mut self, path: &mut syn::TypePath) {
        for segment in &mut path.path.segments {
            if let Some(name) = sync_name(&segment.ident) {
                segment.ident = name;
            }
        }
        syn::visit_mut::visit_type_path_mut(self, path);
    }
}
/// The web view port, generic over the site its views belong to. The shells
/// see it at the school's sites, under the names `app_school::browser` gives it.
const WEB_VIEW_PORT: &str = "../../app-infra/src/web_view/port.rs";
struct SchoolWebView;
impl VisitMut for SchoolWebView {
    fn visit_attribute_mut(&mut self, _: &mut Attribute) {}
    fn visit_generics_mut(&mut self, generics: &mut syn::Generics) {
        *generics = syn::Generics::default();
    }
    fn visit_path_segment_mut(&mut self, segment: &mut syn::PathSegment) {
        let at_site: PathArguments = PathArguments::AngleBracketed(syn::parse_quote!(<S>));
        if segment.arguments == at_site {
            segment.arguments = PathArguments::None;
        }
        syn::visit_mut::visit_path_segment_mut(self, segment);
    }
    fn visit_ident_mut(&mut self, ident: &mut syn::Ident) {
        let name = match ident.to_string().as_str() {
            "S" => "SchoolSite",
            "Surface" => "SchoolWebSurface",
            "FailedLoad" => "SchoolWebFailure",
            _ => return,
        };
        *ident = syn::Ident::new(name, ident.span());
    }
}
fn read_items(path: &Path) -> Result<Vec<Item>, Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed={}", path.display());
    Ok(syn::parse_file(&fs::read_to_string(path)?)?.items)
}

/// The stable codes of Core's `codes!` table, as the foreign enum of the same
/// type: a code added there reaches the shells with no second list.
fn error_codes(path: &Path) -> Result<proc_macro2::TokenStream, Box<dyn std::error::Error>> {
    let table = read_items(path)?
        .into_iter()
        .find_map(|item| match item {
            Item::Macro(item) if item.mac.path.is_ident("codes") => Some(item.mac.tokens),
            _ => None,
        })
        .ok_or("error.rs has no `codes!` table")?;
    let variants = table.into_iter().filter_map(|token| match token {
        proc_macro2::TokenTree::Ident(variant) => Some(variant),
        _ => None,
    });
    Ok(quote! {
        pub use app_core::error::ErrorCode;
        #[uniffi::remote(Enum)]
        pub enum ErrorCode { #(#variants,)* }
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let core = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../app-core/src");
    let files = [
        "workspace/mod.rs",
        "exam_share/model.rs",
        "../../app-rules/src/workspace/changes.rs",
        "../../app-rules/src/announcements/mod.rs",
        "../../app-rules/src/workspace/study_profile.rs",
        "../../app-rules/src/views/query.rs",
        "../../app-rules/src/views/overview.rs",
        "../../app-rules/src/schedule/course_scope.rs",
        "../../app-rules/src/workspace/records.rs",
        "../../app-rules/src/workspace/session_mark.rs",
        "../../app-rules/src/workspace/periods.rs",
        "../../app-rules/src/workspace/checks.rs",
        "../../app-rules/src/workspace/class_groups.rs",
        "../../app-rules/src/workspace/notifications.rs",
        "../../app-rules/src/schedule/axis.rs",
        "../../app-rules/src/views/course_detail.rs",
        "../../app-rules/src/views/preferences.rs",
        "../../app-rules/src/views/course_content.rs",
        "../../app-rules/src/schedule/lesson_plan.rs",
        "../../app-rules/src/views/lms_html.rs",
        "../../app-rules/src/views/exam_courses.rs",
        "../../app-rules/src/schedule/exams/view.rs",
        "../../app-rules/src/schedule/exams/link.rs",
        "../../app-rules/src/views/search.rs",
        "../../app-rules/src/views/event_form.rs",
        "../../app-rules/src/schedule/class_room.rs",
        "../../app-rules/src/views/lecture_list.rs",
        "../../app-rules/src/schedule/calendar.rs",
        "../../app-rules/src/schedule/occurrence/mod.rs",
        "../../app-rules/src/schedule/alternation.rs",
        "../../app-rules/src/schedule/tasks.rs",
        "../../app-rules/src/views/assignment_board.rs",
        "../../app-rules/src/views/today.rs",
        "../../app-rules/src/views/today_agenda.rs",
        "../../app-rules/src/views/timetable.rs",
        "../../app-rules/src/schedule/reminders/mod.rs",
        "../../app-rules/src/schedule/reminders/delivery.rs",
        "../../app-rules/src/views/ics.rs",
        "../../app-rules/src/finder/mod.rs",
        "../../app-rules/src/finder/contracts.rs",
        "../../app-school/src/session/auth/mod.rs",
        "saved_secrets.rs",
        "../../app-jobs/src/events.rs",
        "../../app-jobs/src/school/kyomu.rs",
        "../../app-school/src/session/mod.rs",
        "../../app-school/src/session/reach.rs",
        "../../app-school/src/browser/mod.rs",
        "../../app-rules/src/school/styles.rs",
        WEB_VIEW_PORT,
        "../../app-school/src/browser/otp_types.rs",
        "../../app-rules/src/school/site.rs",
        "../../app-jobs/src/cloud/state.rs",
        "../../app-jobs/src/cloud/credentials.rs",
        "../../app-local/src/store/restore_preview.rs",
        "../../app-jobs/src/engine/mod.rs",
        "../../app-jobs/src/engine/wake.rs",
        "../../app-jobs/src/school/intents.rs",
        "../../app-jobs/src/school/holds.rs",
        "../../app-jobs/src/status/mod.rs",
        "reset.rs",
        "../../app-jobs/src/public/updates/model.rs",
        "course_files/materials.rs",
        "../../app-rules/src/files/viewer.rs",
        "../../app-local/src/files/storage.rs",
        "../../app-rules/src/school/lms.rs",
    ];
    // Serde predicates keep Core's map name after ForeignTypes projects the field to HashMap.
    let mut output = quote! {
        use crate::json::JsonValue;
        use serde::{Serialize, Deserialize};
        use std::collections::{HashMap, HashMap as BTreeMap};
        use crate::error::CoreFailure;
    };
    output.extend(error_codes(&core.join("../../app-rules/src/error.rs"))?);
    // The map's read models exist only in builds that have the map.
    let campus_map = env::var_os("CARGO_FEATURE_CAMPUS_MAP").map(|_| "campus_map/mod.rs");
    for name in files.into_iter().chain(campus_map) {
        let path = core.join(name);
        let mut items = Vec::new();
        for item in read_items(&path)? {
            if let Item::Mod(module) = &item {
                // Insert the selected child where its declarations were in the parent.
                let child = module.ident.to_string();
                if matches!(
                    (name, child.as_str()),
                    ("../../app-rules/src/schedule/occurrence/mod.rs", "contracts" | "planning")
                        | ("../../app-rules/src/finder/mod.rs", "catalog" | "clash" | "conditions")
                        | (
                            "../../app-school/src/session/auth/mod.rs",
                            "credentials" | "matrix" | "status" | "totp"
                        )
                        | ("../../app-school/src/session/mod.rs", "presentation" | "snapshot")
                ) {
                    items.extend(read_items(&path.with_file_name(format!("{child}.rs")))?);
                    continue;
                }
            }
            items.push(item);
        }
        for mut item in items {
            if name == WEB_VIEW_PORT {
                SchoolWebView.visit_item_mut(&mut item);
            }
            match item {
                Item::Struct(mut item)
                    if matches!(item.fields, syn::Fields::Named(_))
                        && !is_stored(&item.ident)
                        && matches!(item.vis, syn::Visibility::Public(_))
                        && item.attrs.iter().any(|a| {
                            a.path().is_ident("derive")
                                && a.to_token_stream().to_string().contains("Serialize")
                                || a.path().is_ident("derive")
                                    && a.to_token_stream().to_string().contains("Deserialize")
                        }) =>
                {
                    if name == "../../app-rules/src/finder/contracts.rs"
                        && item.ident != "FinderRowView"
                    {
                        continue;
                    }
                    if name == "../../app-rules/src/school/lms.rs" && item.ident != "ResolvedFile" {
                        continue;
                    }
                    // Service handles and private implementation state never enter metadata.
                    let default = item.attrs.iter().any(|a| {
                        a.path().is_ident("derive")
                            && a.to_token_stream().to_string().contains("Default")
                    });
                    attrs(&mut item.attrs);
                    item.attrs.insert(0, syn::parse_quote!(#[derive(Clone, Debug, Serialize, Deserialize, uniffi::Record)]));
                    if default {
                        item.attrs.insert(0, syn::parse_quote!(#[derive(Default)]));
                    }
                    if item.ident == "Task" {
                        item.ident = syn::parse_quote!(CloudTask);
                    }
                    if SYNC_FILES.contains(&name) {
                        if let Some(renamed) = sync_name(&item.ident) {
                            item.ident = renamed;
                        }
                        SyncRenames.visit_item_struct_mut(&mut item);
                    }
                    // A field serde skips stays in Core: records cross as serde text.
                    if let syn::Fields::Named(fields) = &mut item.fields {
                        fields.named = std::mem::take(&mut fields.named)
                            .into_iter()
                            .filter(|field| !field.attrs.iter().any(serde_skip))
                            .collect();
                    }
                    for field in &mut item.fields {
                        attrs(&mut field.attrs);
                        ForeignTypes.visit_type_mut(&mut field.ty);
                    }
                    output.extend(quote!(#item));
                }
                Item::Enum(mut item)
                    if matches!(item.vis, syn::Visibility::Public(_))
                        && !is_stored(&item.ident)
                        && item.attrs.iter().any(|a| {
                            a.path().is_ident("derive")
                                && a.to_token_stream().to_string().contains("Serialize")
                                || a.path().is_ident("derive")
                                    && a.to_token_stream().to_string().contains("Deserialize")
                        }) =>
                {
                    let default = item.attrs.iter().any(|a| {
                        a.path().is_ident("derive")
                            && a.to_token_stream().to_string().contains("Default")
                    });
                    if name == "../../app-rules/src/finder/contracts.rs"
                        && item.ident != "Suggestion"
                    {
                        continue;
                    }
                    if name == "../../app-rules/src/school/lms.rs" {
                        continue;
                    }
                    if SYNC_FILES.contains(&name) {
                        if let Some(renamed) = sync_name(&item.ident) {
                            item.ident = renamed;
                        }
                        SyncRenames.visit_item_enum_mut(&mut item);
                    }
                    attrs(&mut item.attrs);
                    item.attrs.insert(0, syn::parse_quote!(#[derive(Clone, Debug, Serialize, Deserialize, uniffi::Enum)]));
                    if default {
                        item.attrs.insert(0, syn::parse_quote!(#[derive(Default)]));
                    }
                    for variant in &mut item.variants {
                        attrs(&mut variant.attrs);
                        for field in &mut variant.fields {
                            attrs(&mut field.attrs);
                            ForeignTypes.visit_type_mut(&mut field.ty);
                        }
                    }
                    output.extend(quote!(#item));
                }
                _ => {}
            }
        }
    }
    output.extend(quote!(
        fn false_value(value: &bool) -> bool {
            !*value
        }
    ));
    fs::write(PathBuf::from(env::var("OUT_DIR")?).join("contracts.rs"), output.to_string())?;
    Ok(())
}

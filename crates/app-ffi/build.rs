//! Project the existing serde contract into foreign records without duplicating schemas.
//! Core remains independent of UniFFI. Only ABI representation changes live here.
use proc_macro2::TokenStream;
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

fn ends_with(path: &syn::Path, name: &str) -> bool {
    path.segments.last().is_some_and(|part| part.ident == name)
}

/// Whether a value of the type at `path` crosses as JSON.
fn is_json(path: &syn::Path) -> bool {
    let parts = &path.segments;
    let is_value = path.is_ident("Value")
        || (parts.len() == 2 && parts[0].ident == "serde_json" && parts[1].ident == "Value");
    // Persisted document inputs keep their existing SDK JSON representation.
    // Core validates them against its typed serde contracts on entry.
    let is_contract = parts.first().is_some_and(|part| part.ident == "crate")
        && parts.iter().any(|part| part.ident == "contracts");
    is_value || is_contract || parts.last().is_some_and(|part| is_stored(&part.ident))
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
            Type::Path(path) if is_json(&path.path) => *ty = syn::parse_quote!(JsonValue),
            // Timestamps cross as their RFC 3339 serde text; UniFFI has no chrono type.
            Type::Path(path) if ends_with(&path.path, "DateTime") => {
                *ty = syn::parse_quote!(String)
            }
            // Core shares large values behind `Arc`; serde writes the value itself.
            Type::Path(path) if ends_with(&path.path, "Arc") => {
                if let Some(inner) = first_argument(&path.path) {
                    *ty = inner;
                    self.visit_type_mut(ty);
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

/// `T` of `Arc<T>`.
fn first_argument(path: &syn::Path) -> Option<Type> {
    let PathArguments::AngleBracketed(arguments) = &path.segments.last()?.arguments else {
        return None;
    };
    match arguments.args.first()? {
        GenericArgument::Type(inner) => Some(inner.clone()),
        _ => None,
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
fn error_codes(path: &Path) -> Result<TokenStream, Box<dyn std::error::Error>> {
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

/// Whether an item is part of the serde contract: public, and not carried as
/// JSON. Service handles and private implementation state never enter metadata.
fn is_wire_type(vis: &syn::Visibility, ident: &syn::Ident, attributes: &[Attribute]) -> bool {
    matches!(vis, syn::Visibility::Public(_))
        && !is_stored(ident)
        && (derives(attributes, "Serialize") || derives(attributes, "Deserialize"))
}

fn derives(attributes: &[Attribute], name: &str) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("derive")
            && attribute.to_token_stream().to_string().contains(name)
    })
}

/// A file that gives the shells only some of its types.
fn is_left_out(file: &str, ident: &syn::Ident) -> bool {
    let taken: &[&str] = match file {
        "../../app-rules/src/finder/contracts.rs" => &["FinderRowView", "Suggestion"],
        "../../app-rules/src/school/departments.rs" => &["DepartmentView"],
        "../../app-rules/src/school/lms.rs" => &["ResolvedFile"],
        _ => return false,
    };
    !taken.iter().any(|name| ident == name)
}

/// The foreign form of one declaration in `file`; `None` for what stays in Core.
fn foreign_item(file: &str, mut item: Item) -> Option<TokenStream> {
    if file == WEB_VIEW_PORT {
        SchoolWebView.visit_item_mut(&mut item);
    }
    match item {
        Item::Struct(item)
            if matches!(item.fields, syn::Fields::Named(_))
                && is_wire_type(&item.vis, &item.ident, &item.attrs)
                && !is_left_out(file, &item.ident) =>
        {
            Some(foreign_record(file, item))
        }
        Item::Enum(item)
            if is_wire_type(&item.vis, &item.ident, &item.attrs)
                && !is_left_out(file, &item.ident) =>
        {
            Some(foreign_enum(file, item))
        }
        _ => None,
    }
}

fn foreign_record(file: &str, mut item: syn::ItemStruct) -> TokenStream {
    foreign_attributes(&mut item.attrs, syn::parse_quote!(uniffi::Record));
    if item.ident == "Task" {
        item.ident = syn::parse_quote!(CloudTask);
    }
    if SYNC_FILES.contains(&file) {
        rename_sync(&mut item.ident);
        SyncRenames.visit_item_struct_mut(&mut item);
    }
    // A field serde skips stays in Core: records cross as serde text.
    if let syn::Fields::Named(fields) = &mut item.fields {
        fields.named = std::mem::take(&mut fields.named)
            .into_iter()
            .filter(|field| !field.attrs.iter().any(serde_skip))
            .collect();
    }
    foreign_fields(&mut item.fields);
    quote!(#item)
}

fn foreign_enum(file: &str, mut item: syn::ItemEnum) -> TokenStream {
    if SYNC_FILES.contains(&file) {
        rename_sync(&mut item.ident);
        SyncRenames.visit_item_enum_mut(&mut item);
    }
    foreign_attributes(&mut item.attrs, syn::parse_quote!(uniffi::Enum));
    for variant in &mut item.variants {
        attrs(&mut variant.attrs);
        foreign_fields(&mut variant.fields);
    }
    quote!(#item)
}

/// Replaces an item's derives with the foreign ones, `kind` among them.
fn foreign_attributes(attributes: &mut Vec<Attribute>, kind: syn::Path) {
    let has_default = derives(attributes, "Default");
    attrs(attributes);
    attributes.insert(0, syn::parse_quote!(#[derive(Clone, Debug, Serialize, Deserialize, #kind)]));
    if has_default {
        attributes.insert(0, syn::parse_quote!(#[derive(Default)]));
    }
}

fn foreign_fields(fields: &mut syn::Fields) {
    for field in fields {
        attrs(&mut field.attrs);
        ForeignTypes.visit_type_mut(&mut field.ty);
    }
}

fn rename_sync(ident: &mut syn::Ident) {
    if let Some(renamed) = sync_name(ident) {
        *ident = renamed;
    }
}

/// The files of Core's contract, beside `app-core/src`.
const FILES: [&str; 69] = [
    "events.rs",
    "workspace/mod.rs",
    "workspace/drafts.rs",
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
    "../../app-local/src/store/changes.rs",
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
    "../../app-rules/src/school/departments.rs",
    "../../app-rules/src/school/lms.rs",
];

/// Files whose child modules hold part of the contract: a child's declarations
/// take the place of its `mod` line.
const CHILDREN: [(&str, &[&str]); 4] = [
    ("../../app-rules/src/schedule/occurrence/mod.rs", &["contracts", "planning"]),
    ("../../app-rules/src/finder/mod.rs", &["clash", "conditions"]),
    (
        "../../app-school/src/session/auth/mod.rs",
        &["credentials", "matrix", "status", "totp"],
    ),
    ("../../app-school/src/session/mod.rs", &["presentation", "snapshot"]),
];

/// What `file` and its [`CHILDREN`] declare, in order.
fn declarations(core: &Path, file: &str) -> Result<Vec<Item>, Box<dyn std::error::Error>> {
    let path = core.join(file);
    let children = CHILDREN
        .iter()
        .find(|(parent, _)| *parent == file)
        .map_or(&[][..], |(_, children)| *children);
    let mut items = Vec::new();
    for item in read_items(&path)? {
        match &item {
            Item::Mod(module) if children.iter().any(|child| module.ident == child) => {
                let child = path.with_file_name(format!("{}.rs", module.ident));
                items.extend(read_items(&child)?);
            }
            _ => items.push(item),
        }
    }
    Ok(items)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let core = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../app-core/src");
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
    for file in FILES.into_iter().chain(campus_map) {
        let items = declarations(&core, file)?.into_iter();
        output.extend(items.filter_map(|item| foreign_item(file, item)));
    }

    output.extend(quote!(
        fn false_value(value: &bool) -> bool {
            !*value
        }
    ));
    fs::write(PathBuf::from(env::var("OUT_DIR")?).join("contracts.rs"), output.to_string())?;
    Ok(())
}

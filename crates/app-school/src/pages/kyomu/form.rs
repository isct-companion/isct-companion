//! The form post that switches a 教務Web session to English: the English
//! site instance is set up with it (`session`), so the Japanese
//! session never changes language.

use super::html::{closest, disabled, is, select, text_content};
use scraper::{ElementRef, Html};

/// The header link that switches a session's language to English for
/// every later page.
pub(crate) const TO_ENGLISH: &str = "ctl00$ToEnglish";

/// The form post that runs the page's `target` postback (a LinkButton's
/// `__doPostBack` or `WebForm_DoPostBackWithOptions`, or a submit input named
/// `target`), or `None` when the page offers no such control.
pub(crate) fn language_postback(html: &str, target: &str) -> Option<Vec<(String, String)>> {
    let document = Html::parse_document(html);
    let id = target.replace('$', "_");
    let control = select(document.root_element(), "a[href], input[name]")
        .into_iter()
        .find(|element| {
            element.attr("name") == Some(target)
                || element.attr("id") == Some(id.as_str())
                || element.attr("href").is_some_and(|href| {
                    href.contains(&format!("'{target}'")) || href.contains(&format!("\"{target}\""))
                })
        })?;
    let form = closest(control, |element| is(element, "form"))?;
    let mut fields = form_data(&form_controls(form));
    if is(control, "input") {
        set_field(&mut fields, "__EVENTTARGET", "");
        fields.push((target.into(), control.attr("value").unwrap_or("").into()));
    } else {
        set_field(&mut fields, "__EVENTTARGET", target);
    }
    set_field(&mut fields, "__EVENTARGUMENT", "");
    Some(fields)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ControlTag {
    Input,
    Select,
    Textarea,
    Button,
}

/// One form-associated element as the browser sees it when it builds the
/// form data set.
#[derive(Clone, Debug)]
struct FormControl {
    tag: ControlTag,
    /// Lowercased `type` of an input.
    kind: String,
    name: String,
    value: Option<String>,
    checked: bool,
    disabled: bool,
    multiple: bool,
    /// A `multiple` or `size > 1` select, which has no default choice.
    list_box: bool,
    options: Vec<SelectOption>,
}

#[derive(Clone, Debug)]
struct SelectOption {
    value: String,
    selected: bool,
    disabled: bool,
}

fn select_options(element: ElementRef<'_>) -> Vec<SelectOption> {
    let mut options = Vec::new();
    for child in element.child_elements() {
        let (group_disabled, items) = if is(child, "optgroup") {
            (
                child.attr("disabled").is_some(),
                child
                    .child_elements()
                    .filter(|item| is(*item, "option"))
                    .collect(),
            )
        } else if is(child, "option") {
            (false, vec![child])
        } else {
            (false, Vec::new())
        };
        for item in items {
            let text = text_content(item);
            options.push(SelectOption {
                // `option.value` falls back to its text with ASCII whitespace
                // stripped and collapsed.
                value: item.attr("value").map_or_else(
                    || text.split_ascii_whitespace().collect::<Vec<_>>().join(" "),
                    str::to_string,
                ),
                selected: item.attr("selected").is_some(),
                disabled: group_disabled || item.attr("disabled").is_some(),
            });
        }
    }
    options
}

fn list_box(element: ElementRef<'_>) -> bool {
    element.attr("multiple").is_some()
        || element
            .attr("size")
            .and_then(|size| size.trim().parse::<u32>().ok())
            .is_some_and(|size| size > 1)
}

/// The options a select submits. A multiple select submits every selected
/// option; a single select only its last `selected` one, as the parser keeps
/// it, and a drop-down with none selected its first enabled option.
fn chosen_options(options: &[SelectOption], multiple: bool, list_box: bool) -> Vec<&SelectOption> {
    let selected: Vec<&SelectOption> = options.iter().filter(|option| option.selected).collect();
    if multiple {
        return selected;
    }
    match selected.last() {
        Some(option) => vec![*option],
        None if !list_box => options
            .iter()
            .find(|option| !option.disabled)
            .into_iter()
            .collect(),
        None => Vec::new(),
    }
}

/// The controls of `form`, in tree order.
fn form_controls(form: ElementRef<'_>) -> Vec<FormControl> {
    form.descendent_elements()
        .filter_map(|element| {
            let tag = match element.value().name() {
                "input" => ControlTag::Input,
                "select" => ControlTag::Select,
                "textarea" => ControlTag::Textarea,
                "button" => ControlTag::Button,
                _ => return None,
            };
            Some(FormControl {
                kind: match tag {
                    ControlTag::Input => {
                        element.attr("type").unwrap_or("text").to_ascii_lowercase()
                    }
                    _ => String::new(),
                },
                name: element.attr("name").unwrap_or("").into(),
                value: if tag == ControlTag::Textarea {
                    Some(text_content(element))
                } else {
                    element.attr("value").map(str::to_string)
                },
                checked: element.attr("checked").is_some(),
                disabled: disabled(element),
                multiple: element.attr("multiple").is_some(),
                list_box: tag == ControlTag::Select && list_box(element),
                options: if tag == ControlTag::Select {
                    select_options(element)
                } else {
                    Vec::new()
                },
                tag,
            })
        })
        .collect()
}

/// The form data set `new FormData(form)` builds without a submitter:
/// enabled, named controls; checked boxes and radios; chosen options; no
/// buttons, submit or image inputs, and no files.
fn form_data(controls: &[FormControl]) -> Vec<(String, String)> {
    // Checking a radio unchecks the others of its group, so only the last
    // checked radio of a name is submitted.
    let mut last_radio = std::collections::HashMap::new();
    for (index, control) in controls.iter().enumerate() {
        if control.tag == ControlTag::Input && control.kind == "radio" && control.checked {
            last_radio.insert(control.name.as_str(), index);
        }
    }
    let mut fields = Vec::new();
    for (index, control) in controls.iter().enumerate() {
        if control.disabled || control.name.is_empty() {
            continue;
        }
        let name = control.name.clone();
        match control.tag {
            ControlTag::Button => {}
            ControlTag::Input => match control.kind.as_str() {
                "submit" | "image" | "button" | "reset" | "file" => {}
                "radio" if last_radio.get(control.name.as_str()) != Some(&index) => {}
                "checkbox" | "radio" => {
                    if control.checked {
                        fields.push((name, control.value.clone().unwrap_or_else(|| "on".into())));
                    }
                }
                "hidden" if name.eq_ignore_ascii_case("_charset_") && control.value.is_none() => {
                    fields.push((name, "UTF-8".into()));
                }
                _ => fields.push((name, control.value.clone().unwrap_or_default())),
            },
            ControlTag::Select => {
                for option in chosen_options(&control.options, control.multiple, control.list_box) {
                    if !option.disabled {
                        fields.push((name.clone(), option.value.clone()));
                    }
                }
            }
            ControlTag::Textarea => fields.push((name, control.value.clone().unwrap_or_default())),
        }
    }
    fields
}

/// `URLSearchParams.set`: replace the first field of `name` and drop the
/// rest, or append it.
fn set_field(fields: &mut Vec<(String, String)>, name: &str, value: &str) {
    let mut found = false;
    fields.retain_mut(|(field, current)| {
        if field != name {
            return true;
        }
        if found {
            return false;
        }
        found = true;
        *current = value.into();
        true
    });
    if !found {
        fields.push((name.into(), value.into()));
    }
}

#[cfg(test)]
#[path = "../../tests/school__pages__kyomu__form.rs"]
mod tests;

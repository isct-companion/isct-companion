//! 成績一覧: the results, grouped for a 学士 account, in two flat lists for a
//! 修士 one.
use super::{
    course_rows::grid_rows,
    html::{
        by_id, clean_text, explicit_empty_element, first, heading_before, is, js_number, select,
        table_data, text_at, TableData,
    },
    student_pages::Incomplete,
};
use scraper::{ElementRef, Html};
use serde::Serialize;
use serde_json::Value;

/// The results under `groups`, in the page's order.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Grades {
    Grouped { groups: Vec<GradeGroup> },
    Flat { groups: Vec<GradeSection> },
}

/// A category of a 学士 account's page.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct GradeGroup {
    category: String,
    rows: Vec<GroupedGrade>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupedGrade {
    title: String,
    code: String,
    recommended: String,
    credits: String,
    result: String,
    quarter: String,
    completed: String,
    /// The credits counted, as `js_number` stores them; absent when the page
    /// gives none.
    #[serde(skip_serializing_if = "Option::is_none")]
    effective_credits: Option<Value>,
}

/// One of the two lists of a 修士 account's page.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct GradeSection {
    section: Section,
    category: String,
    rows: Vec<FlatGrade>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Section {
    Graduate,
    Undergraduate,
}

#[derive(Clone, Debug, Serialize)]
struct FlatGrade {
    title: String,
    instructor: String,
    credits: String,
    result: String,
    completed: String,
}

impl Grades {
    pub(super) fn shape(&self) -> &'static str {
        match self {
            Self::Grouped { .. } => "undergraduate-grouped",
            Self::Flat { .. } => "graduate-flat",
        }
    }

    pub(super) fn count(&self) -> usize {
        match self {
            Self::Grouped { groups } => groups.iter().map(|group| group.rows.len()).sum(),
            Self::Flat { groups } => groups.iter().map(|group| group.rows.len()).sum(),
        }
    }
}

pub(super) fn read_grades(document: &Html) -> Result<Grades, Incomplete> {
    let groups = grouped_grades(document)?;
    if !groups.is_empty() {
        return Ok(Grades::Grouped { groups });
    }

    let groups = flat_grades(document)?;
    let has = |section| groups.iter().any(|group| group.section == section);
    if groups.len() == 2 && has(Section::Graduate) && has(Section::Undergraduate) {
        return Ok(Grades::Flat { groups });
    }

    if by_id(document, "ctl00_ContentPlaceHolder1").is_some_and(explicit_empty_element) {
        return Ok(Grades::Flat { groups: Vec::new() });
    }
    Err("The grade page shape is unknown.")
}

/// The headings and tables of a 学士 account's page: one table after each
/// heading. None when the page has no such table.
fn grouped_grades(document: &Html) -> Result<Vec<GradeGroup>, Incomplete> {
    let mut groups = Vec::new();
    // The heading whose table is still to come.
    let mut heading: Option<String> = None;
    for node in select(document.root_element(), r#"h3[id$="_h3"], table[id$="_grid"]"#) {
        if is(node, "h3") {
            if heading.is_some() {
                return Err("A grade group has no result table.");
            }
            heading = Some(clean_text(node));
            continue;
        }
        let table = table_data(node, 0);
        let category = heading
            .take()
            .filter(|category| !category.is_empty())
            .filter(|_| table.column("授業科目").is_some() && table.column("成績").is_some())
            .ok_or("A grouped grade table is incomplete.")?;
        let rows: Vec<GroupedGrade> = grid_rows(node)
            .into_iter()
            .map(GroupedGrade::read)
            .collect::<Result<_, _>>()?;
        if rows.is_empty() && !explicit_empty_element(node) {
            return Err("A grouped grade table has no explicit rows.");
        }
        groups.push(GradeGroup { category, rows });
    }
    if heading.is_some() {
        return Err("A grade group has no result table.");
    }
    Ok(groups)
}

impl GroupedGrade {
    fn read(row: ElementRef<'_>) -> Result<Self, Incomplete> {
        let title = text_at(row, "td.resultUnitKamokuName");
        if title.is_empty() {
            return Err("A grouped grade row is incomplete.");
        }
        let code = match text_at(row, "td.resultUnitSuisho + td.mediaPC") {
            code if code.is_empty() => text_at(row, "span.resultUnitKamokuCodeSP"),
            code => code,
        };
        let quarter: Vec<String> = select(row, r#"[class*="tdQuarter"]"#)
            .into_iter()
            .map(clean_text)
            .collect();
        let counted = first(row, "td.resultUnitTani")
            .and_then(|cell| cell.attr("data-sort"))
            .filter(|sort| !sort.trim().is_empty());
        Ok(Self {
            title,
            code,
            recommended: text_at(row, "td.resultUnitSuisho"),
            credits: text_at(row, "td.resultUnitTani"),
            result: text_at(row, "td.resultUnitSeiseki"),
            quarter: quarter.join(" "),
            completed: text_at(row, "td.resultUnitYG span.mediaPC"),
            effective_credits: counted.map(js_number),
        })
    }
}

/// The lists of a 修士 account's page: every innermost table with grade
/// columns.
fn flat_grades(document: &Html) -> Result<Vec<GradeSection>, Incomplete> {
    let mut sections = Vec::new();
    for node in select(document.root_element(), "table") {
        if first(node, "table").is_some() {
            continue;
        }
        let table = table_data(node, 0);
        let Some(columns) = FlatColumns::find(&table)? else {
            continue;
        };
        let category = heading_before(document, node);
        let section = if category.contains("大学院科目") {
            Section::Graduate
        } else if category.contains("学部科目") {
            Section::Undergraduate
        } else {
            return Err("A flat grade table has no recognized section label.");
        };
        let rows: Vec<FlatGrade> = table.filled_rows().map(|row| columns.read(row)).collect();
        if rows.iter().any(|row| row.title.is_empty()) {
            return Err("A flat grade row has no course title.");
        }
        if rows.is_empty() && !explicit_empty_element(node) {
            return Err("A flat grade table has no explicit rows.");
        }
        sections.push(GradeSection { section, category, rows });
    }
    Ok(sections)
}

/// Where a flat list has each field.
struct FlatColumns {
    title: usize,
    instructor: usize,
    credits: usize,
    result: usize,
    completed: usize,
}

impl FlatColumns {
    /// `None` for a table with none of the columns: it lists no grades. One
    /// with some of them, or two in one column, is incomplete.
    fn find(table: &TableData) -> Result<Option<Self>, Incomplete> {
        let columns = ["授業科目名", "授業担当教員", "単位", "成績", "修得時期"]
            .map(|label| table.column(label));
        if columns.iter().all(Option::is_none) {
            return Ok(None);
        }
        let mut distinct: Vec<usize> = columns.iter().flatten().copied().collect();
        distinct.sort_unstable();
        distinct.dedup();
        match columns {
            [Some(title), Some(instructor), Some(credits), Some(result), Some(completed)]
                if distinct.len() == columns.len() =>
            {
                Ok(Some(Self {
                    title,
                    instructor,
                    credits,
                    result,
                    completed,
                }))
            }
            _ => Err("A flat grade table is incomplete."),
        }
    }

    fn read(&self, row: &[String]) -> FlatGrade {
        let value = |column: usize| row.get(column).cloned().unwrap_or_default();
        FlatGrade {
            title: value(self.title),
            instructor: value(self.instructor),
            credits: value(self.credits),
            result: value(self.result),
            completed: value(self.completed),
        }
    }
}

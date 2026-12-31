//! The person's courses as the LMS, the catalog and their own records make
//! them together.
use crate::error::RuleError;
use crate::merge::catalog::{
    catalog_instructor_names, catalog_meetings, meetings_from_grid, planned_catalog_course,
};
use crate::schedule::lms_placements;
use crate::school::syllabus::{lms_course_code, valid_offering};
use crate::text::locale::{ContentLanguage, Localized};
use crate::workspace::contracts::{
    Course, CourseNames, CreditSplit, InstructionLanguage, Membership, MembershipStatus, Offering,
    PlanItem, SourceProvider, SourceRef, SyncMeta,
};
use crate::workspace::periods::TeachingPeriod;
use crate::workspace::school_records::LmsCourseRecord;
use std::collections::{BTreeMap, HashMap, HashSet};

pub struct Sources<'a> {
    pub language: ContentLanguage,
    pub teaching: Vec<TeachingPeriod>,
    /// The courses the person made.
    pub own: Vec<Course>,
    /// The memberships that hide an LMS quarter.
    pub hidden: Vec<Membership>,
    /// Every saved course record, catalog descriptions among them.
    pub descriptions: &'a [Course],
    pub plans: &'a [PlanItem],
    pub lms_courses: &'a [LmsCourseRecord],
    /// The course each LMS course is, in order: several may be one course, and
    /// which of them names it must not change from one merge to the next.
    pub lms_links: BTreeMap<u64, String>,
    pub catalog: &'a HashMap<String, Offering>,
}

/// The merged courses, and the memberships and terms their LMS quarters imply.
#[derive(Default)]
pub struct Merged {
    pub courses: Vec<Placed<Course>>,
    pub memberships: Vec<Placed<Membership>>,
    pub terms: Vec<Placed<CourseTerm>>,
}

/// A row and its place among the rows of its kind.
pub struct Placed<T> {
    pub order: String,
    pub row: T,
}

/// A quarter the LMS puts a course on.
pub struct CourseTerm {
    pub course_id: String,
    pub term: String,
}

/// Merges the courses. The school timetable is built first; draft
/// descriptions then supply courses or quarters that have only a personal
/// plan.
pub fn merged(sources: Sources<'_>) -> Result<Merged, RuleError> {
    let mut merge = CourseMerge::new(sources);
    merge.add_lms_courses()?;
    merge.add_plans()?;
    merge.link_lms_courses();
    merge.name_school_courses();
    Ok(merge.placed())
}

/// The courses merged so far, and what they are merged from.
pub(super) struct CourseMerge<'a> {
    pub(super) language: ContentLanguage,
    pub(super) teaching: Vec<TeachingPeriod>,
    pub(super) descriptions: &'a [Course],
    pub(super) plans: &'a [PlanItem],
    pub(super) catalog: &'a HashMap<String, Offering>,
    lms_courses: &'a [LmsCourseRecord],
    lms_links: BTreeMap<u64, String>,
    pub(super) courses: Vec<Course>,
    pub(super) memberships: Vec<Membership>,
    /// The courses that are the person's: made by them, or only planned.
    pub(super) personal: HashSet<String>,
    /// The course and quarter of each LMS placement, a hidden one included.
    pub(super) lms_terms: HashSet<(String, String)>,
    /// What the LMS courses gave, in order.
    pushed: Vec<Pushed>,
}

/// One output of the merge, with the LMS row it came from.
enum Pushed {
    Course { lms: String, id: String },
    Membership { lms: String, row: Box<Membership> },
    Term { lms: String, row: CourseTerm },
}

impl<'a> CourseMerge<'a> {
    fn new(sources: Sources<'a>) -> Self {
        let own = sources.own.iter();
        Self {
            personal: own.map(|course| course.meta.id.clone()).collect(),
            language: sources.language,
            teaching: sources.teaching,
            descriptions: sources.descriptions,
            plans: sources.plans,
            catalog: sources.catalog,
            lms_courses: sources.lms_courses,
            lms_links: sources.lms_links,
            courses: sources.own,
            memberships: sources.hidden,
            lms_terms: HashSet::new(),
            pushed: Vec::new(),
        }
    }

    /// Puts the LMS's courses on the quarters its timetable grids and course
    /// list name, without touching what the person saved.
    fn add_lms_courses(&mut self) -> Result<(), RuleError> {
        for lms in self.lms_courses.iter().filter(|lms| !lms.hidden) {
            let terms = lms_placements::timetable_terms(lms);
            if let Some(first_term) = terms.first() {
                self.add_lms_course(lms, first_term, &terms)?;
            }
        }
        Ok(())
    }

    fn add_lms_course(
        &mut self,
        lms: &LmsCourseRecord,
        first_term: &str,
        terms: &[String],
    ) -> Result<(), RuleError> {
        let id = self.id_of(lms);
        let known = self.courses.iter().position(|course| course.meta.id == id);
        let mut course = match known {
            Some(index) => self.courses[index].clone(),
            None => self.new_lms_course(lms, &id, first_term)?,
        };

        // A course of the person's retains its own clocks and code.
        let theirs = self.personal.contains(&id) || course.is_own();
        if !theirs {
            self.take_lms_code(&mut course, lms);
        }
        for term in terms {
            self.lms_terms.insert((id.clone(), term.clone()));
            if !theirs {
                self.take_lms_grid(&mut course, lms, term)?;
            }
            self.place(lms, &id, term);
        }

        match known {
            Some(index) => self.courses[index] = course,
            None => {
                self.pushed.push(Pushed::Course {
                    lms: lms.meta.id.clone(),
                    id: id.clone(),
                });
                self.courses.push(course);
            }
        }
        self.lms_links.insert(lms.lms_id, id);
        Ok(())
    }

    fn id_of(&self, lms: &LmsCourseRecord) -> String {
        if let Some(id) = self.lms_links.get(&lms.lms_id) {
            return id.clone();
        }
        let year = lms.year.unwrap_or_default();
        match lms.offering_id.as_deref() {
            Some(offering) if valid_offering(offering) => format!("{year}-{offering}"),
            _ => format!("{year}-lms-{}", lms.lms_id),
        }
    }

    /// The offering an LMS course is, when the catalog lists it.
    fn offering_of(&self, lms: &LmsCourseRecord) -> Option<&'a Offering> {
        self.catalog.get(lms.offering_id.as_deref()?)
    }

    /// A course only the LMS has, described by the catalog where it can be. Its
    /// meetings come from the LMS's grids.
    fn new_lms_course(
        &self,
        lms: &LmsCourseRecord,
        id: &str,
        term: &str,
    ) -> Result<Course, RuleError> {
        let mut course = match self.offering_of(lms) {
            Some(offering) => {
                planned_catalog_course(offering, id, term, self.language, &self.teaching)?
            }
            None => described_by_lms(lms, term),
        };
        course.meta = SyncMeta {
            id: id.to_owned(),
            rev: lms.meta.rev,
            updated_at: lms.meta.updated_at.clone(),
            updated_by: lms.meta.updated_by.clone(),
            ..SyncMeta::default()
        };
        course.source_key.clone_from(&lms.origin.source_key);
        course.source = lms_source(lms);
        let offering = lms.offering_id.clone().filter(|id| !id.is_empty());
        course.offering_id = offering.or(course.offering_id);
        course.meetings.clear();
        Ok(course)
    }

    /// The catalog code is often only the base code; the linked LMS shortname
    /// retains the school's numeric class suffix.
    fn take_lms_code(&self, course: &mut Course, lms: &LmsCourseRecord) {
        let offering = lms.offering_id.as_deref().filter(|id| !id.is_empty());
        let same_offering = offering.is_some() && course.offering_id.as_deref() == offering;
        let own_record = course.source.provider == SourceProvider::Lms
            && course.source.external_id == lms_source(lms).external_id;
        let code = lms_course_code(&lms.shortname);
        if (same_offering || own_record) && !code.is_empty() {
            course.code = code;
        }
    }

    /// Gives the course the meetings of one quarter's grid. A quarter whose
    /// grid was not read keeps those it has.
    fn take_lms_grid(
        &self,
        course: &mut Course,
        lms: &LmsCourseRecord,
        term: &str,
    ) -> Result<(), RuleError> {
        let Some(Some(grid)) = lms.timetables.get(term) else {
            return Ok(());
        };
        let syllabus = match self.offering_of(lms) {
            Some(offering) => catalog_meetings(offering, &self.teaching)?,
            None => course.meetings.clone(),
        };
        let mut meetings = meetings_from_grid(grid, &syllabus, &self.teaching)?;
        for meeting in &mut meetings {
            meeting.term_ids = Some(vec![term.to_owned()]);
        }
        course.meetings.retain(|meeting| {
            let terms = meeting.term_ids.as_ref();
            terms.is_some_and(|terms| !terms.iter().any(|known| known == term))
        });
        course.meetings.extend(meetings);
        Ok(())
    }

    /// Adds the membership and the term an LMS quarter implies. An explicit LMS
    /// visibility tombstone has this same membership identity. Catalog drafts
    /// have their own records and are absent.
    fn place(&mut self, lms: &LmsCourseRecord, course_id: &str, term: &str) {
        let from = lms.meta.id.clone();
        let id = lms_placements::membership_id(lms.lms_id, term);
        if !self.memberships.iter().any(|row| row.meta.id == id) {
            let row = Membership {
                meta: SyncMeta {
                    id,
                    rev: lms.meta.rev,
                    updated_at: lms.meta.updated_at.clone(),
                    updated_by: "lms".into(),
                    ..SyncMeta::default()
                },
                kind: "membership".into(),
                term_id: term.to_owned(),
                course_id: course_id.to_owned(),
                status: MembershipStatus::LmsMember.into(),
                evidence: lms_source(lms),
                source_key: None,
                last_seen_at: None,
                missing_since: None,
            };
            self.memberships.push(row.clone());
            self.pushed.push(Pushed::Membership {
                lms: from.clone(),
                row: Box::new(row),
            });
        }
        let listed =
            |pushed: &Pushed| matches!(pushed, Pushed::Term { row, .. } if row.term == term);
        if !self.pushed.iter().any(listed) {
            let row = CourseTerm {
                course_id: course_id.to_owned(),
                term: term.to_owned(),
            };
            self.pushed.push(Pushed::Term { lms: from, row });
        }
    }

    /// Names each course's LMS course: the latest one where several are it.
    fn link_lms_courses(&mut self) {
        for (lms_id, id) in &self.lms_links {
            let linked = self.courses.iter_mut().find(|course| course.meta.id == *id);
            let Some(course) = linked else { continue };
            if course.source_key.is_none() {
                course.source_key = Some(format!("lms:default:course:{lms_id}"));
            }
            course.lms_course_id = course.lms_course_id.max(Some(*lms_id));
        }
    }

    /// Every quarter uses the same cached bilingual metadata. Display language
    /// is a read projection, never a mutation of the school's canonical title.
    fn name_school_courses(&mut self) {
        for course in self.courses.iter_mut().filter(|course| !course.is_own()) {
            let offering = course
                .offering_id
                .as_ref()
                .and_then(|id| self.catalog.get(id));
            if let Some(offering) = offering {
                if !self.personal.contains(&course.meta.id) {
                    if course.code.is_empty() {
                        course.code.clone_from(&offering.code);
                    }
                    course.instruction_language = offering.instruction_language.clone();
                    course.credit_split = offering.credits.clone();
                    course.credits = offering.credits.total();
                }
                let names = course.names.get_or_insert_default();
                names.instructor = catalog_instructor_names(offering);
                for (name, published) in [
                    (&mut names.title.ja, &offering.title.ja),
                    (&mut names.title.en, &offering.title.en),
                ] {
                    if published.is_some() {
                        name.clone_from(published);
                    }
                }
            }
            let linked = course.lms_course_id;
            let mut listed = self.lms_courses.iter();
            if let Some(lms) = listed.find(|lms| Some(lms.lms_id) == linked) {
                fill_title(course, &lms.title);
            }
        }
    }

    fn placed(self) -> Merged {
        let mut origin = HashMap::new();
        let mut merged = Merged::default();
        for (index, pushed) in self.pushed.into_iter().enumerate() {
            let place = |lms: &str| format!("{lms}\u{0}{index:08}");
            match pushed {
                Pushed::Course { lms, id } => {
                    origin.insert(id, lms);
                }
                Pushed::Membership { lms, row } => {
                    let order = place(&lms);
                    merged.memberships.push(Placed { order, row: *row });
                }
                Pushed::Term { lms, row } => {
                    let order = place(&lms);
                    merged.terms.push(Placed { order, row });
                }
            }
        }
        for row in self.courses {
            let id = &row.meta.id;
            let order = if self.personal.contains(id) {
                format!("1:{id}")
            } else {
                format!("2:{}", origin.get(id).unwrap_or(id))
            };
            merged.courses.push(Placed { order, row });
        }
        merged
    }
}

/// A course as its LMS row alone describes it.
fn described_by_lms(lms: &LmsCourseRecord, term: &str) -> Course {
    Course {
        meta: SyncMeta::default(),
        kind: "course".into(),
        term_id: term.to_owned(),
        source_key: None,
        offering_id: None,
        names: Some(CourseNames {
            title: lms.title.clone(),
            instructor: Localized::default(),
        }),
        lms_course_id: None,
        code: lms_course_code(&lms.shortname),
        title: lms
            .title
            .pick(ContentLanguage::Ja)
            .unwrap_or_default()
            .to_owned(),
        instructor: String::new(),
        credits: 0.0,
        credit_split: CreditSplit::default(),
        instruction_language: InstructionLanguage::Other,
        color: "#526e91".into(),
        meetings: Vec::new(),
        source: lms_source(lms),
        overrides: None,
        url: Some(lms.url.clone()),
        last_seen_at: None,
        missing_since: None,
    }
}

fn lms_source(lms: &LmsCourseRecord) -> SourceRef {
    SourceRef {
        external_id: Some(lms.lms_id.to_string()),
        ..SourceRef::of(SourceProvider::Lms)
    }
}

/// Takes the LMS's title in the languages the course has none in.
fn fill_title(course: &mut Course, title: &Localized) {
    let missing = |name: &Option<String>| name.as_deref().is_none_or(str::is_empty);
    for language in [ContentLanguage::Ja, ContentLanguage::En] {
        let Some(title) = title.of(language).filter(|title| !title.is_empty()) else {
            continue;
        };
        let known = course.names.as_mut();
        if known.is_none_or(|names| missing(names.title.of_mut(language))) {
            let names = course.names.get_or_insert_default();
            *names.title.of_mut(language) = Some(title.to_owned());
        }
    }
}

#[cfg(test)]
#[path = "../tests/merge__courses.rs"]
mod tests;

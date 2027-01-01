//! Study identity and the enrollment rules that depend on it.
//!
//! `academicProfile.admissionYear` remains the cohort used to select study
//! guides.  It is deliberately not used to infer a degree stage: old profiles
//! without `studyEnrollments` therefore stay unknown instead of becoming
//! undergraduate profiles by accident.

use crate::error::StudyProfileError;
use crate::workspace::contracts::{Offering, Workspace};
use crate::workspace::dates::Term;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Study-guide cohorts are four-digit years from the 2000 curriculum onwards.
pub(crate) const ADMISSION_YEARS: std::ops::RangeInclusive<i64> = 2000..=9999;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum StudyStage {
    Undergraduate,
    Master,
    Professional,
    Doctoral,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum StudyEntryKind {
    Regular,
    Transfer,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StudyEnrollment {
    #[serde(default)]
    pub stage: StudyStage,
    #[serde(default)]
    pub entry_kind: StudyEntryKind,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub entry_grade: Option<u8>,
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))]
    pub admitted_term: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum CourseEligibilityStatus {
    Allowed,
    Ineligible,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum CourseEligibilityReason {
    NoKnownRestriction,
    AcademicIdentityMissing,
    EnrollmentForTermMissing,
    InvalidStudyHistory,
    EntryDetailsMissing,
    CourseCodeUnrecognized,
    UndergraduateFirstYearUpperLevel,
    MasterFirstSemesterHumanitiesUpperLevel,
    GraduateCourseApprovalRequired,
    LeadershipWorkshopGradeRequired,
    DoctoralFirstSemesterGenerallyRestricted,
    DoctoralFirstSemesterRestricted,
    SeparateApplicationRequired,
    RuleYearUnsupported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub enum CourseEligibilityRuleId {
    UndergraduateFirstYearCourseLevel,
    MasterFirstSemesterHumanities,
    GraduateDoctoralLevelApproval,
    MasterLeadershipPracticumPrerequisite,
    DoctoralAcademicLiteracyFirstSemester,
    DoctoralAcademicFirstSemester,
    DoctoralAcademicTrainingApplication,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseEligibilityRuleEvidence {
    pub id: CourseEligibilityRuleId,
    pub academic_year: i32,
    pub source_url: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "camelCase")]
pub struct CourseEligibility {
    pub status: CourseEligibilityStatus,
    pub reason: CourseEligibilityReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub rule: Option<CourseEligibilityRuleEvidence>,
}

impl CourseEligibility {
    fn allowed() -> Self {
        Self {
            status: CourseEligibilityStatus::Allowed,
            reason: CourseEligibilityReason::NoKnownRestriction,
            rule: None,
        }
    }

    fn unknown(reason: CourseEligibilityReason) -> Self {
        Self {
            status: CourseEligibilityStatus::Unknown,
            reason,
            rule: None,
        }
    }

    /// What `rule` decides of a course it applies to, where its source covers
    /// the academic `year`.
    fn ruled(rule: EligibilityRule, year: i32) -> Self {
        let evidence = rule.evidence();
        let (status, reason) = if evidence.academic_year == year {
            rule.decision()
        } else {
            (CourseEligibilityStatus::Unknown, CourseEligibilityReason::RuleYearUnsupported)
        };
        Self {
            status,
            reason,
            rule: Some(evidence),
        }
    }
}

const UNDERGRADUATE_GUIDE: &str = "https://www.titech.ac.jp/guide/guide_2026/gakubu1/pdf/01.pdf";
const GRADUATE_HUMANITIES_GUIDE: &str =
    "https://www.titech.ac.jp/guide/guide_2026/graduate/pdf/03-01.pdf";
const GRADUATE_ENTREPRENEURSHIP_GUIDE: &str =
    "https://www.titech.ac.jp/guide/guide_2026/graduate/pdf/03-06.pdf";
const GRADUATE_GENERAL_GUIDE: &str =
    "https://www.titech.ac.jp/guide/guide_2026/graduate/pdf/01-01.pdf";

use CourseEligibilityRuleId as EligibilityRule;

impl CourseEligibilityRuleId {
    fn evidence(self) -> CourseEligibilityRuleEvidence {
        let source_url = match self {
            Self::UndergraduateFirstYearCourseLevel => UNDERGRADUATE_GUIDE,
            Self::MasterFirstSemesterHumanities | Self::MasterLeadershipPracticumPrerequisite => {
                GRADUATE_HUMANITIES_GUIDE
            }
            Self::GraduateDoctoralLevelApproval => GRADUATE_GENERAL_GUIDE,
            Self::DoctoralAcademicLiteracyFirstSemester
            | Self::DoctoralAcademicFirstSemester
            | Self::DoctoralAcademicTrainingApplication => GRADUATE_ENTREPRENEURSHIP_GUIDE,
        };
        CourseEligibilityRuleEvidence {
            id: self,
            academic_year: 2026,
            source_url: source_url.to_string(),
        }
    }

    fn decision(self) -> (CourseEligibilityStatus, CourseEligibilityReason) {
        use CourseEligibilityReason as Reason;
        use CourseEligibilityStatus::{Ineligible, Unknown};
        match self {
            Self::UndergraduateFirstYearCourseLevel => {
                (Ineligible, Reason::UndergraduateFirstYearUpperLevel)
            }
            Self::MasterFirstSemesterHumanities => {
                (Ineligible, Reason::MasterFirstSemesterHumanitiesUpperLevel)
            }
            Self::GraduateDoctoralLevelApproval => {
                (Unknown, Reason::GraduateCourseApprovalRequired)
            }
            Self::MasterLeadershipPracticumPrerequisite => {
                (Unknown, Reason::LeadershipWorkshopGradeRequired)
            }
            Self::DoctoralAcademicLiteracyFirstSemester => {
                (Unknown, Reason::DoctoralFirstSemesterGenerallyRestricted)
            }
            Self::DoctoralAcademicFirstSemester => {
                (Ineligible, Reason::DoctoralFirstSemesterRestricted)
            }
            Self::DoctoralAcademicTrainingApplication => {
                (Unknown, Reason::SeparateApplicationRequired)
            }
        }
    }
}

impl StudyEnrollment {
    /// The term it starts in. An invalid one stays outside eligibility
    /// decisions.
    fn admitted(&self) -> Option<Term> {
        Term::parse(&self.admitted_term).ok()
    }
}

/// Validate and canonicalize an enrollment history before it is persisted.
pub fn canonicalize_study_enrollments(
    enrollments: &mut [StudyEnrollment],
) -> Result<(), StudyProfileError> {
    for enrollment in enrollments.iter() {
        if enrollment.admitted().is_none() {
            let term = enrollment.admitted_term.clone();
            return Err(StudyProfileError::InvalidAdmissionTerm { term });
        }
        let grade = enrollment.entry_grade;
        if grade.is_some_and(|grade| !(1..=9).contains(&grade)) {
            return Err(StudyProfileError::InvalidEntryGrade);
        }
    }
    enrollments.sort_by_key(StudyEnrollment::admitted);
    let mut pairs = enrollments.windows(2);
    if let Some(pair) = pairs.find(|pair| pair[0].admitted() == pair[1].admitted()) {
        let term = pair[1].admitted_term.clone();
        return Err(StudyProfileError::DuplicateAdmissionTerm { term });
    }
    Ok(())
}

fn history(workspace: &Workspace) -> Result<Vec<StudyEnrollment>, CourseEligibilityReason> {
    let enrollments = workspace.academic_profile.study_enrollments.clone();
    let mut enrollments = enrollments
        .filter(|enrollments| !enrollments.is_empty())
        .ok_or(CourseEligibilityReason::AcademicIdentityMissing)?;
    canonicalize_study_enrollments(&mut enrollments)
        .map_err(|_| CourseEligibilityReason::InvalidStudyHistory)?;
    Ok(enrollments)
}

struct CourseCode {
    base: String,
    unit: String,
    level: u16,
}

fn course_code(code: &str) -> Option<CourseCode> {
    static COURSE_CODE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)^([a-z]{3})\.([a-z])([1-9][0-9]{2})(?:-[0-9]{2})?$").ok()
    });
    let captures = COURSE_CODE.as_ref()?.captures(code.trim())?;
    let unit = captures.get(1)?.as_str().to_ascii_uppercase();
    let field = captures.get(2)?.as_str().to_ascii_uppercase();
    let number = captures.get(3)?.as_str();
    Some(CourseCode {
        base: format!("{unit}.{field}{number}"),
        unit,
        level: number.parse().ok()?,
    })
}

/// Decide whether a catalog offering may be newly planned in `term_id`.
///
/// `Allowed` means no implemented, evidence-backed rule restricts this
/// identity and course. It is not an official enrollment approval. Rules are
/// finite, source-linked, and limited to the academic year stated by the
/// source. Missing facts and approvals return `Unknown` and do not hard-block
/// planning.
pub fn catalog_course_eligibility(
    workspace: &Workspace,
    term_id: &str,
    offering: &Offering,
) -> CourseEligibility {
    PlannedTerm::new(workspace, term_id).eligibility(offering)
}

/// The study enrollment that governs one planned term, read once from the
/// workspace so a whole catalog can be judged against it.
pub(crate) struct PlannedTerm {
    /// The governing enrollment, or the result every offering gets when the
    /// history cannot decide.
    basis: Result<Basis, CourseEligibility>,
}

struct Basis {
    enrollment: StudyEnrollment,
    admitted: Term,
    planned: Term,
}

impl PlannedTerm {
    pub(crate) fn new(workspace: &Workspace, term_id: &str) -> Self {
        let basis = Basis::new(workspace, term_id);
        Self {
            basis: basis.map_err(CourseEligibility::unknown),
        }
    }

    pub(crate) fn eligibility(&self, offering: &Offering) -> CourseEligibility {
        self.eligibility_of_code(&offering.code)
    }

    /// The same decision from the offering's `code` field alone.
    pub(crate) fn eligibility_of_code(&self, code: &str) -> CourseEligibility {
        match &self.basis {
            Ok(basis) => match course_code(code) {
                Some(code) => basis.eligibility(&code),
                None => CourseEligibility::unknown(CourseEligibilityReason::CourseCodeUnrecognized),
            },
            Err(undecided) => undecided.clone(),
        }
    }
}

impl Basis {
    fn new(workspace: &Workspace, term_id: &str) -> Result<Self, CourseEligibilityReason> {
        let no_term = CourseEligibilityReason::EnrollmentForTermMissing;
        let planned = Term::parse(term_id).map_err(|_| no_term)?;
        let latest_first = history(workspace)?.into_iter().rev();
        latest_first
            .filter_map(|enrollment| Some((enrollment.admitted()?, enrollment)))
            .find(|(admitted, _)| *admitted <= planned)
            .map(|(admitted, enrollment)| Self { enrollment, admitted, planned })
            .ok_or(no_term)
    }

    fn eligibility(&self, code: &CourseCode) -> CourseEligibility {
        match self.enrollment.stage {
            StudyStage::Unknown => {
                CourseEligibility::unknown(CourseEligibilityReason::AcademicIdentityMissing)
            }
            StudyStage::Undergraduate => self.undergraduate(code),
            StudyStage::Master => self.master(code),
            StudyStage::Professional => self.professional(code),
            StudyStage::Doctoral => self.doctoral(code),
        }
    }

    fn undergraduate(&self, code: &CourseCode) -> CourseEligibility {
        if self.enrollment.entry_kind == StudyEntryKind::Transfer {
            return CourseEligibility::allowed();
        }
        let grade = self.enrollment.entry_grade;
        let (StudyEntryKind::Regular, Some(grade)) = (self.enrollment.entry_kind, grade) else {
            return CourseEligibility::unknown(CourseEligibilityReason::EntryDetailsMissing);
        };
        let first_year = grade == 1 && self.planned.year == self.admitted.year;
        if !first_year || code.level < 200 {
            return CourseEligibility::allowed();
        }
        let rule = EligibilityRule::UndergraduateFirstYearCourseLevel;
        CourseEligibility::ruled(rule, self.admitted.year)
    }

    fn master(&self, code: &CourseCode) -> CourseEligibility {
        if code.unit == "LAH" && code.level >= 500 && self.in_first_semester() {
            let rule = EligibilityRule::MasterFirstSemesterHumanities;
            return CourseEligibility::ruled(rule, self.admitted.year);
        }
        let rule = if code.level >= 600 {
            EligibilityRule::GraduateDoctoralLevelApproval
        } else if matches!(code.base.as_str(), "LAH.C402" | "LAH.C501") {
            EligibilityRule::MasterLeadershipPracticumPrerequisite
        } else {
            return CourseEligibility::allowed();
        };
        CourseEligibility::ruled(rule, self.planned.year)
    }

    fn professional(&self, code: &CourseCode) -> CourseEligibility {
        if code.level < 600 {
            return CourseEligibility::allowed();
        }
        let rule = EligibilityRule::GraduateDoctoralLevelApproval;
        CourseEligibility::ruled(rule, self.planned.year)
    }

    fn doctoral(&self, code: &CourseCode) -> CourseEligibility {
        let code = code.base.as_str();
        let first_semester = match code {
            "ENT.A621" => Some(EligibilityRule::DoctoralAcademicLiteracyFirstSemester),
            "ENT.A631" | "ENT.A635" | "ENT.A639" | "ENT.A641" | "ENT.A642" | "ENT.A643" => {
                Some(EligibilityRule::DoctoralAcademicFirstSemester)
            }
            _ => None,
        };
        if let Some(rule) = first_semester.filter(|_| self.in_first_semester()) {
            return CourseEligibility::ruled(rule, self.admitted.year);
        }
        if !matches!(code, "ENT.A635" | "ENT.A639") {
            return CourseEligibility::allowed();
        }
        let rule = EligibilityRule::DoctoralAcademicTrainingApplication;
        CourseEligibility::ruled(rule, self.planned.year)
    }

    /// Whether the planned term is in the half year the person entered in.
    fn in_first_semester(&self) -> bool {
        let half = |term: Term| (term.year, term.quarter <= 2);
        half(self.planned) == half(self.admitted)
    }
}

pub fn ineligibility_message(
    offering: &Offering,
    eligibility: CourseEligibility,
) -> Option<String> {
    if eligibility.status != CourseEligibilityStatus::Ineligible {
        return None;
    }
    let code = &offering.code;
    Some(match eligibility.reason {
        CourseEligibilityReason::UndergraduateFirstYearUpperLevel => {
            format!("{code} is not available to a regular first-year undergraduate student.")
        }
        CourseEligibilityReason::MasterFirstSemesterHumanitiesUpperLevel => {
            format!("{code} is not available during the first semester of a master's program.")
        }
        CourseEligibilityReason::DoctoralFirstSemesterRestricted => {
            format!("{code} is not available during the first six months of a doctoral program.")
        }
        _ => format!("{code} is not available for this study profile."),
    })
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        StudyStage::decl(cfg),
        StudyEntryKind::decl(cfg),
        StudyEnrollment::decl(cfg),
        CourseEligibilityStatus::decl(cfg),
        CourseEligibilityReason::decl(cfg),
        CourseEligibilityRuleId::decl(cfg),
        CourseEligibilityRuleEvidence::decl(cfg),
        CourseEligibility::decl(cfg),
    ]
}

#[cfg(test)]
#[path = "../tests/workspace__study_profile.rs"]
mod tests;

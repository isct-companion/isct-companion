//! Local profiling against a disposable copy of the data folder; never prints workspace contents.
use app_core::{
    data::DataStore,
    schedule::{TimetableMode, WorkspaceQuery},
    workspace::{WorkspaceIntent, WorkspaceService},
};
use std::time::Instant;

/// The desktop calendar's read: the week shown with four weeks on either
/// side, here around 2Q's middle week.
fn schedule_view() -> WorkspaceQuery {
    WorkspaceQuery::TimetableWeeks {
        monday: "2026-06-15".into(),
        reach: 4,
        mode: TimetableMode::Classes,
    }
}

/// No secrets: the probe never signs in.
struct NoVault;
impl app_core::ports::SecretVault for NoVault {
    fn store(&self, _: &str, _: &str) -> Result<(), app_core::ports::SecretError> {
        Ok(())
    }
    fn load(&self, _: &str) -> Result<Option<String>, app_core::ports::SecretError> {
        Ok(None)
    }
    fn delete(&self, _: &str) -> Result<(), app_core::ports::SecretError> {
        Ok(())
    }
}

/// The queries the desktop pages and the phone send, around 2Q's middle week.
fn page_queries(course: &str) -> Vec<(&'static str, WorkspaceQuery)> {
    let now = "2026-06-01T10:00:00+09:00";
    vec![
        (
            "workspaceOverview",
            WorkspaceQuery::WorkspaceOverview {
                term: "2026-2Q".into(),
            },
        ),
        (
            "planningWeek",
            WorkspaceQuery::PlanningWeek {
                term: "2026-2Q".into(),
            },
        ),
        ("timetableWeeks", schedule_view()),
        (
            "todayAgenda",
            WorkspaceQuery::TodayAgenda {
                date: None,
                now: now.into(),
            },
        ),
        ("taskView", WorkspaceQuery::TaskView { now: now.into() }),
        ("today", WorkspaceQuery::Today { now: now.into() }),
        (
            "assignmentBoard",
            WorkspaceQuery::AssignmentBoard {
                now: now.into(),
                term: None,
            },
        ),
        (
            "courseDetail",
            WorkspaceQuery::CourseDetail {
                course_id: course.into(),
                now: now.into(),
            },
        ),
        (
            "courseContent",
            WorkspaceQuery::CourseContent {
                course_id: course.into(),
                now: now.into(),
            },
        ),
        (
            "lectureSearch",
            WorkspaceQuery::LectureSearch {
                term: Some("2026-2Q".into()),
                query: "report".into(),
            },
        ),
        (
            "timetableYear",
            WorkspaceQuery::TimetableYear { year: 2026 },
        ),
        ("glance", WorkspaceQuery::Glance { now: now.into() }),
        (
            "notificationPlan",
            WorkspaceQuery::NotificationPlan {
                now: now.into(),
                horizon: "2026-06-08T10:00:00+09:00".into(),
                locale: None,
            },
        ),
    ]
}

/// What the desktop asks Core again after a commit while the timetable page
/// is open: the shell's records and overview, the courses page's records
/// and the quarter views it keeps for every term, and Today's agenda and
/// calendar. Each group is one `schedule_query` call, as the shell sends it.
fn desktop_reads(
    terms: &[String],
    term: &str,
    monday: &str,
    now: &str,
) -> Result<Vec<(&'static str, Vec<WorkspaceQuery>)>, serde_json::Error> {
    use serde_json::json;
    let query = |value: serde_json::Value| serde_json::from_value::<WorkspaceQuery>(value);
    let records = |fields: &[&str]| {
        let mut fields: Vec<_> = fields.iter().map(|field| field.to_string()).collect();
        fields.sort();
        query(json!({ "kind": "records", "fields": fields }))
    };
    Ok(vec![
        (
            "shell records",
            vec![records(&[
                "courses",
                "memberships",
                "events",
                "intensiveSchedules",
                "assignments",
                "gpaSummary",
                "importStatus",
                "syncStatus",
                "academicProfile",
                "lmsCourses",
                "freshness",
                "pageAvailability",
            ])?],
        ),
        (
            "shell overview",
            vec![query(json!({ "kind": "workspaceOverview", "term": "" }))?],
        ),
        (
            "announcements",
            vec![query(json!({ "kind": "announcements" }))?],
        ),
        ("scheduled tasks", vec![records(&["scheduledTasks"])?]),
        (
            "courses records",
            vec![records(&[
                "assignments",
                "courses",
                "events",
                "memberships",
                "planItems",
                "intensiveSchedules",
                "exceptions",
                "academicProfile",
            ])?],
        ),
        (
            "quarter views",
            terms
                .iter()
                .flat_map(|term| {
                    [
                        query(json!({ "kind": "workspaceOverview", "term": term })),
                        query(json!({ "kind": "planningWeek", "term": term })),
                    ]
                })
                .collect::<Result<_, _>>()?,
        ),
        (
            "planning week",
            vec![query(json!({ "kind": "planningWeek", "term": term }))?],
        ),
        (
            "today agenda",
            vec![query(
                json!({ "kind": "todayAgenda", "date": null, "now": now }),
            )?],
        ),
        (
            "calendar",
            vec![query(
                json!({ "kind": "timetableWeeks", "monday": monday, "reach": 4, "mode": "classes" }),
            )?],
        ),
    ])
}

/// Each desktop read once, in order; the milliseconds of each and in all.
fn replay_desktop(
    core: &app_core::Core,
    reads: &[(&'static str, Vec<WorkspaceQuery>)],
) -> Result<String, Box<dyn std::error::Error>> {
    let mut parts = Vec::new();
    let all = Instant::now();
    for (name, queries) in reads {
        let start = Instant::now();
        let answer = core.schedule_query(queries.clone())?;
        let _ = serde_json::to_vec(&answer.values)?;
        parts.push(format!("{name}={}", start.elapsed().as_millis()));
    }
    Ok(format!(
        "total_ms={} {}",
        all.elapsed().as_millis(),
        parts.join(" ")
    ))
}

/// The id and edit version of the row of `field` titled `title`.
fn edited_row(
    store: &DataStore,
    field: &'static str,
    title: &str,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let records = store.load_fields(&[field])?;
    let row = records[field]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["title"] == title && row["deletedAt"].is_null())
        .ok_or("The probe's row was not saved")?;
    Ok(serde_json::json!({ "id": row["id"], "version": row["editVersion"] }))
}

/// The desktop's add/remove course and event and its language switch: the
/// commit, then every read the open timetable page sends again.
fn desktop_mutations(
    store: &DataStore,
    service: &WorkspaceService,
    core: &app_core::Core,
) -> Result<(), Box<dyn std::error::Error>> {
    use serde_json::json;
    let overview = core.schedule_query(vec![serde_json::from_value(
        json!({ "kind": "workspaceOverview", "term": "" }),
    )?])?;
    let overview = serde_json::to_value(&overview.values[0])?;
    let term = overview
        .pointer("/value/currentTerm")
        .and_then(serde_json::Value::as_str)
        .ok_or("No current term")?
        .to_owned();
    let terms: Vec<String> = overview
        .pointer("/value/allTerms")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|term| term.as_str().map(str::to_owned))
        .collect();
    let today = app_core::clock::now()
        .with_timezone(&chrono::FixedOffset::east_opt(9 * 3600).ok_or("offset")?);
    let monday = today.date_naive()
        - chrono::Duration::days(
            chrono::Datelike::weekday(&today)
                .num_days_from_monday()
                .into(),
        );
    let now = today.to_rfc3339();
    let reads = desktop_reads(&terms, &term, &monday.to_string(), &now)?;
    println!("desktop: terms={} current={term}", terms.len());
    println!("desktop warm-up: {}", replay_desktop(core, &reads)?);
    println!("desktop unchanged: {}", replay_desktop(core, &reads)?);
    let intent = |value: serde_json::Value| serde_json::from_value::<WorkspaceIntent>(value);
    let run = |name: &str, intent: WorkspaceIntent| -> Result<(), Box<dyn std::error::Error>> {
        let start = Instant::now();
        let commit = service.mutate_commit(intent)?;
        let mutation_ms = start.elapsed().as_millis();
        println!(
            "desktop {name}: mutation_ms={mutation_ms} changes={:?} {}",
            commit.changes,
            replay_desktop(core, &reads)?
        );
        Ok(())
    };
    run(
        "add event",
        intent(json!({
            "kind": "saveEvent",
            "termId": term,
            "draft": { "title": "probe event", "room": "", "days": [2], "startTime": "18:00", "endTime": "19:00" }
        }))?,
    )?;
    let event = edited_row(store, "events", "probe event")?;
    run(
        "remove event",
        intent(json!({ "kind": "deleteEvent", "event": event }))?,
    )?;
    run(
        "add course",
        intent(json!({
            "kind": "saveCourse",
            "termId": term,
            "draft": {
                "title": "probe course", "code": "", "instructor": "", "credits": 1,
                "instructionLanguage": "ja", "meetings": [], "onTimetable": true
            }
        }))?,
    )?;
    let course = edited_row(store, "courses", "probe course")?;
    run(
        "remove course",
        intent(json!({ "kind": "deleteCourseBatch", "courses": [course] }))?,
    )?;
    for locale in ["en", "ja"] {
        run(
            &format!("language {locale}"),
            intent(json!({ "kind": "updateSettings", "edited": { "locale": locale } }))?,
        )?;
    }
    // The finder's first search builds the year's catalog; typing reuses it.
    let year: u16 = term[..4].parse()?;
    let request =
        |input: &str| -> Result<app_core::course_query::FinderRequest, serde_json::Error> {
            serde_json::from_value(json!({ "year": year, "term": term, "input": input }))
        };
    for input in ["", "情報", "math"] {
        let start = Instant::now();
        let page = core.finder_query(request(input)?)?;
        println!(
            "finder {input:?}: query_ms={} total={}",
            start.elapsed().as_millis(),
            page.total
        );
    }
    Ok(())
}

/// A digest, never the contents, so two builds can be compared.
fn digest(bytes: &[u8]) -> u64 {
    let mut digest = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(bytes, &mut digest);
    std::hash::Hasher::finish(&digest)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--disposable-db") {
        return Err(
            "Use --disposable-db <copy of the data folder>; this probe changes quarter selection and session marks"
                .into(),
        );
    }
    let path = args
        .next()
        .ok_or("Supply a disposable copy of the data folder")?;
    let start = Instant::now();
    // The first open of an older folder upgrades it and merges every course.
    let store = DataStore::initialize_dir(path.clone().into())?.0;
    println!("open: open_ms={}", start.elapsed().as_millis());
    let service = WorkspaceService::new(store.clone());
    // Each page's queries read only their tables; each answer must equal the
    // one every field read together gives.
    let core = app_core::Core::new(
        store.clone(),
        std::sync::Arc::new(app_core::school_auth::SchoolAuthService::with_status_cache(
            NoVault,
            std::path::Path::new(&path).join("probe-credential-status.json"),
        )),
    );
    // `--desktop` measures only the desktop's commits and what it reads after.
    if args.next().as_deref() == Some("--desktop") {
        return desktop_mutations(&store, &service, &core);
    }
    let start = Instant::now();
    let (whole, school) = store.load_reads()?;
    println!(
        "every field: read_ms={} bytes={}",
        start.elapsed().as_millis(),
        serde_json::to_vec(&*whole)?.len()
    );
    let course = whole["courses"]
        .as_array()
        .and_then(|courses| {
            courses
                .iter()
                .find(|course| course["lmsCourseId"].is_number())
        })
        .and_then(|course| course["id"].as_str())
        .unwrap_or_default()
        .to_owned();
    for (kind, request) in page_queries(&course) {
        let old = serde_json::to_vec(&app_core::schedule::query(
            &whole,
            &school,
            request.clone(),
        )?)?;
        let start = Instant::now();
        let cold = core.schedule_query(vec![request.clone()])?;
        let cold_ms = start.elapsed().as_millis();
        let start = Instant::now();
        let warm = core.schedule_query(vec![request])?;
        let warm_ms = start.elapsed().as_millis();
        let new = serde_json::to_vec(&cold.values[0])?;
        println!(
            "view {kind}: equal={} bytes={} cold_ms={cold_ms} warm_ms={warm_ms} digest={:x}",
            old == new && new == serde_json::to_vec(&warm.values[0])?,
            new.len(),
            digest(&new),
        );
    }
    // The calendar's read as the desktop sends it, after a commit (cold) and
    // again (warm).
    let mut session_key = None;
    for _ in 0..3 {
        let start = Instant::now();
        let answer = core.schedule_query(vec![schedule_view()])?;
        let query_ms = start.elapsed().as_millis();
        let start = Instant::now();
        let encoded = serde_json::to_vec(&answer.values[0])?;
        let encode_ms = start.elapsed().as_millis();
        session_key = serde_json::from_slice::<serde_json::Value>(&encoded)?
            .pointer("/value")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|week| week["agendas"].as_array().cloned().unwrap_or_default())
            .flat_map(|agenda| {
                agenda["occurrences"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .find(|occurrence| occurrence["kind"] == "course")
            .and_then(|occurrence| occurrence["key"].as_str().map(str::to_owned));
        println!(
            "schedule view: query_ms={query_ms} encode_ms={encode_ms} bytes={} digest={:x}",
            encoded.len(),
            digest(&encoded),
        );
    }
    for term in ["2026-1Q", "2026-2Q", "2026-3Q", "2026-4Q"] {
        let start = Instant::now();
        service.mutate_commit(WorkspaceIntent::SelectTerm {
            term_id: term.into(),
        })?;
        let mutation_ms = start.elapsed().as_millis();
        let start = Instant::now();
        let _ = core.schedule_query(vec![WorkspaceQuery::PlanningWeek { term: term.into() }])?;
        println!(
            "{term}: mutation_ms={mutation_ms} planning_ms={}",
            start.elapsed().as_millis()
        );
    }
    // The right-click mark, then the calendar's refresh after it.
    let key = session_key.ok_or("No class session in the probe's range")?;
    for mark in ["cancelled", "class", "exam", "class"] {
        let start = Instant::now();
        // What the desktop command answers: the changes and seq.
        let commit = service.mutate_commit(WorkspaceIntent::MarkSession {
            key: key.clone(),
            mark: mark.into(),
        })?;
        let mutation_ms = start.elapsed().as_millis();
        let start = Instant::now();
        let payload = serde_json::to_vec(&commit)?;
        let payload_ms = start.elapsed().as_millis();
        let start = Instant::now();
        let view = core.schedule_query(vec![schedule_view()])?;
        let _ = serde_json::to_vec(&view.values)?;
        println!(
            "mark {mark}: mutation_ms={mutation_ms} refresh_ms={} payload_bytes={} payload_encode_ms={payload_ms} changes={:?}",
            start.elapsed().as_millis(),
            payload.len(),
            commit.changes,
        );
    }
    // A sync bookkeeping commit (a `last_used` touch) changes no school
    // record, so it leaves every view that does not read freshness cached.
    let cache = rusqlite::Connection::open(store.paths().store_db())?;
    let touches = std::cell::Cell::new(0);
    let touch = || {
        touches.set(touches.get() + 1);
        cache.execute(
            "UPDATE dataset_state SET last_used=datetime('now', ?1 || ' seconds')",
            [touches.get()],
        )
    };
    for mark in ["cancelled", "class", "exam", "class"] {
        touch()?;
        let start = Instant::now();
        service.mutate_commit(WorkspaceIntent::MarkSession {
            key: key.clone(),
            mark: mark.into(),
        })?;
        let mutation_ms = start.elapsed().as_millis();
        touch()?;
        let start = Instant::now();
        let _ = core.schedule_query(vec![schedule_view()])?;
        println!(
            "after a sync touch: mark {mark} mutation_ms={mutation_ms}, the calendar's read query_ms={}",
            start.elapsed().as_millis()
        );
    }
    Ok(())
}

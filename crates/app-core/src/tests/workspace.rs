use super::*;
use app_local::{backup, store, test_support};

/// What a test reads back around a write: every workspace field
/// (`DataStore::load_reads`) and the commit sequence, which moves only when a
/// commit changed rows.
#[derive(Clone)]
pub(crate) struct ReadBack {
    pub workspace: Arc<Value>,
    pub school: Arc<app_rules::schedule::school_reads::SchoolReads>,
    pub seq: u64,
}

// Only for `unwrap_err`: the fields that tell two reads apart.
impl std::fmt::Debug for ReadBack {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ReadBack")
            .field("seq", &self.seq)
            .finish_non_exhaustive()
    }
}

impl WorkspaceService {
    pub(crate) fn read_back(&self) -> Result<ReadBack, DataError> {
        let (workspace, school) = self.store.load_reads()?;
        Ok(ReadBack {
            workspace,
            school,
            seq: self.store.commit_seq(),
        })
    }

    /// Commits `intent`, then reads back what it left.
    pub(crate) fn apply(&self, intent: WorkspaceIntent) -> Result<ReadBack, DataError> {
        self.commit(intent)?;
        self.read_back()
    }
}

fn service(name: &str) -> WorkspaceService {
    let path = crate::test_support::folder(&format!("isct-workspace-{name}"));
    WorkspaceService::new(DataStore::initialize_dir(path).unwrap().0)
}

/// Settings fields a caller sets without a form (`UpdateSettings` without a baseline).
fn settings_patch(fields: Value) -> WorkspaceIntent {
    WorkspaceIntent::UpdateSettings {
        shown: None,
        edited: fields,
    }
}

/// Adds offerings the catalog publishes as given.
fn add_courses(service: &WorkspaceService, offerings: &[Value]) -> WorkspaceIntent {
    service.store.catalog_upsert_offerings(offerings).unwrap();
    WorkspaceIntent::AddCatalogCourses {
        offering_ids: offerings
            .iter()
            .map(|offering| offering["id"].as_str().unwrap().to_owned())
            .collect(),
    }
}

fn undo_courses(offerings: &[&str]) -> WorkspaceIntent {
    WorkspaceIntent::UndoCatalogCourses {
        offering_ids: offerings.iter().map(|id| (*id).to_owned()).collect(),
    }
}

fn remove_plan(term: &str, course: &str) -> WorkspaceIntent {
    WorkspaceIntent::RemoveCatalogPlans {
        course_ids: vec![course.into()],
        term_id: term.into(),
    }
}

/// Regular entry into the first grade of `stage`.
fn enrolled(stage: study_profile::StudyStage, term: &str) -> StudyEnrollment {
    StudyEnrollment {
        stage,
        entry_kind: study_profile::StudyEntryKind::Regular,
        entry_grade: Some(1),
        admitted_term: term.into(),
    }
}

#[test]
fn settings_forms_opened_on_one_snapshot_do_not_undo_each_other() {
    let service = service("settings-forms");
    let shown = service.read_back().unwrap().workspace["settings"].clone();
    let form = |edit: &dyn Fn(&mut Value)| {
        let mut edited = shown.clone();
        edit(&mut edited);
        WorkspaceIntent::UpdateSettings {
            shown: Some(shown.clone()),
            edited,
        }
    };
    let changed = mutate(
        &service,
        form(&|s| {
            s["appearance"] = json!("dark");
            s["theme"] = json!("paper");
        }),
    );
    assert_eq!(changed.workspace["settings"]["appearance"], "dark");
    // The background theme is a user preference and reads back as stored.
    assert_eq!(changed.workspace["settings"]["theme"], "paper");
    // The second form still shows the old appearance, and keeps it.
    let both = mutate(&service, form(&|s| s["density"] = json!("compact")));
    assert_eq!(both.workspace["settings"]["appearance"], "dark");
    assert_eq!(both.workspace["settings"]["density"], "compact");
    // Theme was absent on opening this same form. Another writer set it.
    assert!(matches!(
        service.apply(form(&|s| s["theme"] = json!("moss"))),
        Err(DataError::Conflict(_))
    ));
}

/// Each synced preference merges as its own record
/// (`approach/cloud-record-merge`).
#[test]
fn two_devices_changing_different_preferences_both_keep_their_change() {
    let phone = service("preferences-phone");
    let mac = service("preferences-mac");
    mutate(
        &phone,
        settings_patch(json!({"notifications": {"classes": false}})),
    );
    mutate(&mac, settings_patch(json!({"theme": "moss"})));
    // Each school page's CSS is a preference of its own too.
    mutate(
        &phone,
        settings_patch(
            json!({"customization": {"sites": {"kyomu": {"css": {"text": "a {}", "base": ""}}}}}),
        ),
    );
    mutate(
        &mac,
        settings_patch(
            json!({"customization": {"sites": {"lms": {"css": {"text": "b {}", "base": ""}}}}}),
        ),
    );
    // Both change the same preference from its default: one change wins on
    // both.
    mutate(
        &phone,
        settings_patch(json!({"customization": {"background": "dawn.png"}})),
    );
    mutate(
        &mac,
        settings_patch(json!({"customization": {"background": "dusk.png"}})),
    );
    let backup = |service: &WorkspaceService| backup::BackupService::new(service.store.clone());
    let from_phone = backup(&phone).snapshot().unwrap();
    let from_mac = backup(&mac).snapshot().unwrap();
    let synced = store::WorkspaceChangeSource::CloudSync;
    backup(&phone).apply(&from_mac, synced).unwrap();
    backup(&mac).apply(&from_phone, synced).unwrap();
    for service in [&phone, &mac] {
        let settings = &service.read_back().unwrap().workspace["settings"];
        assert_eq!(settings["notifications"]["classes"], false);
        assert_eq!(settings["theme"], "moss");
        let sites = &settings["customization"]["sites"];
        assert_eq!(sites["kyomu"]["css"]["text"], "a {}");
        assert_eq!(sites["lms"]["css"]["text"], "b {}");
    }
    let shown = |service: &WorkspaceService| {
        service.read_back().unwrap().workspace["settings"]["customization"]["background"].clone()
    };
    assert_eq!(shown(&phone), shown(&mac));
    let background = |service: &WorkspaceService| {
        service.store.export_document().unwrap()["tables"]["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["key"] == "preference.customization.background")
            .unwrap()["rev"]
            .as_u64()
            .unwrap()
    };
    let merged = background(&phone);
    assert_eq!(background(&mac), merged);
}

#[test]
fn a_form_saves_only_onto_the_row_it_was_opened_on() {
    let service = service("row-revision");
    let save = |editing: Option<EditedRow>, title: &str| {
        service.apply(WorkspaceIntent::SaveEvent {
            draft: json!({"title":title,"room":"","days":[1],"startTime":"10:00","endTime":"11:00"}),
            term_id: "2026-3Q".into(),
            editing,
        })
    };
    // What the editor sends: the event it opened, as the view showed it.
    let opened = |back: &ReadBack| EditedRow::current(&back.workspace["events"][0]).unwrap();
    let created = save(None, "Original").unwrap();
    let edited = save(Some(opened(&created)), "Edited here").unwrap();

    // Another device edited the same revision offline and later; its edit
    // wins the merge without changing its revision.
    let backup = backup::BackupService::new(service.store.clone());
    let mut document = backup.snapshot().unwrap();
    for row in document["tables"]["personal_events"]
        .as_array_mut()
        .unwrap()
    {
        row["title"] = json!("Renamed elsewhere");
        row["updatedAt"] = json!("2030-01-01T00:00:00Z");
        row["updatedBy"] = json!("other-device");
    }
    backup
        .apply(&document, store::WorkspaceChangeSource::CloudSync)
        .unwrap();
    let merged = service.read_back().unwrap();
    assert_eq!(merged.workspace["events"][0]["title"], "Renamed elsewhere");
    let stale = save(Some(opened(&edited)), "Edited on an old form").unwrap_err();
    assert!(matches!(stale, DataError::Conflict(_)));
    assert_eq!(service.read_back().unwrap().seq, merged.seq);

    let saved = save(Some(opened(&merged)), "Edited on the current form").unwrap();
    assert_eq!(
        saved.workspace["events"][0]["title"],
        "Edited on the current form"
    );
    // A form open on an event deleted meanwhile does not bring it back.
    service
        .apply(WorkspaceIntent::DeleteEvent {
            event: opened(&saved),
        })
        .unwrap();
    let deleted = service.read_back().unwrap();
    // Core keeps the row to merge with other devices; a page never gets it.
    assert!(deleted.workspace["events"][0]["deletedAt"].is_string());
    let app_rules::views::query::WorkspaceQueryResult::Records(records) =
        crate::read_models::schedule::query(
            &deleted.workspace,
            &Default::default(),
            app_rules::views::query::WorkspaceQuery::Records {
                fields: vec!["events".into()],
            },
        )
        .unwrap()
    else {
        panic!("records expected")
    };
    assert_eq!(records["events"], json!([]));
    let revived = save(Some(opened(&saved)), "Brought back").unwrap_err();
    assert!(matches!(revived, DataError::Conflict(_)));
    assert_eq!(service.read_back().unwrap().seq, deleted.seq);
}

/// A school site's pages take its styles only while this device's switch for
/// the site is on, which it is not by default. What the person saves stands in
/// the place of the app's, either part on its own, with later versions of the
/// app's merged in; the app's own text, or none, keeps the app's.
#[test]
fn site_styles_reach_a_school_page_only_while_switched_on() {
    use app_rules::{
        school::{site::SchoolSite, styles::SchoolPageCustomization},
        views::preferences::Preference,
    };
    let service = service("site-styles");
    let workspace = || service.read_back().unwrap().workspace;
    let listed = |site| {
        preferences::preferences(&workspace())
            .unwrap()
            .site_styles
            .into_iter()
            .find(|style| style.site == site)
            .map(|style| (style.on, style.edited))
    };
    let pages = |site| service.store.school_page_customization(site).unwrap();
    let source = |site| preferences::site_style_source(&workspace(), site).unwrap();
    let set = |change| {
        mutate(
            &service,
            WorkspaceIntent::SetPreferences {
                changes: vec![change],
            },
        )
    };
    let save = |site, css: &str, js: &str| {
        set(Preference::SiteStyles {
            site,
            css: css.into(),
            js: js.into(),
        })
    };
    let lms = SchoolSite::ScienceLms;
    let built_in = styles::of_site(lms).unwrap();
    assert_eq!(listed(lms), Some((false, false)));
    assert_eq!(source(lms).css, built_in.css);
    // The app has no look for the library's site, so nothing to switch.
    assert_eq!(listed(SchoolSite::Library), None);
    assert_eq!(pages(SchoolSite::Library), Default::default());

    save(lms, "body{zoom:1.1}", built_in.js);
    assert_eq!(listed(lms), Some((false, true)));
    assert_eq!(source(lms).css, "body{zoom:1.1}");
    assert_eq!(source(lms).js, built_in.js);
    // Saved but switched off: nothing reaches the page.
    let off = SchoolPageCustomization {
        styles: Some(false),
        ..Default::default()
    };
    assert_eq!(pages(lms), off);
    set(Preference::SiteStylesOn {
        site: lms,
        on: true,
    });
    let on = SchoolPageCustomization {
        styles: Some(true),
        ..Default::default()
    };
    assert_eq!(
        pages(lms),
        SchoolPageCustomization {
            css: "body{zoom:1.1}".into(),
            ..on.clone()
        }
    );
    // Reset.
    save(lms, "", "");
    assert_eq!(listed(lms), Some((true, false)));
    assert_eq!(pages(lms), on);
    assert_eq!(source(lms).css, built_in.css);

    // Written from an earlier version of the app's, it takes what the app
    // changed since, except where the person had changed the same lines.
    let (first, rest) = built_in.css.split_once('\n').unwrap();
    let (rest, last) = rest.trim_end().rsplit_once('\n').unwrap();
    let written = |first: &str, last: &str| format!("{first}\n{rest}\n{last}\n");
    let stored = json!({
        "text": written("/* mine */", "/* earlier */"),
        "base": written(first, "/* earlier */"),
    });
    mutate(
        &service,
        settings_patch(json!({"customization": {"sites": {"lms": {"css": stored}}}})),
    );
    assert_eq!(source(lms).css, written("/* mine */", last));
    assert_eq!(pages(lms).css, written("/* mine */", last));
    assert_eq!(source(lms).kept, 0);
    let stored = json!({
        "text": written(first, "/* mine */"),
        "base": written(first, "/* earlier */"),
    });
    mutate(
        &service,
        settings_patch(json!({"customization": {"sites": {"lms": {"css": stored}}}})),
    );
    assert_eq!(source(lms).css, written(first, "/* mine */"));
    assert_eq!(source(lms).kept, 1);
    // Saving it again starts from the app's current version.
    save(lms, &source(lms).css, built_in.js);
    assert_eq!(source(lms).kept, 0);
    save(lms, "", "");

    // Each site has its own.
    assert_eq!(listed(SchoolSite::Kyomu), Some((false, false)));
    assert_eq!(pages(SchoolSite::Kyomu), off);
    // Or all of them at once.
    for all in [true, false] {
        set(Preference::AllSiteStylesOn { on: all });
        for site in styles::SITES {
            assert_eq!(listed(site), Some((all, false)));
            assert_eq!(pages(site).styles, Some(all));
        }
    }
}

#[test]
fn core_validates_every_settings_value() {
    let service = service("settings");
    let chosen = mutate(
        &service,
        settings_patch(json!({
            "departmentId": "cs",
            "textSize": "large",
            "dataNoticeAcknowledgedAt": "2026-10-18T10:00:00Z",
            "backgroundNoticeShown": true
        })),
    );
    assert_eq!(chosen.workspace["settings"]["departmentId"], "cs");
    // Storage splits settings by an allowlist; a key missing from it is lost.
    assert_eq!(
        chosen.workspace["settings"]["dataNoticeAcknowledgedAt"],
        "2026-10-18T10:00:00Z"
    );
    assert_eq!(chosen.workspace["settings"]["backgroundNoticeShown"], true);

    // A null clears its field; the others stay.
    let cleared = mutate(&service, settings_patch(json!({"departmentId": null})));
    assert!(cleared.workspace["settings"].get("departmentId").is_none());
    assert_eq!(cleared.workspace["settings"]["textSize"], "large");

    let before = service.read_back().unwrap();
    for patch in [
        json!({"locale": "xx"}),
        json!({"appearance": "blue"}),
        json!({"theme": "neon"}),
        json!({"textSize": "huge"}),
        json!({"contentLanguage": "fr"}),
        json!({"density": 3}),
        json!({"closeWindow": "minimize"}),
        json!({"cloud": {"provider": "dropbox"}}),
        // Only the department table's own ids are stored; readers match exactly.
        json!({"departmentId": "undergraduate:cs"}),
    ] {
        let error = service.apply(settings_patch(patch.clone())).unwrap_err();
        assert!(matches!(error, DataError::InvalidInput(_)), "{patch}");
    }
    for intent in [
        WorkspaceIntent::SetStudyProfile {
            admission_year: Some(1999),
            study_enrollments: Vec::new(),
        },
        WorkspaceIntent::EditAcademicProfile {
            shown: json!({}),
            edited: json!({"admissionYear":1990}),
        },
    ] {
        let error = service.apply(intent).unwrap_err();
        assert!(matches!(error, DataError::InvalidInput(_)));
    }
    assert!(matches!(
        service
            .store
            .put_workspace_setting("devicePreferences", json!({"locale":"xx"})),
        Err(DataError::InvalidInput(_))
    ));
    assert_eq!(service.read_back().unwrap().seq, before.seq);
    let mut invalid_periods = periods::default_teaching_periods();
    invalid_periods[1].start_time = "08:00".into();
    let mut profile = before.workspace["academicProfile"].clone();
    profile["teachingPeriods"] = serde_json::to_value(invalid_periods).unwrap();
    let error = service
        .apply(WorkspaceIntent::EditAcademicProfile {
            shown: before.workspace["academicProfile"].clone(),
            edited: profile,
        })
        .unwrap_err();
    assert!(matches!(error, DataError::InvalidInput(_)));
    assert_eq!(service.read_back().unwrap().seq, before.seq);
    let year = mutate(
        &service,
        WorkspaceIntent::SetStudyProfile {
            admission_year: Some(2024),
            study_enrollments: Vec::new(),
        },
    );
    assert_eq!(year.workspace["academicProfile"]["admissionYear"], 2024);

    // The close prompt remembers a choice as a device preference that cloud
    // sync never carries.
    let remembered = mutate(
        &service,
        settings_patch(json!({"closeWindow": "background"})),
    );
    assert_eq!(
        remembered.workspace["settings"]["closeWindow"],
        "background"
    );
    assert_eq!(remembered.workspace["settings"]["textSize"], "large");
    assert_eq!(
        service.store.device_preference("/closeWindow").unwrap(),
        Some(json!("background"))
    );
}

#[test]
fn study_profile_and_calendar_edits_preserve_the_other_profile_fields() {
    use app_rules::workspace::study_profile::StudyStage::{Master, Undergraduate};
    let service = service("study-profile");
    let profile = json!({
        "name":"My program",
        "admissionYear":2024,
        "studyEnrollments":[],
        "teachingPeriods":app_rules::workspace::periods::default_teaching_periods(),
        "gradePath":[{"grade":"B2","academicYear":2025}],
        "years":[{"academicYear":2026,"quarterStarts":{
            "1Q":"2026-04-01","2Q":"2026-06-01","3Q":"2026-10-01","4Q":"2026-12-01"
        }}]
    });
    service
        .store
        .put_workspace_setting("academicProfile", profile.clone())
        .unwrap();
    let old = service.read_back().unwrap();
    assert_eq!(
        old.workspace["academicProfile"]["studyEnrollments"],
        json!([])
    );

    let saved = run(
        &service,
        WorkspaceIntent::SetStudyProfile {
            admission_year: Some(2024),
            study_enrollments: vec![
                enrolled(Undergraduate, "2024-1Q"),
                enrolled(Master, "2028-1Q"),
            ],
        },
    )
    .unwrap();
    assert_eq!(saved["academicProfile"]["name"], profile["name"]);
    assert_eq!(saved["academicProfile"]["gradePath"], profile["gradePath"]);
    assert_eq!(saved["academicProfile"]["years"], profile["years"]);
    assert_eq!(
        saved["academicProfile"]["studyEnrollments"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        saved["academicProfile"]["teachingPeriods"],
        profile["teachingPeriods"]
    );
    // A profile form opened before the study history was saved writes only
    // the fields it changed.
    let profile_form = |edit: &dyn Fn(&mut Value)| {
        let shown = old.workspace["academicProfile"].clone();
        let mut edited = shown.clone();
        edit(&mut edited);
        WorkspaceIntent::EditAcademicProfile { shown, edited }
    };
    let calendar = run(
        &service,
        profile_form(&|profile| {
            profile["name"] = json!("Renamed program");
            profile["teachingPeriods"] = Value::Null;
        }),
    )
    .unwrap();
    assert_eq!(
        calendar["academicProfile"]["studyEnrollments"],
        saved["academicProfile"]["studyEnrollments"],
    );
    assert_eq!(
        periods::teaching_periods(&calendar).unwrap(),
        periods::default_teaching_periods()
    );
    // A field changed since the form opened is not overwritten.
    let error = service
        .apply(profile_form(&|profile| {
            profile["name"] = json!("Another name")
        }))
        .unwrap_err();
    assert!(matches!(error, DataError::Conflict(_)));
}

#[test]
fn invalid_study_history_is_rejected_atomically() {
    use app_rules::workspace::study_profile::StudyStage::{Master, Undergraduate};
    let service = service("invalid-study-profile");
    let before = service.read_back().unwrap();
    for study_enrollments in [
        vec![enrolled(Undergraduate, "2026-spring")],
        vec![
            enrolled(Undergraduate, "2026-1Q"),
            enrolled(Master, "2026-1Q"),
        ],
    ] {
        let error = service
            .apply(WorkspaceIntent::SetStudyProfile {
                admission_year: Some(2026),
                study_enrollments,
            })
            .unwrap_err();
        assert!(matches!(error, DataError::StudyProfile(_)));
        assert_eq!(service.read_back().unwrap().seq, before.seq);
    }
}

#[test]
fn weekly_events_are_normalized_validated_atomically_and_copied() {
    let service = service("event-validation");
    // Fields of the old one-date and conflict-toggle editor are dropped.
    let saved = service
        .apply(WorkspaceIntent::SaveEvent {
            draft: json!({
                "title":" Lab meeting ", "days":[3,1,3], "startTime":"13:30",
                "endTime":"15:10", "date":"2026-10-14", "blocking":true
            }),
            term_id: "2026-3Q".into(),
            editing: None,
        })
        .unwrap();
    let event = &saved.workspace["events"][0];
    assert_eq!(event["title"], "Lab meeting");
    assert_eq!(event["room"], "");
    assert_eq!(event["days"], json!([1, 3]));
    assert_eq!(event["termId"], "2026-3Q");
    assert!(event.get("date").is_none() && event.get("blocking").is_none());
    // Without a choice Core picks a palette colour by title and stores it.
    let color = event["color"].as_str().unwrap();
    assert!(colors::COURSE_PALETTE.contains(&color));
    assert_eq!(color, colors::event_color(None, "Lab meeting"));

    for draft in [
        json!({"title":"Missing required event fields"}),
        json!({"title":"No days", "days":[], "startTime":"13:30", "endTime":"15:10"}),
        json!({"title":"Day eight", "days":[8], "startTime":"13:30", "endTime":"15:10"}),
        json!({"title":"Backwards", "days":[1], "startTime":"15:10", "endTime":"13:30"}),
        json!({"title":"  ", "days":[1], "startTime":"13:30", "endTime":"15:10"}),
        json!({"title":"Red", "days":[1], "startTime":"13:30", "endTime":"15:10", "color":"red"}),
    ] {
        let before = service.read_back().unwrap();
        let error = service
            .apply(WorkspaceIntent::SaveEvent {
                draft,
                term_id: "2026-3Q".into(),
                editing: None,
            })
            .unwrap_err();
        assert!(matches!(error, DataError::InvalidInput(_)));
        assert_eq!(service.read_back().unwrap().seq, before.seq);
    }

    let copied = service
        .apply(WorkspaceIntent::CopyEvents {
            from_term_id: "2026-3Q".into(),
            term_id: "2026-4Q".into(),
        })
        .unwrap();
    let events = copied.workspace["events"].as_array().unwrap();
    assert_eq!(events.len(), 2);
    let copy = events
        .iter()
        .find(|row| row["termId"] == "2026-4Q")
        .unwrap();
    assert_ne!(copy["id"], event["id"]);
    assert_eq!(
        (&copy["title"], &copy["days"], &copy["color"]),
        (&event["title"], &event["days"], &event["color"])
    );

    // A quarter without weekly events has nothing to copy.
    let error = service
        .apply(WorkspaceIntent::CopyEvents {
            from_term_id: "2026-2Q".into(),
            term_id: "2026-4Q".into(),
        })
        .unwrap_err();
    assert!(matches!(error, DataError::InvalidInput(_)));
}

#[test]
fn exam_corrections_keep_only_changed_fields_so_source_refreshes_still_arrive() {
    use app_local::{
        ingest::subscriptions::apply_exam_feed,
        test_support::{exams, science},
    };
    let service = service("exam-association");
    let added = mutate(&service, add_courses(&service, &[science("202602425")]));
    let course_id = id_where(&added, "offeringId", "202602425");
    let publish = |raw| {
        let published = exams(raw);
        service
            .store
            .write(None, |tx| apply_exam_feed(tx, &published))
            .unwrap();
    };
    publish(include_str!(
        "../../tests/fixtures/schedule/earlier-exams.json"
    ));
    let first = "reference:exams:2026:undergraduate:3q:2026-3Q-undergraduate-CSC.T261-final";
    let second = "reference:exams:2026:undergraduate:3q:2026-3Q-undergraduate-LAH.T207-final";
    let view = |snapshot: &ReadBack, key: &str| {
        app_rules::schedule::exams::exam_views(&snapshot.workspace, &snapshot.school, "2026-3Q")
            .into_iter()
            .find(|exam| exam.key == key)
            .unwrap()
    };
    let stored = |snapshot: &ReadBack| {
        snapshot.workspace["scheduleOverrides"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["deletedAt"].is_null() && row["targetKey"] == second)
            .cloned()
            .collect::<Vec<_>>()
    };
    let link = |key: &str, course: Option<&str>| WorkspaceIntent::LinkExam {
        exam_key: key.into(),
        course_id: course.map(Into::into),
    };
    // Only the room, or with none a reset of every field.
    let edit_room = |room: Option<&str>| WorkspaceIntent::EditExam {
        exam_key: second.into(),
        date: None,
        start_time: None,
        end_time: None,
        room: room.map(Into::into),
        if_changed: false,
    };
    let mark = |mark: &str| WorkspaceIntent::MarkSession {
        key: second.into(),
        mark: mark.into(),
    };
    let before = mutate(&service, link(first, Some(&course_id)));
    // Linking reports the course's other exam but no longer blocks.
    let preview = app_rules::schedule::exams::exam_association(
        &before.workspace,
        &before.school,
        second,
        Some(&course_id),
    )
    .unwrap();
    assert_eq!(preview.conflicts.len(), 1);
    let linked = mutate(&service, link(second, Some(&course_id)));
    let rows = stored(&linked);
    assert_eq!(rows.len(), 1);
    for field in ["date", "startTime", "endTime", "periods", "room"] {
        assert!(rows[0].get(field).is_none(), "a link froze {field}");
    }
    let exam = view(&linked, second);
    assert_eq!(exam.course_id.as_deref(), Some(course_id.as_str()));
    assert!(!exam.auto_linked && !exam.edited);
    assert_eq!(
        course_detail::course_detail(&linked.workspace, &linked.school, &course_id)
            .exams
            .len(),
        2
    );

    assert_eq!(exam.room, "W8E-101");
    // The form submits every field; only the room differs from the source.
    let exam = view(&service.read_back().unwrap(), second);
    let edited = mutate(
        &service,
        WorkspaceIntent::EditExam {
            exam_key: second.into(),
            date: Some(exam.date.clone()),
            start_time: exam.start_time.clone(),
            end_time: exam.end_time.clone(),
            room: Some("Personal room".into()),
            if_changed: false,
        },
    );
    let row = &stored(&edited)[0];
    assert_eq!(row["room"], "Personal room");
    assert_eq!(row["courseId"], course_id.as_str());
    assert!(row.get("date").is_none() && row.get("startTime").is_none());
    assert_eq!(view(&edited, second).periods, Some([1, 2]));

    publish(include_str!(
        "../../tests/fixtures/schedule/published-exams.json"
    ));
    let refreshed = view(&service.read_back().unwrap(), second);
    assert_eq!(
        (
            refreshed.date.as_str(),
            refreshed.room.as_str(),
            refreshed.edited
        ),
        ("2026-11-30", "Personal room", true)
    );
    assert_eq!(refreshed.source.room, "W8E-308");
    assert!(refreshed.conflict.is_some());
    // The form saved again with what it shows, for another reason (its
    // course link), is no edit: the published change is not settled as the
    // person's own. Changed values still save.
    let shown = |room: &str| WorkspaceIntent::EditExam {
        exam_key: second.into(),
        date: Some(refreshed.date.clone()),
        start_time: refreshed.start_time.clone(),
        end_time: refreshed.end_time.clone(),
        room: Some(room.into()),
        if_changed: true,
    };
    let before = service.read_back().unwrap();
    let same = mutate(&service, shown("Personal room"));
    assert_eq!(stored(&same), stored(&before));
    let moved = mutate(&service, shown("Another room"));
    assert_eq!(view(&moved, second).room, "Another room");
    mutate(&service, shown("Personal room"));

    let original = service.read_back().unwrap();
    for (date, start, end) in [
        ("2026-02-30", None, None),
        ("2026-11-30", Some("13:30"), None),
        ("2026-11-30", Some("25:00"), Some("26:00")),
        ("2026-11-30", Some("13:30"), Some("10:30")),
    ] {
        assert!(service
            .apply(WorkspaceIntent::EditExam {
                exam_key: second.into(),
                date: Some(date.into()),
                start_time: start.map(Into::into),
                end_time: end.map(Into::into),
                room: None,
                if_changed: false,
            })
            .is_err());
        assert_eq!(service.read_back().unwrap().seq, original.seq);
    }

    // Reset keeps the link; choosing the matched course stores nothing.
    let reset = mutate(&service, edit_room(None));
    let exam = view(&reset, second);
    assert_eq!(exam.course_id.as_deref(), Some(course_id.as_str()));
    assert!(!exam.edited);
    // Deleting a published exam from the schedule unlinks it from the course.
    let unlinked = mutate(
        &service,
        WorkspaceIntent::RemoveExam {
            exam_key: first.into(),
        },
    );
    assert_eq!(view(&unlinked, first).course_id, None);
    let cleared = mutate(&service, link(second, None));
    // Unlinking an exam nothing matches is its automatic state: the row goes.
    assert!(stored(&cleared).is_empty());
    assert_eq!(view(&cleared, second).course_id, None);

    // A right-click mark is one more field of the same override, so a later
    // schedule edit keeps it and marking the source kind removes it again.
    let commit = service.commit(mark("cancelled")).unwrap();
    let marked = service.read_back().unwrap();
    assert_eq!(view(&marked, second).status, "cancelled");
    // The desktop window hears only what the mark changed, at the commit
    // it reads back.
    assert_eq!(commit.changes, [WorkspaceChange::Calendar]);
    assert_eq!(commit.seq, marked.seq);
    let edited = mutate(&service, edit_room(Some("Mark room")));
    assert_eq!(view(&edited, second).mark.as_deref(), Some("cancelled"));
    // Undo puts the record back as the last mark found it: the source kind
    // drops the mark, and undoing that brings back the mark and the room.
    mutate(&service, mark("exam"));
    let undone = mutate(
        &service,
        WorkspaceIntent::UndoMarkSession { key: second.into() },
    );
    let exam = view(&undone, second);
    assert_eq!(
        (exam.status.as_str(), exam.room.as_str()),
        ("cancelled", "Mark room")
    );
    // Only the last mark can be undone, and only once.
    assert!(service
        .commit(WorkspaceIntent::UndoMarkSession { key: second.into() })
        .is_err());
    mutate(&service, edit_room(None));
    let restored = mutate(&service, mark("exam"));
    assert!(stored(&restored).is_empty());
    assert_eq!(view(&restored, second).status, "scheduled");

    // Both personal links follow the course's plan.
    for key in [first, second] {
        mutate(&service, link(key, Some(&course_id)));
    }
    let removed = mutate(&service, remove_plan("2026-3Q", &course_id));
    assert_eq!(view(&removed, first).course_id, None);
    assert_eq!(view(&removed, second).course_id, None);
    let choices = app_rules::schedule::exams::exam_association(
        &removed.workspace,
        &removed.school,
        second,
        None,
    )
    .unwrap();
    assert!(choices.courses.iter().all(|course| course.id != course_id));
    assert!(matches!(
        service.apply(link(second, Some(&course_id))),
        Err(DataError::InvalidInput(_))
    ));
    let replanned = mutate(&service, add_courses(&service, &[science("202602425")]));
    for key in [first, second] {
        assert_eq!(
            view(&replanned, key).course_id.as_deref(),
            Some(course_id.as_str())
        );
    }
}

/// The course form asks Core what saving would refuse (`CourseCheck`): the
/// first meeting at fault and why, by the rule saving applies.
#[test]
fn a_course_form_is_judged_as_saving_judges_it() {
    let service = service("course-check");
    let original = service.read_back().unwrap();
    let meeting = |periods: Value, start: &str, end: &str| json!({"days":[1],"periods":periods,"startTime":start,"endTime":end,"room":""});
    let check = |meetings: Vec<Value>| {
        checks::course_check(&serde_json::from_value::<Vec<_>>(json!(meetings)).unwrap())
    };
    let save = |meetings: Vec<Value>| {
        service.apply(WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Seminar","meetings":meetings}),
            term_id: "2026-3Q".into(),
            editing: None,
        })
    };
    let fine = vec![
        meeting(json!([1, 2]), "08:50", "10:30"),
        meeting(json!([]), "18:00", "19:00"),
    ];
    assert_eq!(check(fine.clone()).problem, None);
    for (meetings, problem) in [
        (
            vec![fine[0].clone(), meeting(json!([]), "19:00", "18:00")],
            checks::MeetingProblem::Times,
        ),
        (
            vec![fine[0].clone(), meeting(json!([1, 3]), "08:50", "12:25")],
            checks::MeetingProblem::Periods,
        ),
    ] {
        let judged = check(meetings.clone());
        assert_eq!((judged.problem, judged.meeting), (Some(problem), Some(1)));
        assert!(save(meetings).is_err());
        assert_eq!(service.read_back().unwrap().seq, original.seq);
    }
    assert!(save(fine).is_ok());
}

pub(crate) fn mutate(service: &WorkspaceService, intent: WorkspaceIntent) -> ReadBack {
    service.apply(intent).unwrap()
}

fn course<'a>(snapshot: &'a ReadBack, id: &str) -> &'a Value {
    snapshot.workspace["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|course| course["id"] == id)
        .unwrap()
}

/// The id of the course whose `field` is `value`.
fn id_where(snapshot: &ReadBack, field: &str, value: &str) -> String {
    let courses = snapshot.workspace["courses"].as_array().unwrap();
    let course = courses.iter().find(|course| course[field] == value);
    course.unwrap()["id"].as_str().unwrap().to_owned()
}

/// CSC.T364 as the catalog publishes it.
fn systems() -> Value {
    json!({
        "id":"202600002", "year":2026, "quarters":["3Q"],
        "code":"CSC.T364", "title":{"en":"Systems"},
        "instructors":[{"en":"Teacher One"}],
        "syllabusUrl":"https://syllabus.s.isct.ac.jp/courses/202600002",
        "credits":{"lecture":2,"exercise":0,"lab":0},
        "instructionLanguage":"ja", "format":{"kinds":["lecture"]}, "media":{},
        "academicUnit":{}, "intensive":false, "fetchedAt":{},
        "schedule":[{"kind":"weekly","day":1,"periods":[1,2]}]
    })
}

/// A phone and a Mac each made an override row for one course, and sync
/// brought the phone's into the Mac without its key columns. Marks made on
/// the Mac then went to the Mac's own row while the course read the phone's
/// (the first by id): the toast said the lesson was recorded and the rail
/// never moved.
#[test]
fn a_lesson_mark_shows_after_sync_brings_another_devices_override_row() {
    let add = |service: &WorkspaceService| {
        let added = mutate(service, add_courses(service, &[systems()]));
        id_where(&added, "offeringId", "202600002")
    };
    let mark = |service: &WorkspaceService, course_id: &str, occurrence: &str, section_id| {
        mutate(
            service,
            WorkspaceIntent::RecordLesson {
                course_id: course_id.into(),
                occurrence: occurrence.into(),
                section_id,
            },
        )
    };
    let last_mark = |snapshot: &ReadBack, course_id: &str| {
        course(snapshot, course_id)["overrides"]["lessonLog"]
            .as_array()
            .and_then(|log| log.last())
            .cloned()
            .unwrap()
    };
    let phone = service("lesson-mark-phone");
    let mac = service("lesson-mark-mac");
    // Each device has its own id for the course; sync maps rows by its key.
    mark(&phone, &add(&phone), "2026-10-05T08:50:00+09:00", 101);
    let course_id = add(&mac);
    mark(&mac, &course_id, "2026-10-12T08:50:00+09:00", 102);
    mac.store
        .merge_cloud_data(
            &phone.store.export_document().unwrap(),
            store::WorkspaceChangeSource::CloudSync,
        )
        .unwrap();
    // Independently created overrides share one synced identity.
    assert_eq!(
        mac.store
            .user_rows("course_overrides")
            .unwrap()
            .iter()
            .filter(|row| row.get("deletedAt").is_none())
            .count(),
        1
    );
    assert_eq!(
        last_mark(&mac.read_back().unwrap(), &course_id)["sectionId"],
        102
    );

    let marked = mark(&mac, &course_id, "2026-10-19T08:50:00+09:00", 103);
    let latest = last_mark(&marked, &course_id);
    assert_eq!(latest["occurrence"], "2026-10-19T08:50:00+09:00");
    assert_eq!(latest["sectionId"], 103);

    // A device whose only override row came from sync renames the course
    // from the form it opened: the save checks and changes that row, the
    // one the form showed, instead of finding none ("actual rev 0").
    let tablet = service("lesson-mark-tablet");
    let tablet_course = add(&tablet);
    tablet
        .store
        .merge_cloud_data(
            &phone.store.export_document().unwrap(),
            store::WorkspaceChangeSource::CloudSync,
        )
        .unwrap();
    let opened = tablet.read_back().unwrap();
    let mut competing = phone.store.export_document().unwrap();
    // These aliases counted edits independently. A larger revision on the
    // older physical row must not displace the most recently edited one.
    let mut old_id = competing["tables"]["course_overrides"][0].clone();
    old_id["rev"] = 50.into();
    old_id["updatedAt"] = "2000-01-01T00:00:00Z".into();
    let row = &mut competing["tables"]["course_overrides"][0];
    row["id"] = "other-physical-overlay".into();
    row["updatedAt"] = "invalid".into();
    assert!(backup::BackupService::validate(&competing).is_err());
    competing["tables"]["course_overrides"][0]["updatedAt"] = "2099-01-01T00:00:00Z".into();
    competing["tables"]["course_overrides"]
        .as_array_mut()
        .unwrap()
        .push(old_id);
    tablet
        .store
        .merge_cloud_data(&competing, store::WorkspaceChangeSource::CloudSync)
        .unwrap();
    let stale = WorkspaceIntent::SaveCourse {
        draft: json!({"title":"stale"}),
        term_id: "2026-3Q".into(),
        editing: Some(EditedRow::current(course(&opened, &tablet_course)).unwrap()),
    };
    assert!(matches!(tablet.apply(stale), Err(DataError::Conflict(_))));
    let opened = tablet.read_back().unwrap();
    let renamed = mutate(
        &tablet,
        WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Renamed","instructor":"Teacher One","color":"#123456"}),
            term_id: "2026-3Q".into(),
            editing: Some(EditedRow::current(course(&opened, &tablet_course)).unwrap()),
        },
    );
    assert_eq!(
        course(&renamed, &tablet_course)["overrides"]["title"],
        "Renamed"
    );
    assert_eq!(
        course(&renamed, &tablet_course)["overrides"]["lessonLog"][0]["sectionId"],
        101
    );
    let rows = tablet.store.user_rows("course_overrides").unwrap();
    assert!(rows
        .iter()
        .any(|row| row["id"] == "other-physical-overlay" && row["title"] == "Renamed"));
}

#[test]
fn course_edits_merge_into_one_overlay_and_batch_credits_reach_every_course() {
    let service = service("course-overlay");
    let added = mutate(&service, add_courses(&service, &[systems()]));
    let catalog_id = id_where(&added, "offeringId", "202600002");
    let manual = mutate(
        &service,
        WorkspaceIntent::SaveCourse {
            draft: json!({"code":"X.1","title":"Own","instructor":"Me","credits":1,"meetings":[]}),
            term_id: "2026-3Q".into(),
            editing: None,
        },
    );
    let manual_id = id_where(&manual, "title", "Own");

    // The editor opened on the catalog course writes its overlay row.
    let rename = |title: &str| WorkspaceIntent::SaveCourse {
        draft: json!({"title":title,"instructor":"Teacher A","color":"#123456"}),
        term_id: "2026-3Q".into(),
        editing: Some(EditedRow::current(course(&added, &catalog_id)).unwrap()),
    };
    let renamed = mutate(&service, rename("Renamed"));
    // A second editor opened on the same course before that save is stale.
    let error = service.apply(rename("Renamed twice")).unwrap_err();
    assert!(matches!(error, DataError::Conflict(_)));
    assert_eq!(service.read_back().unwrap().seq, renamed.seq);
    let marked = mutate(
        &service,
        WorkspaceIntent::RecordLesson {
            course_id: catalog_id.clone(),
            occurrence: "2026-10-05T08:50:00+09:00".into(),
            section_id: 3,
        },
    );
    let overrides = &course(&marked, &catalog_id)["overrides"];
    assert_eq!(overrides["title"], "Renamed");
    assert_eq!(overrides["color"], "#123456");
    assert_eq!(overrides["lessonLog"][0]["sectionId"], 3);
    // Any class takes a lesson; the same class written in another offset
    // replaces its mark; taking one back leaves the others; and the list read
    // before a change (`CourseContent.marks`) is what Undo puts back.
    let lesson_log =
        |snapshot: &ReadBack| course(snapshot, &catalog_id)["overrides"]["lessonLog"].clone();
    let marks_of = |snapshot: &ReadBack| -> Vec<lesson_plan::LessonAnchor> {
        serde_json::from_value(lesson_log(snapshot)).unwrap()
    };
    let original = marks_of(&marked);
    let set = |occurrence: &str, section_id| WorkspaceIntent::RecordLesson {
        course_id: catalog_id.clone(),
        occurrence: occurrence.into(),
        section_id,
    };
    mutate(&service, set("2026-10-12T08:50:00+09:00", 4));
    let replaced = mutate(&service, set("2026-10-04T23:50:00Z", 5));
    assert_eq!(
        lesson_log(&replaced),
        json!([
            {"occurrence":"2026-10-12T08:50:00+09:00","sectionId":4},
            {"occurrence":"2026-10-04T23:50:00Z","sectionId":5}
        ])
    );
    let before = marks_of(&replaced);
    let removed = mutate(
        &service,
        WorkspaceIntent::RemoveLessonMark {
            course_id: catalog_id.clone(),
            occurrence: "2026-10-12T08:50:00+09:00".into(),
        },
    );
    assert_eq!(
        lesson_log(&removed),
        json!([{"occurrence":"2026-10-04T23:50:00Z","sectionId":5}])
    );
    let set_all = |marks| WorkspaceIntent::SetLessonMarks {
        course_id: catalog_id.clone(),
        marks,
    };
    assert_eq!(
        lesson_log(&mutate(&service, set_all(Vec::new()))),
        json!([])
    );
    assert_eq!(marks_of(&mutate(&service, set_all(before))).len(), 2);
    let bad = lesson_plan::LessonAnchor {
        occurrence: "2026-10-12".into(),
        section_id: 1,
    };
    assert!(service.apply(set_all(vec![bad])).is_err());
    assert_eq!(marks_of(&mutate(&service, set_all(original))).len(), 1);

    // Removing a personal plan for the same identity preserves the manually
    // created course and its own timetable placement.
    service
        .store
        .put_user_record(
            "plan_items",
            json!({
                "kind":"plan-item", "courseId":manual_id, "termId":"2026-3Q", "state":"planned"
            }),
        )
        .unwrap();
    let removed = mutate(&service, remove_plan("2026-3Q", &manual_id));
    assert!(!rows(&removed.workspace, "planItems")
        .unwrap()
        .any(|row| row["courseId"] == manual_id && is_live(row)));
    assert!(occurrence::scheduled_courses(&removed.workspace, "2026-3Q")
        .iter()
        .any(|course| course.meta.id == manual_id && course.instructor == "Me"));
    let deleted = mutate(
        &service,
        WorkspaceIntent::DeleteCourseBatch {
            courses: vec![EditedRow::current(course(&removed, &manual_id)).unwrap(); 2],
        },
    );
    assert!(
        !occurrence::scheduled_courses(&deleted.workspace, "2026-3Q")
            .iter()
            .any(|course| course.meta.id == manual_id)
    );
}

#[test]
fn catalog_course_preserves_localized_fields_credits_rooms_and_long_period_ranges() {
    let service = service("catalog-course");
    let courses = ["202602375", "202602377"].map(test_support::science);
    mutate(&service, add_courses(&service, &courses));
    let switched = service
        .commit(settings_patch(json!({"contentLanguage": "ja"})))
        .unwrap();
    assert_eq!(switched.changes, [WorkspaceChange::Settings]);
    let japanese = service.read_back().unwrap();
    let rows = japanese.workspace["courses"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for title in ["集合と位相第二", "代数系"] {
        assert!(rows.iter().any(|course| course["title"] == title));
    }
    let english = mutate(&service, settings_patch(json!({"contentLanguage": "en"})));
    let algebra = english.workspace["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["title"] == "Algebra")
        .unwrap();
    assert!(algebra["instructor"]
        .as_str()
        .unwrap()
        .contains("Shunsuke Tsuchioka"));
    assert_eq!(algebra["credits"], 3.0);
    assert_eq!(algebra["creditSplit"]["exercise"], 1.0);
    let monday = &algebra["meetings"][0];
    assert_eq!(monday["startTime"], "13:30");
    assert_eq!(monday["endTime"], "17:05");
    assert_eq!(monday["room"], "W8E-307");
}

#[test]
fn subscription_toggle_is_one_checked_intent() {
    use app_rules::freshness::reference::{followed, PUBLIC_INDEX, REFERENCE_KINDS};

    let service = service("subscription");
    service
        .commit(WorkspaceIntent::SetStudyProfile {
            admission_year: Some(2024),
            study_enrollments: Vec::new(),
        })
        .unwrap();
    let edit = |kind: &str, enabled| WorkspaceIntent::SetSubscription {
        subscription_kind: kind.into(),
        enabled,
    };
    for kind in REFERENCE_KINDS {
        let off = service.apply(edit(kind, false)).unwrap();
        let row = off.workspace["subscriptions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["kind"] == kind)
            .unwrap();
        assert_eq!(row["id"], format!("subscription:public:{kind}"));
        assert_eq!(row["enabled"], false);
        // 1.4.2 rejects a synced row without it (slotledger n5v4q6).
        assert_eq!(row["url"], PUBLIC_INDEX);
        assert!(!followed(&off.workspace).iter().any(|(k, _)| k == kind));

        let on = service.apply(edit(kind, true)).unwrap();
        assert!(followed(&on.workspace).iter().any(|(k, _)| k == kind));
    }

    let error = service.apply(edit("unknown", false)).unwrap_err();
    assert!(matches!(error, DataError::InvalidInput(_)));
}

/// A task of the person's own; a new store has none.
fn add_export_task(service: &WorkspaceService) {
    service
        .store
        .put_user_record(
            "scheduled_tasks",
            json!({"id":"backup","name":"Backup","action":"export",
                "schedule":"RRULE:FREQ=DAILY;BYHOUR=3;BYMINUTE=0","enabled":true}),
        )
        .unwrap();
}

#[test]
fn background_ingest_and_bookkeeping_do_not_conflict_with_user_edits() {
    let service = service("ingest-revision");
    add_export_task(&service);
    let before = service.read_back().unwrap();
    // A school ingest and a scheduler run land between the person's
    // snapshot and their edit.
    service
        .store
        .catalog_upsert_offerings(&[json!({
            "id":"202600009", "year":2026, "quarters":["3Q"], "code":"X.9",
            "title":{"en":"Ingested"}, "instructors":[], "instructionLanguage":"en",
            "format":{"kinds":["lecture"]}, "media":{},
            "credits":{"lecture":1.0,"exercise":0.0,"lab":0.0}, "schedule":[],
            "academicUnit":{"en":"Unit"}, "intensive":false,
            "syllabusUrl":"https://example.invalid/202600009", "fetchedAt":{}
        })])
        .unwrap();
    let mut task = service.store.user_rows("scheduled_tasks").unwrap()[0].clone();
    let rev = task["rev"].as_u64();
    task["lastRunAt"] = json!("2026-10-14T00:00:00Z");
    task["lastResult"] = json!("Done");
    service
        .store
        .put_user_record_checked(
            "scheduled_tasks",
            task,
            store::WorkspaceChangeSource::UserIntent,
            rev,
        )
        .unwrap();
    let ingested = service.read_back().unwrap();
    assert!(ingested.seq > before.seq);

    let stale_task = &before.workspace["scheduledTasks"][0];
    let toggled = service
        .apply(WorkspaceIntent::SetScheduledTaskEnabled {
            task_id: stale_task["id"].as_str().unwrap().to_owned(),
            enabled: !stale_task["enabled"].as_bool().unwrap(),
        })
        .unwrap();
    let saved = toggled.workspace["scheduledTasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|task| task["id"] == stale_task["id"])
        .unwrap();
    assert_eq!(saved["enabled"], !stale_task["enabled"].as_bool().unwrap());
    assert_eq!(saved["lastResult"], "Done");
}

#[test]
fn calendar_exception_metadata_and_unique_date_are_core_owned() {
    let service = service("calendar-exception");
    let created = service
            .apply(WorkspaceIntent::SaveCalendarException {
                    draft: json!({"date":"2026-10-13","type":"replacement","replacementDay":2,"label":" Tuesday classes "}),
                    editing: None,
                })
            .unwrap();
    let row = &created.workspace["exceptions"][0];
    assert!(row["id"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(row["rev"], 1);
    assert_eq!(row["label"], "Tuesday classes");

    let error = service
        .apply(WorkspaceIntent::SaveCalendarException {
            draft: json!({"date":"2026-10-13","type":"holiday","label":"Duplicate"}),
            editing: None,
        })
        .unwrap_err();
    assert!(matches!(error, DataError::InvalidInput(_)));
    assert_eq!(service.read_back().unwrap().seq, created.seq);
}

fn run(service: &WorkspaceService, intent: WorkspaceIntent) -> Result<Value, DataError> {
    service
        .apply(intent)
        .map(|snapshot| Value::clone(&snapshot.workspace))
}

fn offering(id: &str, code: &str, quarters: &[&str]) -> Value {
    json!({
        "id":id, "year":2026, "quarters":quarters, "code":code,
        "title":{"en":code}, "instructors":[], "credits":{"lecture":2,"exercise":0,"lab":0},
        "instructionLanguage":"en", "format":{"kinds":["lecture"]}, "media":{},
        "academicUnit":{}, "intensive":false, "fetchedAt":{},
        "schedule":[{"kind":"weekly","day":1,"periods":[1,2],"room":{"en":"W1"}}],
        "syllabusUrl":format!("https://syllabus.s.isct.ac.jp/courses/{id}")
    })
}

#[test]
fn the_empty_quarter_on_screen_can_be_removed() {
    let service = service("remove-shown-term");
    let before = service.read_back().unwrap();
    let today = before.workspace["currentTerm"].clone();
    for id in ["0000-1Q", "0999-1Q", "2026-01Q", "+2026-1Q", "2026-5Q"] {
        let term_id = id.to_owned();
        assert!(matches!(
            service.commit(WorkspaceIntent::AddTerm { term_id }),
            Err(DataError::InvalidInput(_))
        ));
        assert!(matches!(
            service.commit(WorkspaceIntent::SelectTerm { term_id: id.into() }),
            Err(DataError::InvalidInput(_))
        ));
    }
    assert_eq!(service.read_back().unwrap().seq, before.seq);
    let added = mutate(
        &service,
        WorkspaceIntent::AddTerm {
            term_id: "2030-1Q".into(),
        },
    );
    assert_eq!(added.workspace["selectedTerm"], "2030-1Q");
    // The bar offers removal only on the quarter on screen.
    let removed = mutate(
        &service,
        WorkspaceIntent::RemoveTerm {
            term_id: "2030-1Q".into(),
        },
    );
    assert!(!removed.workspace["terms"]
        .as_array()
        .unwrap()
        .contains(&json!("2030-1Q")));
    assert_eq!(removed.workspace["selectedTerm"], today);
}

#[test]
fn overview_recovers_an_unreadable_saved_quarter_without_a_calendar() {
    use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
    let service = service("legacy-term");
    // An older AddTerm wrote both rows. Today's write checks reject them.
    service
        .store
        .test_connection()
        .execute_batch(
            "UPDATE settings SET value = json_quote('0999-1Q') WHERE key = 'selectedTerm';
             UPDATE settings SET value = json_array('0999-1Q', '2026-3Q') WHERE key = 'terms';",
        )
        .unwrap();
    let current = service.read_back().unwrap();
    let overview = |term: &str| {
        crate::read_models::schedule::query(
            &current.workspace,
            &current.school,
            WorkspaceQuery::WorkspaceOverview { term: term.into() },
        )
    };
    let WorkspaceQueryResult::WorkspaceOverview(view) = overview("").unwrap() else {
        panic!("workspace overview expected")
    };
    assert_eq!(view.term, view.current_term);
    assert_eq!(view.selected_term, view.current_term);
    assert!(view.all_terms.iter().any(|term| term == "2026-3Q"));
    assert!(!view.all_terms.iter().any(|term| term == "0999-1Q"));
    assert!(overview("2026-01Q").is_err());
    assert!(overview("2026-1Q").is_ok());
}

#[test]
fn class_days_take_added_dates_and_cancel_like_the_timetable() {
    let service = service("class-days");
    let mut profile = service.read_back().unwrap().workspace["academicProfile"].clone();
    profile["years"] = json!([{"academicYear":2026,"quarterStarts":{
        "1Q":"2026-04-01","2Q":"2026-06-01","3Q":"2026-10-01","4Q":"2026-12-01"
    }}]);
    service
        .store
        .put_workspace_setting("academicProfile", profile)
        .unwrap();
    let saved = mutate(
        &service,
        WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Seminar","meetings":[{
                "days":[1],"periods":[],"startTime":"08:50","endTime":"10:30","room":"Studio"
            }]}),
            term_id: "2026-1Q".into(),
            editing: None,
        },
    );
    let course_id = id_where(&saved, "title", "Seminar");
    // Class days (slotledger `3eb157`), edited as a draft and saved at once.
    use app_rules::schedule::{lesson_plan::ClassStatus, occurrence::SessionMark};
    let classes = |snapshot: &ReadBack| {
        lesson_plan::course_classes(&snapshot.workspace, &snapshot.school, &course_id).unwrap()
    };
    let status_on = |snapshot: &ReadBack, date: &str| {
        classes(snapshot)
            .into_iter()
            .find(|class| class.date == date)
            .map(|class| class.status)
    };
    let before = service.read_back().unwrap();
    let first = classes(&before)[0].clone();
    let free = (1..7)
        .map(|days| {
            (chrono::NaiveDate::parse_from_str(&first.date, "%Y-%m-%d").unwrap()
                + chrono::Duration::days(days))
            .to_string()
        })
        .find(|date| status_on(&before, date).is_none())
        .unwrap();
    // The editor previews a draft without writing it: an added day, the
    // first class cancelled, and the added day cancelled too.
    // A lesson the person adds is drawn at the course's usual time that day.
    let extra = format!("{course_id}-extra-0850-1030-{free}");
    let mark = |key: &str, mark| lesson_plan::DayMark {
        key: key.into(),
        mark,
    };
    let draft = lesson_plan::ClassDayDraft {
        add: vec![free.clone()],
        marks: vec![
            mark(&first.keys[0], SessionMark::Exam),
            mark(&extra, SessionMark::Cancelled),
        ],
        ..Default::default()
    };
    let now = chrono::DateTime::parse_from_rfc3339("2026-04-01T00:00:00+09:00").unwrap();
    let preview = |snapshot: &ReadBack, draft: &lesson_plan::ClassDayDraft| {
        course_content::class_days(
            &snapshot.workspace,
            &snapshot.school,
            &course_id,
            draft,
            None,
            now,
        )
        .unwrap()
        .unwrap()
    };
    let shown = preview(&before, &draft);
    let status_in = |view: &course_content::ClassDaysView, date: &str| {
        view.classes
            .iter()
            .find(|class| class.date == date)
            .map(|class| class.status)
    };
    // The first class becomes an exam, which is no lesson, and the added
    // day is cancelled at once.
    assert_eq!(status_in(&shown, &free), Some(ClassStatus::Cancelled));
    assert_eq!(status_in(&shown, &first.date), Some(ClassStatus::Exam));
    assert_eq!(shown.held as usize, classes(&before).len() - 1);
    assert_eq!(service.read_back().unwrap().seq, before.seq);
    // The last Monday ends the quarter, so Quick add has no day to offer.
    assert_eq!(preview(&before, &Default::default()).quick_add, None);
    // Saving writes the whole draft at once; Undo puts back how it was.
    let save = |draft: lesson_plan::ClassDayDraft| WorkspaceIntent::EditClassDays {
        course_id: course_id.clone(),
        draft,
    };
    let saved = mutate(&service, save(draft.clone()));
    // The added day is a session record of its own (slotledger `ftq4h5`).
    assert!(rows(&saved.workspace, "sessionRecords")
        .unwrap()
        .any(|row| is_live(row)
            && row["courseId"] == course_id.as_str()
            && row["target"]["added"] == true
            && row["target"]["slot"]["date"] == free.as_str()));
    assert_eq!(status_on(&saved, &free), Some(ClassStatus::Cancelled));
    assert_eq!(status_on(&saved, &first.date), Some(ClassStatus::Exam));
    let undo = || WorkspaceIntent::UndoClassDays {
        course_id: course_id.clone(),
    };
    let undone = mutate(&service, undo());
    assert!(service.apply(undo()).is_err());
    assert_eq!(status_on(&undone, &free), None);
    assert_eq!(status_on(&undone, &first.date), Some(first.status));
    // A day already on the list, or one outside the course's quarters, is
    // not added.
    let add = |date: &str| {
        save(lesson_plan::ClassDayDraft {
            add: vec![date.into()],
            ..Default::default()
        })
    };
    assert!(service.apply(add(&first.date)).is_err());
    assert!(service.apply(add("2030-01-07")).is_err());
}

/// A session change of the old format becomes a session record on its
/// own, as an ordinary edit, and the old row goes (slotledger `7crxyp`):
/// the class shows the same before and after, and a second pass writes
/// nothing.
#[test]
fn old_session_changes_become_records_once() {
    let service = service("legacy-sessions");
    let mut profile = service.read_back().unwrap().workspace["academicProfile"].clone();
    profile["years"] = json!([{"academicYear":2026,"quarterStarts":{
        "1Q":"2026-04-01","2Q":"2026-06-01","3Q":"2026-10-01","4Q":"2026-12-01"
    }}]);
    service
        .store
        .put_workspace_setting("academicProfile", profile)
        .unwrap();
    let saved = mutate(
        &service,
        WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Seminar","meetings":[{
                "days":[1],"periods":[],"startTime":"08:50","endTime":"10:30","room":"Studio"
            }]}),
            term_id: "2026-1Q".into(),
            editing: None,
        },
    );
    let course_id = id_where(&saved, "title", "Seminar");
    use app_rules::schedule::lesson_plan::ClassStatus;
    let status = |snapshot: &ReadBack, date: &str| {
        lesson_plan::course_classes(&snapshot.workspace, &snapshot.school, &course_id)
            .unwrap()
            .into_iter()
            .find(|class| class.date == date)
            .map(|class| class.status)
    };
    let first = lesson_plan::course_classes(&saved.workspace, &saved.school, &course_id).unwrap()
        [0]
    .clone();
    service
        .store
        .put_user_record(
            "schedule_overrides",
            json!({"targetKey":first.keys[0],"targetKind":"course","mark":"cancelled","hidden":false}),
        )
        .unwrap();
    let before = service.read_back().unwrap();
    assert_eq!(status(&before, &first.date), Some(ClassStatus::Cancelled));
    service
        .store
        .convert_legacy_sessions(app_local::store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    let after = service.read_back().unwrap();
    assert_eq!(status(&after, &first.date), Some(ClassStatus::Cancelled));
    let records: Vec<_> = rows(&after.workspace, "sessionRecords")
        .unwrap()
        .filter(|row| is_live(row))
        .collect();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["courseId"], course_id.as_str());
    assert_eq!(records[0]["mark"]["mine"], "cancelled");
    assert!(!rows(&after.workspace, "scheduleOverrides")
        .unwrap()
        .any(is_live));
    service
        .store
        .convert_legacy_sessions(app_local::store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    assert_eq!(service.read_back().unwrap().seq, after.seq);
}

#[test]
fn catalog_add_judges_every_placed_quarter_and_rejects_the_whole_batch() {
    use app_rules::workspace::study_profile::StudyStage::{Master, Undergraduate};
    let service = service("catalog-first-year");
    // Added before any study profile: an unknown identity does not block.
    mutate(
        &service,
        add_courses(&service, &[offering("202630300", "CSC.T301", &["3Q"])]),
    );
    run(
        &service,
        WorkspaceIntent::SetStudyProfile {
            admission_year: Some(2026),
            study_enrollments: vec![
                enrolled(Undergraduate, "2026-1Q"),
                enrolled(Master, "2026-4Q"),
            ],
        },
    )
    .unwrap();
    let allowed = offering("202630100", "CSC.T101", &["4Q"]);
    let both = offering("202630209", "LAH.T209-01", &["3Q", "4Q"]);
    let batch = add_courses(&service, &[allowed.clone(), both]);
    let before = service.read_back().unwrap();

    // 4Q is a master's term, but the 3Q–4Q offering would also be placed into
    // undergraduate 3Q and must be rejected there. The allowed course in the
    // same batch is not written either.
    let error = service.apply(batch).unwrap_err();
    assert!(matches!(error, DataError::InvalidInput(_)));
    let rejected = service.read_back().unwrap();
    assert_eq!(rejected.seq, before.seq);
    assert!(rows(&rejected.workspace, "courses")
        .unwrap()
        .any(|course| is_live(course) && course["code"] == "CSC.T301"));
    assert!(!rows(&rejected.workspace, "courses")
        .unwrap()
        .any(|course| course["code"] == "CSC.T101"));

    let accepted = run(&service, add_courses(&service, &[allowed])).unwrap();
    assert!(rows(&accepted, "courses")
        .unwrap()
        .any(|course| is_live(course) && course["code"] == "CSC.T101"));
}

/// Live plan items as `(id, courseId, termId)`.
fn live_plans(workspace: &Value) -> Vec<(String, String, String)> {
    let mut plans: Vec<_> = rows(workspace, "planItems")
        .unwrap()
        .filter(|row| is_live(row))
        .map(|row| {
            (
                row["id"].as_str().unwrap().to_string(),
                row["courseId"].as_str().unwrap().to_string(),
                row["termId"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    plans.sort_by(|a, b| (&a.1, &a.2).cmp(&(&b.1, &b.2)));
    plans
}

fn placed_terms(workspace: &Value, course_id: &str) -> Vec<String> {
    let mut terms: Vec<_> = rows(workspace, "memberships")
        .unwrap()
        .chain(rows(workspace, "planItems").unwrap())
        .filter(|row| is_live(row) && row["courseId"] == course_id)
        .map(|row| row["termId"].as_str().unwrap().to_string())
        .collect();
    terms.sort();
    terms
}

#[test]
fn a_catalog_add_plans_every_quarter_and_undo_reverses_exactly_that_add() {
    let service = service("catalog-quarters");
    let add = |offering: Value| run(&service, add_courses(&service, &[offering])).unwrap();
    // A draft's course identity survives removal and can be used on re-add.
    let id = |offering: &str| -> String {
        rows(&service.read_back().unwrap().workspace, "planItems")
            .unwrap()
            .find(|plan| plan["offeringId"] == offering)
            .unwrap()["courseId"]
            .as_str()
            .unwrap()
            .to_string()
    };
    add(offering("202630010", "AAA.A100", &["3Q"]));
    add(offering("202630020", "BBB.B200", &["4Q"]));
    let before = live_plans(&service.read_back().unwrap().workspace);
    // Now published as 3Q–4Q, the offering goes into both quarters, beside the
    // draft it clashes with in 3Q.
    let added = add(offering("202630020", "BBB.B200", &["3Q", "4Q"]));
    assert_eq!(
        placed_terms(&added, &id("202630020")),
        vec!["2026-3Q", "2026-4Q"]
    );
    assert_eq!(placed_terms(&added, &id("202630010")), ["2026-3Q"]);
    let course = rows(&added, "courses")
        .unwrap()
        .find(|row| row["id"] == id("202630020"))
        .unwrap();
    assert_eq!(
        course["termId"], "2026-3Q",
        "a course starts in the first quarter it is taught in"
    );
    // The snapshot reads the offering an added course names from the catalog.
    let snapshot = service.read_back().unwrap();
    let detail =
        course_detail::course_detail(&snapshot.workspace, &snapshot.school, &id("202630020"));
    assert_eq!(detail.format.unwrap().kinds, ["lecture"]);

    // Undo removes the 3Q plan item the add placed and keeps the earlier 4Q
    // one.
    let undo = || undo_courses(&["202630020"]);
    let undone = run(&service, undo()).unwrap();
    assert_eq!(live_plans(&undone), before);
    assert!(matches!(
        service.apply(undo()),
        Err(DataError::InvalidInput(_))
    ));

    // Desktop removal takes the course out of every planned quarter.
    add(offering("202630020", "BBB.B200", &["3Q", "4Q"]));
    let course_id = id("202630020");
    let current = service.read_back().unwrap();
    let overview = |term: &str| {
        let app_rules::views::query::WorkspaceQueryResult::WorkspaceOverview(view) =
            crate::read_models::schedule::query(
                &current.workspace,
                &current.school,
                app_rules::views::query::WorkspaceQuery::WorkspaceOverview {
                    term: term.to_owned(),
                },
            )
            .unwrap()
        else {
            panic!("workspace overview expected")
        };
        view.placements[&course_id].can_remove_plan
    };
    assert!(overview("2026-3Q"));
    assert!(!overview("2026-2Q"));
    assert!(matches!(
        service.apply(remove_plan("2026-2Q", &course_id)),
        Err(DataError::Conflict(_))
    ));
    assert_eq!(
        live_plans(&service.read_back().unwrap().workspace),
        live_plans(&current.workspace)
    );

    // The manual course delete intent must leave this draft intact.
    let unchanged = run(
        &service,
        WorkspaceIntent::DeleteCourseBatch {
            courses: vec![EditedRow::current(course).unwrap()],
        },
    )
    .unwrap();
    assert_eq!(placed_terms(&unchanged, &course_id), ["2026-3Q", "2026-4Q"]);
    let removed = mutate(&service, remove_plan("2026-3Q", &course_id));
    assert!(placed_terms(&removed.workspace, &course_id).is_empty());
    assert!(rows(&removed.workspace, "courses")
        .unwrap()
        .all(|row| row["id"] != course_id));

    // Removing the final draft drops its course from the lecture list and
    // search while retaining its identity for a later add.
    use crate::read_models::schedule::query;
    use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
    let roster = query(
        &removed.workspace,
        &removed.school,
        WorkspaceQuery::LectureList {
            term: "2026-4Q".into(),
            now: "2026-12-07T08:00:00+09:00".into(),
        },
    )
    .unwrap();
    let WorkspaceQueryResult::LectureList(roster) = roster else {
        panic!("lecture list expected")
    };
    assert!(roster.courses.iter().all(|course| course.id != course_id));
    let search = query(
        &removed.workspace,
        &removed.school,
        WorkspaceQuery::LectureSearch {
            term: Some("2026-4Q".into()),
            query: "BBB.B200".into(),
        },
    )
    .unwrap();
    let WorkspaceQueryResult::LectureSearch(search) = search else {
        panic!("lecture search expected")
    };
    assert!(!search.course_ids.contains(&course_id));

    let removed = mutate(&service, remove_plan("2026-3Q", &id("202630010")));
    let before_batch = live_plans(&removed.workspace);
    let batch = mutate(
        &service,
        add_courses(
            &service,
            &[
                offering("202630010", "AAA.A100", &["3Q"]),
                offering("202630020", "BBB.B200", &["3Q", "4Q"]),
            ],
        ),
    );
    assert!(!placed_terms(&batch.workspace, &id("202630010")).is_empty());
    assert!(!placed_terms(&batch.workspace, &id("202630020")).is_empty());
    let undone = mutate(&service, undo_courses(&["202630010", "202630020"]));
    assert_eq!(live_plans(&undone.workspace), before_batch);

    let backup = backup::BackupService::new(service.store.clone());
    let before_add = backup.snapshot().unwrap();
    add(offering("202630010", "AAA.A100", &["3Q"]));
    let with_plan = backup.snapshot().unwrap();
    add(offering("202630020", "BBB.B200", &["3Q", "4Q"]));
    backup
        .restore(&before_add, store::WorkspaceChangeSource::CloudRestore)
        .unwrap();
    assert!(matches!(
        service.apply(undo()),
        Err(DataError::InvalidInput(_))
    ));
    assert_eq!(
        live_plans(&service.read_back().unwrap().workspace),
        before_batch
    );

    let other_device = self::service("catalog-plan-merged");
    mutate(
        &other_device,
        add_courses(&other_device, &[offering("202630010", "AAA.A100", &["3Q"])]),
    );
    backup::BackupService::new(other_device.store.clone())
        .apply(&with_plan, store::WorkspaceChangeSource::CloudSync)
        .unwrap();
    let backup = backup::BackupService::new(other_device.store.clone());
    backup
        .restore(&with_plan, store::WorkspaceChangeSource::CloudRestore)
        .unwrap();
    let held = other_device.read_back().unwrap();
    let opened = rows(&held.workspace, "courses")
        .unwrap()
        .find(|course| course["offeringId"] == "202630010")
        .map(|course| EditedRow::current(course).unwrap())
        .unwrap();
    mutate(
        &other_device,
        WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Own title"}),
            term_id: "2026-3Q".into(),
            editing: Some(opened),
        },
    );
    let mut revised = offering("202630010", "AAA.A100", &["3Q"]);
    revised["schedule"][0]["day"] = 2.into();
    let refreshed = mutate(&other_device, add_courses(&other_device, &[revised]));
    let check_tuesday = |workspace: &Value| {
        let courses = occurrence::scheduled_courses(workspace, "2026-3Q");
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].offering_id.as_deref(), Some("202630010"));
        assert_eq!(courses[0].meetings[0].days, [2]);
        assert_eq!(courses[0].title, "Own title");
    };
    check_tuesday(&refreshed.workspace);
    let offline = self::service("catalog-updated-clock-offline");
    let offline_backup = backup::BackupService::new(offline.store.clone());
    offline_backup
        .restore(
            &backup.snapshot().unwrap(),
            store::WorkspaceChangeSource::CloudRestore,
        )
        .unwrap();
    check_tuesday(&offline.read_back().unwrap().workspace);
    offline_backup
        .restore(&before_add, store::WorkspaceChangeSource::CloudRestore)
        .unwrap();
    let old = offline.read_back().unwrap();
    assert!(occurrence::scheduled_courses(&old.workspace, "2026-3Q").is_empty());
}

#[test]
fn old_catalog_drafts_keep_their_own_edits_across_reopen_sync_and_restore() {
    use app_local::{backup::BackupService, store::WorkspaceChangeSource};
    use app_rules::workspace::backup::parse_import;

    let term = "2026-3Q";
    let origin = service("old-catalog-draft");
    mutate(
        &origin,
        add_courses(&origin, &[offering("202630010", "AAA.A100", &["3Q"])]),
    );
    let mut old = origin.store.export_document().unwrap();
    let old_id = Uuid::now_v7().to_string();
    let offline_id = Uuid::now_v7().to_string();
    old["tables"]["plan_items"][0]["id"] = json!(old_id);
    let mut offline = old.clone();
    offline["tables"]["plan_items"][0]["id"] = json!(offline_id);

    let device = service("offline-catalog-draft");
    BackupService::new(device.store.clone())
        .apply(&offline, WorkspaceChangeSource::CloudSync)
        .unwrap();
    let directory = device.store.directory().to_path_buf();
    drop(device);
    let device = WorkspaceService::new(DataStore::initialize_dir(directory).unwrap().0);
    let backup = BackupService::new(device.store.clone());
    let apply = |document| {
        backup
            .apply(document, WorkspaceChangeSource::CloudSync)
            .unwrap()
    };
    let live_ids = || {
        let view = device.read_back().unwrap();
        assert_eq!(
            occurrence::scheduled_courses(&view.workspace, term).len(),
            1
        );
        live_plans(&view.workspace)
            .into_iter()
            .map(|(id, _, _)| id)
            .collect::<HashSet<_>>()
    };
    assert_eq!(live_ids(), HashSet::from([offline_id.clone()]));

    // Two v1.4.0 devices could place the same offering under distinct IDs.
    apply(&old);
    assert_eq!(
        live_ids(),
        HashSet::from([old_id.clone(), offline_id.clone()])
    );
    let mut cloud = old.clone();
    let deleted = &mut cloud["tables"]["plan_items"][0];
    deleted["deletedAt"] = deleted["updatedAt"].clone();
    deleted["rev"] = json!(2);
    let merged = cloud::merge(&backup.snapshot().unwrap(), &cloud);
    apply(&merged);
    apply(&old);
    assert_eq!(live_ids(), HashSet::from([offline_id]));

    // Explicit import revives the selected ID and removes the known extra ID.
    let imported = parse_import(&old.to_string()).unwrap();
    backup
        .restore(&imported, WorkspaceChangeSource::CloudRestore)
        .unwrap();
    apply(&merged);
    assert_eq!(live_ids(), HashSet::from([old_id]));
}

#[test]
fn undo_waits_for_the_catalog_add_receipt_after_its_database_commit() {
    use app_local::store::{CommitObserver, WorkspaceChangeSource};
    use std::{collections::BTreeSet, sync::mpsc, time::Duration};

    // Pause the first commit at the real event boundary, before commit
    // publishes its in-memory undo receipt. A second client may already read
    // that commit from SQLite and request its undo.
    struct PauseCommit(Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>);
    impl CommitObserver for PauseCommit {
        fn committed(&self, _: WorkspaceChangeSource, _: u64, _: &BTreeSet<String>) {
            let gate = self.0.lock().unwrap().take();
            if let Some((entered, release)) = gate {
                entered.send(()).unwrap();
                release.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        }
    }

    let service = service("concurrent-catalog-undo");
    let add = add_courses(&service, &[offering("202630010", "AAA.A100", &["3Q"])]);
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    service.store.observe(Arc::new(PauseCommit(Mutex::new(Some((
        entered_tx, release_rx,
    ))))));
    std::thread::scope(|scope| {
        let add = scope.spawn(|| run(&service, add));
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let (finished_tx, finished_rx) = mpsc::channel();
        let current = &service;
        let undo = scope.spawn(move || {
            let result = current.commit(undo_courses(&["202630010"]));
            finished_tx.send(()).unwrap();
            result
        });
        // Give the competing request a chance to reach the paused commit.
        // Correct code waits for its receipt; the result, not timing, is asserted.
        let _ = finished_rx.recv_timeout(Duration::from_millis(100));
        release_tx.send(()).unwrap();
        add.join().unwrap().unwrap();
        undo.join().unwrap().unwrap();
    });
    assert!(live_plans(&service.read_back().unwrap().workspace).is_empty());
}

#[test]
fn reminder_times_persist_and_invalid_settings_cannot_replace_them() {
    let service = service("reminder-times");
    // Before any choice, as after the one-time preference reset, every
    // reminder is on at the product's lead times.
    let initial = service.read_back().unwrap();
    let app_rules::views::query::WorkspaceQueryResult::Preferences(defaults) =
        crate::read_models::schedule::query(
            &initial.workspace,
            &initial.school,
            app_rules::views::query::WorkspaceQuery::Preferences,
        )
        .unwrap()
    else {
        panic!("expected preferences");
    };
    let notifications = &defaults.notifications;
    assert!(notifications.classes && notifications.exams);
    assert!(notifications.quizzes && notifications.assignments);
    assert_eq!(notifications.class_lead_minutes, 10);
    assert_eq!(notifications.exam_lead_minutes, 60);
    assert_eq!(notifications.assignment_lead_minutes, vec![1440, 60]);
    mutate(
        &service,
        settings_patch(json!({"notifications": {"classLeadMinutes": 30}})),
    );
    service
        .apply(settings_patch(json!({"notifications": {
            "exams": false,
            "examLeadMinutes": 75,
            "assignmentLeadMinutes": [180, 17]
        }})))
        .unwrap();
    let read = service.read_back().unwrap();
    let app_rules::views::query::WorkspaceQueryResult::Records(records) =
        crate::read_models::schedule::query(
            &read.workspace,
            &read.school,
            app_rules::views::query::WorkspaceQuery::Records { fields: vec![] },
        )
        .unwrap()
    else {
        panic!("expected settings records");
    };
    let stored = &read.workspace;
    assert_eq!(
        records["settings"]["notifications"]["assignmentLeadMinutes"],
        json!([180, 17])
    );
    assert!(records["settings"]["notifications"]
        .get("assignmentLeadOptions")
        .is_none());
    let options = &records["reminderLeadOptions"];
    assert!(options["classes"].as_array().unwrap().contains(&json!(30)));
    let exam_options = options["exams"].as_array().unwrap();
    assert!(exam_options
        .windows(3)
        .any(|leads| leads == [json!(60), json!(75), json!(1440)]));
    assert_eq!(options["assignments"]["minSelected"], 1);
    assert_eq!(options["assignments"]["maxSelected"], 8);
    let assignment_options = options["assignments"]["presets"].as_array().unwrap();
    assert!(assignment_options
        .windows(3)
        .any(|leads| leads == [json!(30), json!(17), json!(15)]));
    assert_eq!(stored["settings"]["notifications"]["examLeadMinutes"], 75);
    assert_eq!(stored["settings"]["notifications"]["exams"], false);
    for invalid_lead in [json!(0), json!(10081), json!("one day")] {
        assert!(service
            .apply(settings_patch(
                json!({"notifications": {"examLeadMinutes": invalid_lead}})
            ))
            .is_err());
        assert_eq!(
            service.read_back().unwrap().workspace["settings"]["notifications"]["examLeadMinutes"],
            75
        );
    }
    assert!(service
        .apply(settings_patch(
            json!({"notifications": {"assignmentLeadMinutes": []}})
        ))
        .is_err());
    assert_eq!(
        service.read_back().unwrap().workspace["settings"]["notifications"]
            ["assignmentLeadMinutes"],
        json!([180, 17])
    );
}

use app_rules::{
    merge::cloud,
    schedule::{class_room::RoomScope, lesson_plan, occurrence},
    school::styles,
    views::{course_content, course_detail, preferences},
    workspace::{checks, colors, periods, study_profile},
};

/// A device that plans these published courses, with the published calendar,
/// and each course's id there.
fn planning(name: &str, offerings: &[Value]) -> (WorkspaceService, Vec<String>) {
    let service = service(name);
    let calendar = serde_json::from_str(include_str!(
        "../../tests/fixtures/subscriptions/data/2026/academic-calendar.json"
    ))
    .unwrap();
    service
        .store
        .write(None, |tx| {
            app_local::ingest::subscriptions::apply_reference(tx, Some(&calendar), None)
        })
        .unwrap();
    let added = mutate(&service, add_courses(&service, offerings));
    let ids = offerings
        .iter()
        .map(|offering| id_where(&added, "offeringId", offering["id"].as_str().unwrap()))
        .collect();
    (service, ids)
}

fn set_room(
    service: &WorkspaceService,
    key: &str,
    room: &str,
    scope: RoomScope,
) -> Result<ReadBack, DataError> {
    service.apply(WorkspaceIntent::SetClassRoom {
        key: key.into(),
        room: room.into(),
        scope,
        seen: None,
    })
}

/// The form for a class's room, and the room its dated block shows.
fn class_room(snapshot: &ReadBack, key: &str) -> app_rules::schedule::class_room::ClassRoom {
    let query = app_rules::views::query::WorkspaceQuery::ClassRoom { key: key.into() };
    match crate::read_models::schedule::query(&snapshot.workspace, &snapshot.school, query) {
        Ok(app_rules::views::query::WorkspaceQueryResult::ClassRoom(form)) => form,
        other => panic!("class room expected, got {other:?}"),
    }
}

/// Whether the block of the class `key` in its week flags a change of its
/// source.
fn source_changed(snapshot: &ReadBack, key: &str) -> bool {
    use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
    let week = WorkspaceQuery::TimetableWeeks {
        monday: "2026-12-07".into(),
        reach: 0,
    };
    let Ok(WorkspaceQueryResult::TimetableWeeks(weeks)) =
        crate::read_models::schedule::query(&snapshot.workspace, &snapshot.school, week)
    else {
        panic!("timetable week expected")
    };
    let mut blocks = weeks[0].agendas.iter().flat_map(|day| &day.occurrences);
    let block = blocks.find(|block| block.key == key).unwrap();
    block.source_changed == Some(true)
}

/// Each class of the course on its page, with the room it shows.
fn rooms_of(snapshot: &ReadBack, id: &str) -> Vec<String> {
    course_detail::course_detail(&snapshot.workspace, &snapshot.school, id)
        .meetings
        .into_iter()
        .map(|meeting| meeting.room)
        .collect()
}

/// 202602375 meets on Monday 5–6限 and Thursday 3–4限 in W8E-307.
#[test]
fn a_class_takes_a_room_every_week_or_once_and_the_schools_comes_back() {
    let offering = test_support::science("202602375");
    let (mac, ids) = planning("rooms-mac", std::slice::from_ref(&offering));
    let id = ids[0].as_str();
    let monday = |date: &str| format!("{id}-weekly-1330-1510-{date}");
    let (first, second) = (monday("2026-10-19"), monday("2026-10-26"));

    let weekly = set_room(&mac, &first, " M-178 ", RoomScope::Slot).unwrap();
    assert_eq!(rooms_of(&weekly, id), ["M-178", "W8E-307"]);
    let form = class_room(&weekly, &second);
    assert_eq!((form.room.as_str(), form.scope), ("M-178", RoomScope::Slot));
    // It meets twice a week, so every class is a choice of its own.
    let all = [RoomScope::Course, RoomScope::Slot, RoomScope::Once];
    assert_eq!(form.scopes, all);
    let slot = form.slot.unwrap();
    assert_eq!((slot.day, slot.periods), (1, Some([5, 6])));
    assert_eq!(form.school_room.as_deref(), Some("W8E-307"));
    assert_eq!(form.conflict, None);

    // One class alone has its own, also beside a mark, until it is set to the
    // weekly one again.
    let once = set_room(&mac, &second, "W9-324", RoomScope::Once).unwrap();
    assert_eq!(class_room(&once, &first).room, "M-178");
    let form = class_room(&once, &second);
    assert_eq!(
        (form.room.as_str(), form.scope),
        ("W9-324", RoomScope::Once)
    );
    let same = set_room(&mac, &second, "M-178", RoomScope::Once).unwrap();
    assert_eq!(class_room(&same, &second).scope, RoomScope::Slot);
    assert!(!rows(&same.workspace, "scheduleOverrides")
        .unwrap()
        .any(is_live));

    // Setting every week from a class with its own room shows there too.
    set_room(&mac, &second, "W9-324", RoomScope::Once).unwrap();
    let slot = set_room(&mac, &second, "W9-321", RoomScope::Slot).unwrap();
    for key in [&first, &second] {
        assert_eq!(class_room(&slot, key).room, "W9-321");
    }
    // Every class of the course takes it, and empty gives them back.
    let thursday = format!("{id}-weekly-1045-1225-2026-10-22");
    let every = set_room(&mac, &first, "W9-322", RoomScope::Course).unwrap();
    assert_eq!(rooms_of(&every, id), ["W9-322", "W9-322"]);
    let back = set_room(&mac, &thursday, "", RoomScope::Course).unwrap();
    assert_eq!(rooms_of(&back, id), ["W8E-307", "W8E-307"]);
    set_room(&mac, &second, "W9-321", RoomScope::Slot).unwrap();

    // Two devices that each set another class keep both.
    let (pc, there) = planning("rooms-pc", &[offering]);
    let thursday = format!("{}-weekly-1045-1225-2026-10-22", there[0]);
    set_room(&pc, &thursday, "W9-324", RoomScope::Slot).unwrap();
    mac.store
        .merge_cloud_data(
            &pc.store.export_document().unwrap(),
            store::WorkspaceChangeSource::CloudSync,
        )
        .unwrap();
    assert_eq!(
        rooms_of(&mac.read_back().unwrap(), id),
        ["W9-321", "W9-324"]
    );

    let cleared = set_room(&mac, &first, "", RoomScope::Slot).unwrap();
    assert_eq!(rooms_of(&cleared, id), ["W8E-307", "W9-324"]);
    assert!(set_room(&mac, &monday("2026-10-20"), "M-178", RoomScope::Slot).is_err());

    // The form of a school course takes what is the person's; the rest is
    // refused instead of reported saved.
    let save = |draft: Value| {
        let shown = mac.read_back().unwrap();
        mac.apply(WorkspaceIntent::SaveCourse {
            draft,
            term_id: "2026-3Q".into(),
            editing: Some(EditedRow::current(course(&shown, id)).unwrap()),
        })
    };
    let renamed = save(json!({"title":"Sys"})).unwrap();
    assert_eq!(rooms_of(&renamed, id), ["W8E-307", "W9-324"]);
    assert!(save(json!({"title":"Sys","credits":4})).is_err());
}

/// The school can move an exam under a new key: the correction applies there
/// from its old one. Marking the exam moves it, whole, and undo moves it back.
#[test]
fn a_mark_and_its_undo_keep_the_correction_of_an_exam_the_school_renamed() {
    use app_local::{ingest::subscriptions::apply_exam_feed, test_support::exams};
    let service = service("exam-renamed");
    let publish = |raw: &str| {
        let published = exams(raw);
        service
            .store
            .write(None, |tx| apply_exam_feed(tx, &published))
            .unwrap();
    };
    let feed = include_str!("../../tests/fixtures/schedule/earlier-exams.json");
    let id = "2026-3Q-undergraduate-LAH.T207-final";
    let key = format!("reference:exams:2026:undergraduate:3q:{id}");
    let renamed = format!("{key}-moved");
    publish(feed);
    mutate(
        &service,
        WorkspaceIntent::EditExam {
            exam_key: key.clone(),
            date: None,
            start_time: None,
            end_time: None,
            room: Some("Personal room".into()),
            if_changed: false,
        },
    );
    // What a later version stored on the correction, the exam's facts included.
    service
        .store
        .write(None, |tx| {
            tx.execute(
                "UPDATE schedule_overrides SET value=json_set(value, '$.later', 1, '$.base.later', 2)",
                [],
            )
            .map_err(DataError::from)
        })
        .unwrap();
    publish(&feed.replace(id, &format!("{id}-moved")));

    let shown = |snapshot: &ReadBack| {
        let views = app_rules::schedule::exams::exam_views(
            &snapshot.workspace,
            &snapshot.school,
            "2026-3Q",
        );
        let exam = views.into_iter().find(|exam| exam.key == renamed).unwrap();
        let rows = snapshot.workspace["scheduleOverrides"].as_array().unwrap();
        let live: Vec<_> = rows
            .iter()
            .filter(|row| row["deletedAt"].is_null())
            .collect();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0]["later"], 1);
        assert_eq!(live[0]["base"]["later"], 2);
        let target = live[0]["targetKey"].as_str().unwrap().to_owned();
        (exam.kind, exam.room, target)
    };
    let own = |kind: &str, target: &str| (kind.into(), "Personal room".into(), target.to_owned());
    assert_eq!(shown(&service.read_back().unwrap()), own("exam", &key));
    let mark = WorkspaceIntent::MarkSession {
        key: renamed.clone(),
        mark: "quiz".into(),
    };
    assert_eq!(shown(&mutate(&service, mark)), own("quiz", &renamed));
    let undo = WorkspaceIntent::UndoMarkSession {
        key: renamed.clone(),
    };
    assert_eq!(shown(&mutate(&service, undo)), own("exam", &key));
}

/// A course of the person's own has no school room: its meeting takes the room.
#[test]
fn a_persons_own_course_takes_the_weekly_room_in_its_meeting() {
    let (service, _) = planning("rooms-own", &[]);
    let saved = mutate(
        &service,
        WorkspaceIntent::SaveCourse {
            draft: json!({"code":"OWN.O100","title":"Own","meetings":[
                {"days":[1],"periods":[1,2],"startTime":"08:50","endTime":"10:30","room":"A"},
                {"days":[3],"periods":[],"startTime":"18:00","endTime":"19:00","room":"B","later":1}
            ]}),
            term_id: "2026-3Q".into(),
            editing: None,
        },
    );
    let id = saved.workspace["courses"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let key = format!("{id}-weekly-1800-1900-2026-10-14");
    let form = class_room(&saved, &key);
    assert_eq!(form.scopes[0], RoomScope::Course);
    assert_eq!(form.school_room, None);
    assert_eq!(form.slot.unwrap().periods, None);
    let changed = set_room(&service, &key, "C", RoomScope::Slot).unwrap();
    assert_eq!(rooms_of(&changed, &id), ["A", "C"]);
    // What a later version stored on the meeting stays.
    assert_eq!(course(&changed, &id)["meetings"][1]["later"], 1);
}

/// CAP.H204 moved from M-157 to M-103 between these two releases. A room set
/// before that stays and is flagged until the person decides; one the school
/// itself moved to is no conflict.
#[test]
fn a_room_the_school_changed_after_the_persons_is_theirs_to_decide() {
    let release = |raw| test_support::offering(raw, "202602729");
    let before = release(include_str!(
        "../../tests/fixtures/subscriptions/data/2026/before.json"
    ));
    let after = release(include_str!(
        "../../tests/fixtures/subscriptions/data/2026/after.json"
    ));
    // The person's room, what they then choose, and the room that leaves:
    // an empty one follows the school.
    for (own, choice, left) in [
        ("M-178", "M-178", "M-178"),
        ("M-178", "", "M-103"),
        ("M-103", "M-103", "M-103"),
    ] {
        let (service, ids) = planning("rooms-changed", std::slice::from_ref(&before));
        let id = ids[0].as_str();
        let key = format!("{id}-weekly-1045-1225-2026-12-11");
        let flagged = |snapshot: &ReadBack| {
            let detail = course_detail::course_detail(&snapshot.workspace, &snapshot.school, id);
            let form = class_room(snapshot, &key).conflict;
            assert_eq!(detail.room_conflicts, Vec::from_iter(form.clone()));
            // The class's block in the timetable says so too.
            assert_eq!(source_changed(snapshot, &key), form.is_some());
            form.map(|conflict| (conflict.room, conflict.school_room))
        };
        assert_eq!(
            flagged(&set_room(&service, &key, own, RoomScope::Slot).unwrap()),
            None
        );
        service
            .store
            .catalog_upsert_offerings(std::slice::from_ref(&after))
            .unwrap();
        let moved = service.read_back().unwrap();
        assert_eq!(rooms_of(&moved, id), [own]);
        let expected = (own != "M-103").then(|| (own.to_owned(), "M-103".to_owned()));
        assert_eq!(flagged(&moved), expected);

        let decided = set_room(&service, &key, choice, RoomScope::Slot).unwrap();
        assert_eq!(rooms_of(&decided, id), [left]);
        assert_eq!(flagged(&decided), None);
    }
}

/// 202630177 publishes one Monday class as 5–8 and 7–8. The timetable and the
/// course page show it once, also after the person gives it another room, so
/// the sessions after it keep the index their own edits are stored under.
#[test]
fn a_room_set_on_a_class_published_twice_keeps_it_one() {
    let offering = test_support::science("202630177");
    let (service, ids) = planning("rooms-doubled", &[offering]);
    let classes = |snapshot: &ReadBack| {
        occurrence::scheduled_courses(&snapshot.workspace, "2026-1Q")[0]
            .meetings
            .iter()
            .map(|meeting| (meeting.days.clone(), meeting.periods.clone()))
            .collect::<Vec<_>>()
    };
    let before = classes(&service.read_back().unwrap());
    let key = format!("{}-weekly-1330-1705-2026-04-20", ids[0]);
    let after = set_room(&service, &key, "M-178", RoomScope::Slot).unwrap();
    assert_eq!(classes(&after), before);
    assert_eq!(rooms_of(&after, &ids[0])[0], "M-178");
}

/// A change whose lesson the school moved away waits for the person and is
/// settled by their decision, stored like any change to a session; the
/// same decision cannot be made twice.
#[test]
fn a_session_change_that_waits_is_settled_by_the_persons_decision() {
    use app_rules::schedule::occurrence::{SessionDecision, SessionReview};
    use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
    let service = service("session-reviews");
    let mut profile = service.read_back().unwrap().workspace["academicProfile"].clone();
    profile["years"] = json!([{"academicYear":2026,"quarterStarts":{
        "1Q":"2026-04-01","2Q":"2026-06-01","3Q":"2026-10-01","4Q":"2026-12-01"
    }}]);
    service
        .store
        .put_workspace_setting("academicProfile", profile)
        .unwrap();
    let meeting = |start: &str, end: &str| {
        json!({"title":"Seminar","meetings":[{
            "days":[1],"periods":[],"startTime":start,"endTime":end,"room":"Studio"
        }]})
    };
    let saved = mutate(
        &service,
        WorkspaceIntent::SaveCourse {
            draft: meeting("08:50", "10:30"),
            term_id: "2026-1Q".into(),
            editing: None,
        },
    );
    let id = id_where(&saved, "title", "Seminar");
    let first = lesson_plan::course_classes(&saved.workspace, &saved.school, &id).unwrap()[0].keys
        [0]
    .clone();
    let marked = mutate(
        &service,
        WorkspaceIntent::MarkSession {
            key: first,
            mark: "quiz".into(),
        },
    );
    let reviews = |snapshot: &ReadBack| -> Vec<SessionReview> {
        let query = WorkspaceQuery::SessionReviews;
        match crate::read_models::schedule::query(&snapshot.workspace, &snapshot.school, query) {
            Ok(WorkspaceQueryResult::SessionReviews(list)) => list,
            other => panic!("session reviews expected, got {other:?}"),
        }
    };
    assert!(reviews(&marked).is_empty());
    let editing = app_rules::workspace::records::EditedRow::current(course(&marked, &id)).unwrap();
    let moved = mutate(
        &service,
        WorkspaceIntent::SaveCourse {
            draft: meeting("10:45", "12:25"),
            term_id: "2026-1Q".into(),
            editing: Some(editing),
        },
    );
    let waiting = reviews(&moved);
    assert_eq!(waiting.len(), 1);
    let there = waiting[0].suggested.clone().unwrap();
    let decide = WorkspaceIntent::DecideSession {
        review: waiting[0].id.clone(),
        version: waiting[0].version.clone(),
        decision: SessionDecision::Attach {
            date: there.date,
            start_time: there.start_time,
            end_time: there.end_time,
        },
    };
    let decided = mutate(&service, decide.clone());
    assert!(reviews(&decided).is_empty());
    assert!(service.apply(decide).is_err());
}

/// A device of three that sync through the store's own cloud merge; a course
/// of the person's own lets Core edit its timetable without a school fixture.
fn replica_of(label: &str, doc: &Value) -> WorkspaceService {
    let replica = service(label);
    replica
        .store
        .merge_cloud_data(doc, store::WorkspaceChangeSource::CloudSync)
        .unwrap();
    replica
}

/// A device with a Monday seminar at 08:50 in Studio, its course id, and
/// the key of its second lesson.
fn device_with_seminar(label: &str) -> (WorkspaceService, String, String) {
    let device = service(label);
    let mut profile = device.read_back().unwrap().workspace["academicProfile"].clone();
    profile["years"] = json!([{"academicYear":2026,"quarterStarts":{
        "1Q":"2026-04-01","2Q":"2026-06-01","3Q":"2026-10-01","4Q":"2026-12-01"
    }}]);
    device
        .store
        .put_workspace_setting("academicProfile", profile)
        .unwrap();
    let saved = mutate(
        &device,
        WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Seminar","meetings":[{"days":[1],"periods":[],"startTime":"08:50","endTime":"10:30","room":"Studio"}]}),
            term_id: "2026-1Q".into(),
            editing: None,
        },
    );
    let id = id_where(&saved, "title", "Seminar");
    let day = lesson_plan::course_classes(&saved.workspace, &saved.school, &id).unwrap()[1].clone();
    let key = day.keys[0].clone();
    (device, id, key)
}

/// [`device_with_seminar`], its second lesson moved to Studio 2.
fn seeded_device(label: &str) -> (WorkspaceService, String, String) {
    let (device, id, key) = device_with_seminar(label);
    set_room(&device, &key, "Studio 2", RoomScope::Once).unwrap();
    (device, id, key)
}

fn move_class_and_set_room(device: &WorkspaceService, id: &str, target_room: &str) {
    let existing = device.read_back().unwrap();
    let editing = app_rules::workspace::records::EditedRow::current(course(&existing, id)).unwrap();
    mutate(
        device,
        WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Seminar","meetings":[
                {"days":[1],"periods":[],"startTime":"10:45","endTime":"12:25","room":target_room},
                {"days":[1],"periods":[],"startTime":"13:00","endTime":"14:40","room":"Studio"}
            ]}),
            term_id: "2026-1Q".into(),
            editing: Some(editing),
        },
    );
}

fn attach_waiting_change(device: &WorkspaceService, time: &str) {
    let read = device.read_back().unwrap();
    let reviews = occurrence::session_reviews(&read.workspace, &read.school).unwrap();
    assert_eq!(reviews.len(), 1);
    let r = &reviews[0];
    let candidate = r
        .candidates
        .iter()
        .find(|c| c.start_time == time && c.date == r.changed.date)
        .unwrap();
    let settled = mutate(
        device,
        WorkspaceIntent::DecideSession {
            review: r.id.clone(),
            version: r.version.clone(),
            decision: SessionDecision::Attach {
                date: candidate.date.clone(),
                start_time: time.into(),
                end_time: candidate.end_time.clone(),
            },
        },
    );
    assert!(
        occurrence::session_reviews(&settled.workspace, &settled.school)
            .unwrap()
            .is_empty()
    );
}

fn merged_on_a_third_device(a: &WorkspaceService, b: &WorkspaceService, label: &str) -> ReadBack {
    let left = a.store.export_document().unwrap();
    let right = b.store.export_document().unwrap();
    let merged = app_rules::merge::cloud::merge(&left, &right);
    assert_eq!(
        merged["tables"]["session_records"],
        app_rules::merge::cloud::merge(&right, &left)["tables"]["session_records"]
    );
    replica_of(label, &merged).read_back().unwrap()
}

fn shown_on(c: &ReadBack, key: &str) -> Vec<occurrence::Occurrence> {
    use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
    let date = occurrence::key_date(key).unwrap();
    let week = WorkspaceQuery::TimetableWeeks {
        monday: date.into(),
        reach: 0,
    };
    let Ok(WorkspaceQueryResult::TimetableWeeks(weeks)) =
        crate::read_models::schedule::query(&c.workspace, &c.school, week)
    else {
        panic!("expected a timetable")
    };
    weeks[0]
        .agendas
        .iter()
        .flat_map(|d| &d.occurrences)
        .filter(|b| b.date == date)
        .cloned()
        .collect()
}

fn quiz_offline_while_the_change_is_attached(label: &str, destination: Option<&str>) {
    let (a, id, key) = seeded_device(&format!("cloud-{label}-a"));
    let b = replica_of(
        &format!("cloud-{label}-b"),
        &a.store.export_document().unwrap(),
    );
    let changed = mutate(
        &b,
        WorkspaceIntent::MarkSession {
            key: key.clone(),
            mark: "quiz".into(),
        },
    );
    assert!(changed.workspace["sessionRecords"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["mark"]["mine"] == "quiz"));
    let expected = if let Some(room) = destination {
        move_class_and_set_room(&a, &id, room);
        attach_waiting_change(&a, "10:45");
        "10:45"
    } else {
        set_room(&a, &key, "", RoomScope::Once).unwrap();
        "08:50"
    };
    let c = merged_on_a_third_device(&a, &b, &format!("cloud-{label}-c"));
    let shown = shown_on(&c, &key);
    assert_eq!(shown.len(), if destination.is_some() { 2 } else { 1 });
    let reviews = occurrence::session_reviews(&c.workspace, &c.school).unwrap();
    assert!(reviews.is_empty());
    if destination == Some("Studio") {
        assert!(
            shown
                .iter()
                .any(|r| r.quiz == Some(true) && r.start_time == expected),
            "offline quiz lost in {label}"
        );
    } else {
        assert!(occurrence::person_layer(&c.workspace, &id).is_empty());
        assert!(shown.iter().all(|r| r.quiz != Some(true)));
        assert_eq!(
            shown
                .iter()
                .find(|r| r.start_time == expected)
                .unwrap()
                .room,
            destination.unwrap_or("Studio")
        );
    }
}

/// One device attaches the change to the lesson the school moved it to while
/// another marks it as a quiz offline: the quiz goes with the change.
#[test]
fn a_quiz_marked_offline_follows_the_change_to_the_lesson_chosen() {
    quiz_offline_while_the_change_is_attached("quiz", Some("Studio"));
}

#[test]
fn a_change_attached_where_the_room_matches_goes_by_its_newer_removal() {
    quiz_offline_while_the_change_is_attached("matched", Some("Studio 2"));
}

#[test]
fn clearing_the_last_field_after_an_offline_quiz_removes_the_change() {
    quiz_offline_while_the_change_is_attached("clear", None);
}

/// Two devices choose different lessons for one change: it stays one change,
/// on the lesson chosen last.
#[test]
fn two_devices_choosing_lessons_for_one_change_keep_the_newer_choice() {
    the_later_choice_of_a_lesson_holds_whole("cloud-choice", false, "Studio", false);
}

/// A change with nothing left to say stops affecting the timetable, and an
/// older copy imported after a newer source edit does not bring it back.
#[test]
fn clearing_the_last_field_follows_the_published_lesson() {
    let (a, id, key) = seeded_device("empty-diff-a");
    set_room(&a, &key, "", RoomScope::Once).unwrap();
    let mark = |mark: &str| {
        mutate(
            &a,
            WorkspaceIntent::MarkSession {
                key: key.clone(),
                mark: mark.into(),
            },
        )
    };
    let quiz = mark("quiz");
    assert_eq!(shown_on(&quiz, &key)[0].quiz, Some(true));
    let older = a.store.export_document().unwrap();
    let cleared = mark("class");
    assert!(occurrence::person_layer(&cleared.workspace, &id).is_empty());
    let editing = app_rules::workspace::records::EditedRow::current(course(&cleared, &id)).unwrap();
    mutate(
        &a,
        WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Seminar","meetings":[{"days":[1],"periods":[],"startTime":"08:50","endTime":"10:30","room":"Studio 3"}]}),
            term_id: "2026-1Q".into(),
            editing: Some(editing),
        },
    );
    let b = replica_of("empty-diff-b", &a.store.export_document().unwrap());
    b.store
        .merge_cloud_data(&older, store::WorkspaceChangeSource::CloudSync)
        .unwrap();
    let current = b.read_back().unwrap();
    assert!(occurrence::person_layer(&current.workspace, &id).is_empty());
    let shown = shown_on(&current, &key);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].room, "Studio 3");
    assert_ne!(shown[0].quiz, Some(true));
    assert_ne!(shown[0].overridden, Some(true));
    assert!(
        occurrence::session_reviews(&current.workspace, &current.school)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_newer_mark_brings_back_a_change_removed_on_another_device() {
    let (a, _, key) = seeded_device("later-write-a");
    let b = replica_of("later-write-b", &a.store.export_document().unwrap());
    set_room(&a, &key, "", RoomScope::Once).unwrap();
    mutate(
        &b,
        WorkspaceIntent::MarkSession {
            key: key.clone(),
            mark: "quiz".into(),
        },
    );
    let c = merged_on_a_third_device(&a, &b, "later-write-c");
    let shown = shown_on(&c, &key);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].quiz, Some(true));
    assert!(occurrence::session_reviews(&c.workspace, &c.school)
        .unwrap()
        .is_empty());
}

#[test]
fn a_newer_room_brings_back_a_change_removed_on_another_device() {
    let (a, _, key) = seeded_device("later-room-a");
    let b = replica_of("later-room-b", &a.store.export_document().unwrap());
    set_room(&a, &key, "", RoomScope::Once).unwrap();
    set_room(&b, &key, "Studio 4", RoomScope::Once).unwrap();
    let c = merged_on_a_third_device(&a, &b, "later-room-c");
    let shown = shown_on(&c, &key);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].room, "Studio 4");
    assert!(occurrence::session_reviews(&c.workspace, &c.school)
        .unwrap()
        .is_empty());
}

/// Two devices settle the same waiting change offline of each other; the
/// later attaches it to 13:00, published in Studio. The later choice holds
/// whole: its lesson, whether the lesson is the person's own, and each field
/// rebased on it, whatever the earlier choice (keeping the class as one's
/// own, or attaching it to 10:45, published in `room_at_1045`) made of
/// them. A quiz marked before both goes with the change. Either device
/// importing the other's copy, and one first reading the merged copy, shows
/// the later choice and asks nothing again.
fn the_later_choice_of_a_lesson_holds_whole(
    label: &str,
    earlier_personal: bool,
    room_at_1045: &str,
    quiz: bool,
) {
    let (a, id, key) = seeded_device(&format!("{label}-a"));
    if quiz {
        let mark = WorkspaceIntent::MarkSession {
            key: key.clone(),
            mark: "quiz".into(),
        };
        mutate(&a, mark);
    }
    move_class_and_set_room(&a, &id, room_at_1045);
    let b = replica_of(&format!("{label}-b"), &a.store.export_document().unwrap());
    if earlier_personal {
        let current = a.read_back().unwrap();
        let waiting = occurrence::session_reviews(&current.workspace, &current.school).unwrap();
        assert_eq!(waiting.len(), 1);
        let decide = WorkspaceIntent::DecideSession {
            review: waiting[0].id.clone(),
            version: waiting[0].version.clone(),
            decision: SessionDecision::Personal,
        };
        let kept = mutate(&a, decide);
        assert!(occurrence::session_reviews(&kept.workspace, &kept.school)
            .unwrap()
            .is_empty());
    } else {
        attach_waiting_change(&a, "10:45");
    }
    attach_waiting_change(&b, "13:00");
    let chosen = shown_on(&b.read_back().unwrap(), &key)
        .into_iter()
        .find(|v| v.start_time == "13:00")
        .unwrap();
    assert_eq!(chosen.room, "Studio 2");
    assert_eq!(chosen.quiz == Some(true), quiz);
    let left = a.store.export_document().unwrap();
    let right = b.store.export_document().unwrap();
    let merged = app_rules::merge::cloud::merge(&left, &right);
    let row = &merged["tables"]["session_records"][0];
    assert!(
        app_rules::schedule::session_diff::check_record(row).is_ok(),
        "two accepted choices merged into a change no device can read"
    );
    assert_eq!(
        row["target"],
        right["tables"]["session_records"][0]["target"]
    );
    let c = merged_on_a_third_device(&a, &b, &format!("{label}-c"));
    for (device, remote) in [(&a, &right), (&b, &left)] {
        device
            .store
            .merge_cloud_data(remote, store::WorkspaceChangeSource::CloudSync)
            .unwrap();
        let local = device.read_back().unwrap();
        let stored = &local.workspace["sessionRecords"][0];
        for field in ["target", "presence", "room", "mark"] {
            assert_eq!(stored[field], row[field], "an import differs on {field}");
        }
    }
    assert!(
        occurrence::session_reviews(&c.workspace, &c.school)
            .unwrap()
            .is_empty(),
        "a settled change asks again after sync"
    );
    let seen = shown_on(&c, &key);
    assert_eq!(seen.len(), 2);
    let result = seen.iter().find(|v| v.start_time == "13:00").unwrap();
    assert_eq!(result.room, chosen.room, "the later choice lost its room");
    assert_eq!(result.quiz, chosen.quiz);
    let other = seen.iter().find(|v| v.start_time == "10:45").unwrap();
    assert_eq!(other.room, room_at_1045, "the earlier choice still shows");
}

#[test]
fn a_later_attachment_outranks_keeping_the_class_as_ones_own() {
    the_later_choice_of_a_lesson_holds_whole("choice-own", true, "Studio", false);
}

#[test]
fn a_later_attachment_keeps_its_rooms_own_base() {
    the_later_choice_of_a_lesson_holds_whole("choice-base", false, "Studio 3", false);
}

#[test]
fn a_later_attachment_keeps_a_room_the_earlier_one_cleared() {
    the_later_choice_of_a_lesson_holds_whole("choice-cleared", false, "Studio 2", true);
}

/// Two devices hold the same old cancellation of the seminar's second
/// lesson. One converts it and marks the lesson `new_mark`; the other
/// converts it later, offline of that. Both conversions are one record, as
/// old as the cancellation, so the person's newer mark holds on every device,
/// a class running again (which takes the record away) included.
fn a_later_conversion_keeps_the_newer_mark(new_mark: &str) {
    let (a, id, key) = device_with_seminar(&format!("convert-{new_mark}-a"));
    let saved = a.read_back().unwrap();
    let class =
        lesson_plan::course_classes(&saved.workspace, &saved.school, &id).unwrap()[1].clone();
    a.store
        .put_user_record(
            "schedule_overrides",
            json!({"targetKey":format!("{id}-weekly-0-{}",class.date),"targetKind":"course","mark":"cancelled","hidden":false}),
        )
        .unwrap();
    let old = a.store.export_document().unwrap();
    a.store
        .convert_legacy_sessions(store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    let mark = WorkspaceIntent::MarkSession {
        key: key.clone(),
        mark: new_mark.into(),
    };
    let expected = shown_on(&mutate(&a, mark), &key)[0].mark;
    assert_ne!(expected, Some(occurrence::SessionMark::Cancelled));
    let b = replica_of(&format!("convert-{new_mark}-b"), &old);
    let a_doc = a.store.export_document().unwrap();
    let b_doc = b.store.export_document().unwrap();
    assert_eq!(
        a_doc["tables"]["session_records"][0]["id"], b_doc["tables"]["session_records"][0]["id"],
        "two conversions of one old change are two records"
    );
    let mut views = vec![merged_on_a_third_device(
        &a,
        &b,
        &format!("convert-{new_mark}-c"),
    )];
    for (device, doc) in [(&a, &b_doc), (&b, &a_doc)] {
        device
            .store
            .merge_cloud_data(doc, store::WorkspaceChangeSource::CloudSync)
            .unwrap();
        views.push(device.read_back().unwrap());
    }
    let marks: Vec<_> = views
        .iter()
        .map(|view| shown_on(view, &key)[0].mark)
        .collect();
    assert_eq!(
        marks,
        vec![expected; 3],
        "a later conversion overrode the newer {new_mark}"
    );
}

#[test]
fn a_later_conversion_keeps_a_quiz_marked_since() {
    a_later_conversion_keeps_the_newer_mark("quiz");
}

#[test]
fn a_later_conversion_keeps_a_class_running_again_since() {
    a_later_conversion_keeps_the_newer_mark("class");
}

/// The old format drew a weekly class on a day teaching another weekday's
/// timetable only because the person marked it as running. Converted, it
/// is a lesson of their own, and still shows.
#[test]
fn a_class_marked_running_on_a_replacement_day_stays_after_conversion() {
    let (a, id, _) = device_with_seminar("convert-replacement");
    let date = "2026-05-18";
    mutate(
        &a,
        WorkspaceIntent::SaveCalendarException {
            draft: json!({"date":date,"type":"replacement","replacementDay":2,"label":"Tuesday classes"}),
            editing: None,
        },
    );
    let key = format!("{id}-weekly-0-{date}");
    assert!(shown_on(&a.read_back().unwrap(), &key).is_empty());
    a.store
        .put_user_record(
            "schedule_overrides",
            json!({"targetKey":key,"targetKind":"course","mark":"class","hidden":false}),
        )
        .unwrap();
    let before = shown_on(&a.read_back().unwrap(), &key);
    assert_eq!(before.len(), 1);
    a.store
        .convert_legacy_sessions(store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    let read = a.read_back().unwrap();
    let after = shown_on(&read, &key);
    assert_eq!(after.len(), 1, "a class vanished during conversion");
    assert_eq!(after[0].mark, before[0].mark);
    assert_eq!(after[0].start_time, before[0].start_time);
    assert!(!rows(&read.workspace, "scheduleOverrides")
        .unwrap()
        .any(is_live));
}

/// A class date the person added, with a quiz, where a class they moved
/// from Monday now stands too. Converted, the added date stays theirs, quiz
/// and all, and the two lessons in one slot wait for the person.
#[test]
fn an_added_date_a_moved_class_also_holds_waits_for_the_person() {
    let (a, id, _) = device_with_seminar("convert-added");
    let date = "2026-04-14";
    let old_key = format!("{id}-extra-{date}");
    a.store
        .put_user_record(
            "course_overrides",
            json!({"courseId":id,"sourceKey":id,"extraClasses":[date]}),
        )
        .unwrap();
    a.store
        .put_user_record(
            "schedule_overrides",
            json!({"targetKey":old_key,"targetKind":"course","mark":"quiz","hidden":false}),
        )
        .unwrap();
    a.store
        .put_user_record(
            "schedule_overrides",
            json!({"targetKey":format!("{id}-weekly-0-2026-04-13"),"targetKind":"course","date":date,"hidden":false}),
        )
        .unwrap();
    a.store
        .convert_legacy_sessions(store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    let current = a.read_back().unwrap();
    // The added date and its quiz are records of one lesson of the person's.
    let added: Vec<_> = rows(&current.workspace, "sessionRecords")
        .unwrap()
        .filter(|r| {
            is_live(r) && r["target"]["added"] == true && r["target"]["slot"]["date"] == date
        })
        .collect();
    assert!(
        added.iter().any(|r| r["presence"]["mine"] == true),
        "the added date was lost"
    );
    assert!(
        added.iter().any(|r| r["mark"]["mine"] == "quiz"),
        "its quiz was lost"
    );
    assert!(!rows(&current.workspace, "scheduleOverrides")
        .unwrap()
        .any(is_live));
    let waiting = occurrence::session_reviews(&current.workspace, &current.school).unwrap();
    assert!(waiting
        .iter()
        .all(|r| r.issue == occurrence::SessionIssue::Occupied));
    assert_eq!(waiting.len(), 2);
}

/// Two devices first change one lesson offline of each other, its room on
/// one and its mark on the other. Both changes show on the one lesson.
#[test]
fn first_changes_of_one_lesson_on_two_devices_both_show() {
    let (a, _, key) = device_with_seminar("first-edits-a");
    let b = replica_of("first-edits-b", &a.store.export_document().unwrap());
    set_room(&a, &key, "Studio 2", RoomScope::Once).unwrap();
    let quiz = WorkspaceIntent::MarkSession {
        key: key.clone(),
        mark: "quiz".into(),
    };
    mutate(&b, quiz);
    let read = merged_on_a_third_device(&a, &b, "first-edits-c");
    let shown = shown_on(&read, &key);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].room, "Studio 2");
    assert_eq!(shown[0].quiz, Some(true));
}

/// The seminar's timetable as 08:50, 10:45 and 13:00 again, after
/// [`move_class_and_set_room`] took the 08:50 meeting away.
fn publish_the_morning_again(device: &WorkspaceService, id: &str) {
    let now = device.read_back().unwrap();
    let editing = app_rules::workspace::records::EditedRow::current(course(&now, id)).unwrap();
    mutate(
        device,
        WorkspaceIntent::SaveCourse {
            draft: json!({"title":"Seminar","meetings":[
                {"days":[1],"periods":[],"startTime":"08:50","endTime":"10:30","room":"Studio"},
                {"days":[1],"periods":[],"startTime":"10:45","endTime":"12:25","room":"Studio"},
                {"days":[1],"periods":[],"startTime":"13:00","endTime":"14:40","room":"Studio"}
            ]}),
            term_id: "2026-1Q".into(),
            editing: Some(editing),
        },
    );
}

/// A change attached to 10:45 names that lesson: a lesson published again
/// at 08:50, where the change was first made, is another one, and marking
/// it leaves the change at 10:45.
#[test]
fn a_lesson_published_again_where_a_change_was_made_is_another_lesson() {
    let (a, id, key) = seeded_device("published-again");
    move_class_and_set_room(&a, &id, "Studio");
    attach_waiting_change(&a, "10:45");
    publish_the_morning_again(&a, &id);
    let quiz = WorkspaceIntent::MarkSession {
        key: key.clone(),
        mark: "quiz".into(),
    };
    let shown = shown_on(&mutate(&a, quiz), &key);
    assert!(shown
        .iter()
        .any(|v| v.start_time == "08:50" && v.quiz == Some(true)));
    assert!(
        shown
            .iter()
            .any(|v| v.start_time == "10:45" && v.room == "Studio 2"),
        "marking the lesson published again took the attached change"
    );
}

/// A change attached to 10:45 on one device, and a quiz marked at 10:45 on
/// another: two changes of one lesson, which both hold.
#[test]
fn a_change_attached_where_another_device_marked_a_quiz_keeps_both() {
    let (a, id, key) = device_with_seminar("attached-quiz");
    let b = replica_of("attached-quiz-b", &a.store.export_document().unwrap());
    set_room(&a, &key, "Studio 2", RoomScope::Once).unwrap();
    move_class_and_set_room(&a, &id, "Studio");
    attach_waiting_change(&a, "10:45");
    move_class_and_set_room(&b, &id, "Studio");
    let destination = shown_on(&b.read_back().unwrap(), &key)
        .into_iter()
        .find(|v| v.start_time == "10:45")
        .unwrap();
    let quiz = WorkspaceIntent::MarkSession {
        key: destination.key,
        mark: "quiz".into(),
    };
    mutate(&b, quiz);
    let shown = shown_on(&merged_on_a_third_device(&a, &b, "attached-quiz-c"), &key);
    assert!(shown
        .iter()
        .any(|v| v.start_time == "10:45" && v.room == "Studio 2" && v.quiz == Some(true)));
}

/// Both devices come to the same timetable, 08:50 published again, but
/// only one knows the room change was attached to 10:45. A quiz the other
/// marks at 08:50 is a change of that lesson: it does not pull the room
/// change back to 08:50.
#[test]
fn a_quiz_on_a_lesson_published_again_leaves_a_change_attached_elsewhere() {
    let (a, id, key) = device_with_seminar("unseen-attachment");
    let b = replica_of("unseen-attachment-b", &a.store.export_document().unwrap());
    set_room(&a, &key, "Studio 2", RoomScope::Once).unwrap();
    move_class_and_set_room(&a, &id, "Studio");
    attach_waiting_change(&a, "10:45");
    publish_the_morning_again(&a, &id);
    publish_the_morning_again(&b, &id);
    let quiz = WorkspaceIntent::MarkSession {
        key: key.clone(),
        mark: "quiz".into(),
    };
    mutate(&b, quiz);
    let shown = shown_on(
        &merged_on_a_third_device(&a, &b, "unseen-attachment-c"),
        &key,
    );
    assert!(shown
        .iter()
        .any(|v| v.start_time == "08:50" && v.quiz == Some(true) && v.room == "Studio"));
    assert!(shown
        .iter()
        .any(|v| v.start_time == "10:45" && v.room == "Studio 2" && v.quiz != Some(true)));
}

/// The same edits, converted in a different order, show the same timetable:
/// converting each device's copy and merging them is converting the merged
/// copy (slotledger `7crxyp`, `h2k8tb`).
mod migration_order {
    use super::*;
    use app_rules::merge::{cloud, local_edit};
    use lesson_plan::ClassStatus;
    use occurrence::SessionMark::{self, Class, Quiz};
    use store::WorkspaceChangeSource::CloudSync;

    enum Device {
        A,
        B,
    }

    /// One device's copy of `base` after one edit of its one `table` row, as
    /// the store's own writer stamps it: device A's a moment before B's.
    fn branch(
        base: &Value,
        device: Device,
        table: &str,
        edit: impl FnOnce(&mut Value, &str),
    ) -> Value {
        let mut doc = base.clone();
        let t0 =
            chrono::DateTime::parse_from_rfc3339(base["exportedAt"].as_str().unwrap()).unwrap();
        let (ms, device) = match device {
            Device::A => (1, "A"),
            Device::B => (2, "B"),
        };
        let at = (t0 + chrono::TimeDelta::milliseconds(ms)).to_rfc3339();
        doc["exportedAt"] = json!(at);
        let [row] = doc["tables"][table].as_array_mut().unwrap().as_mut_slice() else {
            panic!("expected exactly one {table} row");
        };
        let prior = row.clone();
        edit(row, &at);
        let rev = prior["rev"].as_u64().unwrap() + 1;
        assert!(local_edit::edit(table, Some(&prior), row, rev, &at, device).unwrap());
        doc
    }

    fn waiting(view: &ReadBack) -> usize {
        occurrence::session_reviews(&view.workspace, &view.school)
            .unwrap()
            .len()
    }

    type Day = (Vec<(String, SessionMark, String)>, usize);

    fn day(view: &ReadBack, key: &str) -> Day {
        let shown = shown_on(view, key)
            .into_iter()
            .map(|o| (o.start_time, o.mark.unwrap(), o.room))
            .collect();
        (shown, waiting(view))
    }

    /// One device takes the last change of a lesson back; the other then
    /// adds a meeting on another day. The change stays taken back.
    #[test]
    fn a_meeting_added_after_a_removal_does_not_bring_the_change_back() {
        let (source, key, _) = device_with_old_change("p11", json!({"mark":"cancelled"}));
        let base = source.store.export_document().unwrap();
        let a = branch(&base, Device::A, "schedule_overrides", |r, at| {
            r["deletedAt"] = json!(at)
        });
        let b = branch(&base, Device::B, "manual_courses", |c, _| {
            let mut wednesday = c["meetings"][0].clone();
            wednesday["days"] = json!([3]);
            c["meetings"].as_array_mut().unwrap().push(wednesday);
        });
        let control = replica_of("p11-first", &cloud::merge(&a, &b));
        let expected = day(&control.read_back().unwrap(), &key);
        assert_eq!(
            expected,
            (vec![("08:50".into(), Class, "Studio".into())], 0)
        );

        let left = replica_of("p11-a", &a);
        let right = replica_of("p11-b", &b);
        let split = day(&merged_on_a_third_device(&left, &right, "p11-c"), &key);
        right.store.merge_cloud_data(&a, CloudSync).unwrap();
        let late = day(&right.read_back().unwrap(), &key);
        assert_eq!([split, late], [expected.clone(), expected]);
    }

    /// One device moves the first meeting to 07:00 and adds one at 08:50; the
    /// other then changes only the room of the old change. The change stays
    /// on the lesson the newer meetings place it on, the new room with it,
    /// and a quiz marked there stays there.
    #[test]
    fn a_room_changed_after_the_meetings_moved_does_not_move_the_change() {
        let (source, key, _) = device_with_old_change("p12", json!({"room":"Studio 2"}));
        let base = source.store.export_document().unwrap();
        let a = branch(&base, Device::A, "manual_courses", |c, _| {
            let mut early = c["meetings"][0].clone();
            early["startTime"] = json!("07:00");
            early["endTime"] = json!("08:40");
            c["meetings"].as_array_mut().unwrap().insert(0, early);
        });
        let b = branch(&base, Device::B, "schedule_overrides", |r, _| {
            r["room"] = json!("Studio 3")
        });
        let mark_early = |device: &WorkspaceService| {
            let early = shown_on(&device.read_back().unwrap(), &key)
                .into_iter()
                .find(|o| o.start_time == "07:00")
                .unwrap();
            mutate(
                device,
                WorkspaceIntent::MarkSession {
                    key: early.key,
                    mark: "quiz".into(),
                },
            )
        };
        let control = replica_of("p12-first", &cloud::merge(&a, &b));
        let plain_expected = day(&control.read_back().unwrap(), &key);
        let expected = day(&mark_early(&control), &key);
        assert_eq!(
            expected,
            (
                vec![
                    ("07:00".into(), Quiz, "Studio 3".into()),
                    ("08:50".into(), Class, "Studio".into()),
                ],
                0
            )
        );

        let left = replica_of("p12-a", &a);
        let right = replica_of("p12-b", &b);
        let plain = day(&merged_on_a_third_device(&left, &right, "p12-plain"), &key);
        let before = day(&mark_early(&left), &key);
        assert!(before
            .0
            .iter()
            .any(|(time, mark, _)| time == "07:00" && *mark == Quiz));
        let split = day(&merged_on_a_third_device(&left, &right, "p12-c"), &key);
        assert_eq!([plain, split], [plain_expected, expected]);
    }

    /// A device converts an added date first; a quiz the old version marked
    /// on that date arrives after. The quiz is on the converted lesson.
    #[test]
    fn a_quiz_marked_on_an_added_date_after_it_was_converted_holds() {
        let (source, id, _) = device_with_seminar("p13");
        let date = "2026-04-14";
        source
            .store
            .put_user_record(
                "course_overrides",
                json!({"courseId":id,"sourceKey":id,"extraClasses":[date]}),
            )
            .unwrap();
        let stale = replica_of("p13-b", &source.store.export_document().unwrap());
        let state = |device: &WorkspaceService| {
            let view = device.read_back().unwrap();
            let statuses = lesson_plan::course_classes(&view.workspace, &view.school, &id)
                .unwrap()
                .into_iter()
                .filter(|c| c.date == date)
                .map(|c| c.status)
                .collect::<Vec<_>>();
            (statuses, waiting(&view))
        };
        assert_eq!(state(&stale), (vec![ClassStatus::Added], 0));
        let change = json!({
            "targetKey": format!("{id}-extra-{date}"),
            "targetKind":"course", "mark":"quiz", "hidden":false
        });
        source
            .store
            .put_user_record("schedule_overrides", change)
            .unwrap();
        let complete = source.store.export_document().unwrap();
        let expected = state(&replica_of("p13-first", &complete));
        assert_eq!(expected, (vec![ClassStatus::Quiz], 0));

        stale.store.merge_cloud_data(&complete, CloudSync).unwrap();
        let late = state(&stale);
        let fresh = state(&replica_of(
            "p13-c",
            &stale.store.export_document().unwrap(),
        ));
        assert_eq!([late, fresh], [expected.clone(), expected]);
    }

    /// One device, on the old version, moves only the meetings; the other
    /// converts its copy first and reads the first one's after. The old
    /// change is placed again over the newer meetings, as converting the
    /// merged copy places it.
    #[test]
    fn a_copy_converted_first_places_the_change_over_newer_meetings() {
        let (source, key, _) = device_with_old_change("late-m", json!({"mark":"cancelled"}));
        let base = source.store.export_document().unwrap();
        let a = branch(&base, Device::A, "manual_courses", |row, _| {
            let mut early = row["meetings"][0].clone();
            early["startTime"] = json!("07:00");
            early["endTime"] = json!("08:40");
            row["meetings"].as_array_mut().unwrap().insert(0, early);
        });
        let current = replica_of("late-m-a", &a);
        let stale = replica_of("late-m-b", &base);
        let expected = day(&current.read_back().unwrap(), &key);
        assert_eq!(expected.0[0].0, "07:00");
        assert_eq!(expected.0[0].1, SessionMark::Cancelled);
        assert_eq!(expected.0[1].1, Class);
        assert_eq!(expected.1, 0);
        assert_eq!(
            day(
                &merged_on_a_third_device(&current, &stale, "late-m-split"),
                &key
            ),
            expected
        );
        stale.store.merge_cloud_data(&a, CloudSync).unwrap();
        let late = day(&stale.read_back().unwrap(), &key);
        let fresh = replica_of("late-m-c", &stale.store.export_document().unwrap());
        assert_eq!(
            [late, day(&fresh.read_back().unwrap(), &key)],
            [expected.clone(), expected]
        );
    }

    const EXTRA: &str = "2026-04-14";

    fn added_seminar(label: &str) -> (WorkspaceService, String) {
        let (source, id, _) = device_with_seminar(label);
        source
            .store
            .put_user_record(
                "course_overrides",
                json!({"courseId":id,"sourceKey":id,"extraClasses":[EXTRA]}),
            )
            .unwrap();
        (source, id)
    }

    fn mark_old_date(source: &WorkspaceService, id: &str) -> Value {
        source.store.put_user_record(
                "schedule_overrides",
                json!({"targetKey":format!("{id}-extra-{EXTRA}"),"targetKind":"course","hidden":false,"mark":"quiz"}),
            ).unwrap();
        source.store.export_document().unwrap()
    }

    fn extra(view: &ReadBack, id: &str) -> (Vec<(String, ClassStatus)>, usize) {
        use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
        let query = WorkspaceQuery::TimetableWeeks {
            monday: "2026-04-13".into(),
            reach: 0,
        };
        let Ok(WorkspaceQueryResult::TimetableWeeks(weeks)) =
            crate::read_models::schedule::query(&view.workspace, &view.school, query)
        else {
            panic!("expected a timetable")
        };
        let shown = lesson_plan::course_classes(&view.workspace, &view.school, id)
            .unwrap()
            .into_iter()
            .filter(|c| c.date == EXTRA)
            .map(|c| {
                let block = weeks[0]
                    .agendas
                    .iter()
                    .flat_map(|d| &d.occurrences)
                    .find(|b| b.date == EXTRA && c.keys.contains(&b.key))
                    .unwrap();
                (block.start_time.clone(), c.status)
            })
            .collect();
        (shown, waiting(view))
    }

    /// Both devices have a quiz on an added date; one, on the old version,
    /// cancels and marks the quiz again. Converting the other's copy first,
    /// then the first's, keeps the quiz.
    #[test]
    fn a_quiz_written_again_on_a_converted_date_stays_a_quiz() {
        let (source, id) = added_seminar("late-q");
        let base = mark_old_date(&source, &id);
        let temp = branch(&base, Device::A, "schedule_overrides", |r, _| {
            r["mark"] = json!("cancelled")
        });
        let a = branch(&temp, Device::A, "schedule_overrides", |r, _| {
            r["mark"] = json!("quiz")
        });
        let current = replica_of("late-q-a", &a);
        let stale = replica_of("late-q-b", &base);
        let expected = extra(&current.read_back().unwrap(), &id);
        assert_eq!(expected, (vec![("08:50".into(), ClassStatus::Quiz)], 0));
        assert_eq!(extra(&stale.read_back().unwrap(), &id), expected);
        assert_eq!(
            extra(
                &merged_on_a_third_device(&current, &stale, "late-q-split"),
                &id
            ),
            expected
        );
        stale.store.merge_cloud_data(&a, CloudSync).unwrap();
        let late = extra(&stale.read_back().unwrap(), &id);
        let fresh = replica_of("late-q-c", &stale.store.export_document().unwrap());
        assert_eq!(
            [late, extra(&fresh.read_back().unwrap(), &id)],
            [expected.clone(), expected]
        );
    }

    fn replace_added(stale: &WorkspaceService, id: &str) -> (Vec<(String, ClassStatus)>, usize) {
        let edit_days = |draft| WorkspaceIntent::EditClassDays {
            course_id: id.to_owned(),
            draft,
        };
        let gone = mutate(
            stale,
            edit_days(lesson_plan::ClassDayDraft {
                remove: vec![EXTRA.into()],
                ..Default::default()
            }),
        );
        assert_eq!(extra(&gone, id), (vec![], 0));
        move_class_and_set_room(stale, id, "Lab");
        let replacement = mutate(
            stale,
            edit_days(lesson_plan::ClassDayDraft {
                add: vec![EXTRA.into()],
                ..Default::default()
            }),
        );
        let expected = extra(&replacement, id);
        assert_eq!(expected, (vec![("10:45".into(), ClassStatus::Added)], 0));
        expected
    }

    /// One device, on the old version, marks a quiz on an added 08:50 lesson;
    /// the other converts first, removes that lesson and adds one at 10:45.
    /// The quiz goes with the removed lesson, not the new one.
    #[test]
    fn a_quiz_on_a_removed_added_lesson_does_not_move_to_a_new_one() {
        let (source, id) = added_seminar("late-r");
        let base = source.store.export_document().unwrap();
        let a = mark_old_date(&source, &id);
        let current = replica_of("late-r-a", &a);
        let stale = replica_of("late-r-b", &base);
        let expected = replace_added(&stale, &id);
        let split = extra(
            &merged_on_a_third_device(&current, &stale, "late-r-split"),
            &id,
        );
        assert_eq!(split, expected);
        stale.store.merge_cloud_data(&a, CloudSync).unwrap();
        let late = extra(&stale.read_back().unwrap(), &id);
        let fresh = replica_of("late-r-c", &stale.store.export_document().unwrap());
        assert_eq!(
            [late, extra(&fresh.read_back().unwrap(), &id)],
            [expected.clone(), expected]
        );
    }

    fn keep_monday(a: &WorkspaceService, key: &str) -> Day {
        let before = a.read_back().unwrap();
        assert_eq!(waiting(&before), 1);
        let reviews = occurrence::session_reviews(&before.workspace, &before.school).unwrap();
        mutate(
            a,
            WorkspaceIntent::DecideSession {
                review: reviews[0].id.clone(),
                version: reviews[0].version.clone(),
                decision: SessionDecision::Personal,
            },
        );
        let expected = day(&a.read_back().unwrap(), key);
        assert_eq!(
            expected,
            (vec![("08:50".into(), Class, "Studio 2".into())], 0)
        );
        expected
    }

    /// One device keeps a waiting old change as the person's own lesson;
    /// the other, on the old version, adds a Friday meeting, then converts.
    /// The person's choice holds over the lesson the conversion works out.
    #[test]
    fn a_lesson_kept_as_ones_own_holds_over_a_later_conversion() {
        let (source, key, _) = device_with_old_change("late-f", json!({"room":"Studio 2"}));
        let mut row = source.store.user_rows("manual_courses").unwrap()[0].clone();
        row["meetings"][0]["days"] = json!([3]);
        let mut row = source.store.put_user_record("manual_courses", row).unwrap();
        let base = source.store.export_document().unwrap();
        let a = replica_of("late-f-a", &base);
        let expected = keep_monday(&a, &key);
        let control = replica_of("late-f-control", &base);
        assert_eq!(
            day(
                &merged_on_a_third_device(&a, &control, "late-f-before"),
                &key
            ),
            expected
        );

        let mut friday = row["meetings"][0].clone();
        friday["days"] = json!([5]);
        row["meetings"].as_array_mut().unwrap().push(friday);
        source.store.put_user_record("manual_courses", row).unwrap();
        let b = replica_of("late-f-b", &source.store.export_document().unwrap());
        let merged = merged_on_a_third_device(&a, &b, "late-f-c");
        assert_eq!(day(&merged, &key), expected);
    }

    /// An edit made on the old version, by one device, to a copy of the old
    /// format: what it changes and how.
    type OldEdit = (&'static str, fn(&Value, Device) -> Value);

    /// The four orders two devices' old copies can be converted and merged
    /// in: the merged copy converted (what every other order must show),
    /// each converted then merged on a third device, and each converted
    /// first then taking the other's old copy.
    fn orders<T: PartialEq + std::fmt::Debug>(
        label: &str,
        a: &Value,
        b: &Value,
        read: impl Fn(&ReadBack) -> T,
    ) -> Vec<String> {
        let control = read(
            &replica_of(&format!("{label}-m"), &cloud::merge(a, b))
                .read_back()
                .unwrap(),
        );
        let (left, right) = (
            replica_of(&format!("{label}-a"), a),
            replica_of(&format!("{label}-b"), b),
        );
        let mut seen = vec![(
            "each converted, then merged",
            read(&merged_on_a_third_device(
                &left,
                &right,
                &format!("{label}-c"),
            )),
        )];
        for (name, first, then) in [
            ("A converted first", &left, b),
            ("B converted first", &right, a),
        ] {
            first.store.merge_cloud_data(then, CloudSync).unwrap();
            seen.push((name, read(&first.read_back().unwrap())));
        }
        seen.into_iter()
            .filter(|(_, got)| *got != control)
            .map(|(order, got)| {
                format!(
                    "{label}: {order} shows {got:?}, the merged copy converted shows {control:?}"
                )
            })
            .collect()
    }

    fn row_edit(device: Device, base: &Value, edit: fn(&mut Value, &str)) -> Value {
        branch(base, device, "schedule_overrides", edit)
    }

    fn meetings_edit(device: Device, base: &Value, edit: fn(&mut Value)) -> Value {
        branch(base, device, "manual_courses", |row, _| {
            edit(&mut row["meetings"])
        })
    }

    /// Every pair of old-version edits two devices can make to one old
    /// change, a cancellation with a room on a Monday class, converted in
    /// every order: each order shows what converting the merged copy shows.
    #[test]
    fn every_pair_of_old_edits_to_a_change_converts_alike_in_any_order() {
        let edits: [OldEdit; 9] = [
            ("nothing", |base, _| base.clone()),
            ("room", |base, d| {
                row_edit(d, base, |r, _| r["room"] = json!("Studio 3"))
            }),
            ("quiz", |base, d| {
                row_edit(d, base, |r, _| r["mark"] = json!("quiz"))
            }),
            ("uncancel", |base, d| {
                row_edit(d, base, |r, _| {
                    r.as_object_mut().unwrap().remove("mark");
                })
            }),
            ("delete", |base, d| {
                row_edit(d, base, |r, at| r["deletedAt"] = json!(at))
            }),
            ("earlier", |base, d| {
                meetings_edit(d, base, |m| {
                    let mut early = m[0].clone();
                    early["startTime"] = json!("07:00");
                    early["endTime"] = json!("08:40");
                    m.as_array_mut().unwrap().insert(0, early);
                })
            }),
            ("wednesday", |base, d| {
                meetings_edit(d, base, |m| {
                    let mut other = m[0].clone();
                    other["days"] = json!([3]);
                    m.as_array_mut().unwrap().push(other);
                })
            }),
            ("longer", |base, d| {
                meetings_edit(d, base, |m| m[0]["endTime"] = json!("12:25"))
            }),
            ("to-wednesday", |base, d| {
                meetings_edit(d, base, |m| m[0]["days"] = json!([3]))
            }),
        ];
        let (source, key, _) = device_with_old_change(
            "matrix-change",
            json!({"mark": "cancelled", "room": "Studio 2"}),
        );
        let base = source.store.export_document().unwrap();
        let mut differ = Vec::new();
        for (a_name, a_edit) in edits {
            for (b_name, b_edit) in edits {
                let (a, b) = (a_edit(&base, Device::A), b_edit(&base, Device::B));
                let label = format!("change-{a_name}-{b_name}");
                differ.extend(orders(&label, &a, &b, |view| day(view, &key)));
            }
        }
        assert!(differ.is_empty(), "{}", differ.join("\n"));
    }

    fn quiz_edit(device: Device, base: &Value, edit: fn(&mut Value, &str)) -> Value {
        branch(base, device, "schedule_overrides", edit)
    }

    /// Every pair of old-version edits two devices can make to a class date
    /// the person added with a quiz on it, converted in every order: each
    /// order shows what converting the merged copy shows.
    #[test]
    fn every_pair_of_old_edits_to_an_added_date_converts_alike_in_any_order() {
        let edits: [OldEdit; 6] = [
            ("nothing", |base, _| base.clone()),
            ("cancel", |base, d| {
                quiz_edit(d, base, |r, _| r["mark"] = json!("cancelled"))
            }),
            ("again", |base, d| {
                let cancelled = match d {
                    Device::A => quiz_edit(Device::A, base, |r, _| r["mark"] = json!("cancelled")),
                    Device::B => quiz_edit(Device::B, base, |r, _| r["mark"] = json!("cancelled")),
                };
                quiz_edit(d, &cancelled, |r, _| r["mark"] = json!("quiz"))
            }),
            ("unmark", |base, d| {
                quiz_edit(d, base, |r, at| r["deletedAt"] = json!(at))
            }),
            ("drop-date", |base, d| {
                branch(base, d, "course_overrides", |r, _| {
                    r["extraClasses"] = json!([])
                })
            }),
            ("earlier", |base, d| {
                meetings_edit(d, base, |m| {
                    let mut early = m[0].clone();
                    early["startTime"] = json!("07:00");
                    early["endTime"] = json!("08:40");
                    m.as_array_mut().unwrap().insert(0, early);
                })
            }),
        ];
        let (source, id) = added_seminar("matrix-added");
        let base = mark_old_date(&source, &id);
        let mut differ = Vec::new();
        for (a_name, a_edit) in edits {
            for (b_name, b_edit) in edits {
                let (a, b) = (a_edit(&base, Device::A), b_edit(&base, Device::B));
                let label = format!("added-{a_name}-{b_name}");
                differ.extend(orders(&label, &a, &b, |view| extra(view, &id)));
            }
        }
        assert!(differ.is_empty(), "{}", differ.join("\n"));
    }

    /// An edit made on the new version, after converting: what it is.
    type NewEdit = (&'static str, fn(&WorkspaceService, &str));

    /// One device converts and then edits the lesson on the new version;
    /// the other edits the old change on the old version, before it, unseen.
    /// The new edit was made on what the first device showed, so no merged
    /// copy stands for it; every order shows one and the same timetable.
    #[test]
    fn every_old_edit_against_a_later_new_edit_converts_alike_in_any_order() {
        let old_edits: [OldEdit; 6] = [
            ("nothing", |base, _| base.clone()),
            ("room", |base, d| {
                row_edit(d, base, |r, _| r["room"] = json!("Studio 3"))
            }),
            ("quiz", |base, d| {
                row_edit(d, base, |r, _| r["mark"] = json!("quiz"))
            }),
            ("uncancel", |base, d| {
                row_edit(d, base, |r, _| {
                    r.as_object_mut().unwrap().remove("mark");
                })
            }),
            ("delete", |base, d| {
                row_edit(d, base, |r, at| r["deletedAt"] = json!(at))
            }),
            ("wednesday", |base, d| {
                meetings_edit(d, base, |m| {
                    let mut other = m[0].clone();
                    other["days"] = json!([3]);
                    m.as_array_mut().unwrap().push(other);
                })
            }),
        ];
        let new_edits: [NewEdit; 3] = [
            ("quiz", |device, key| {
                let intent = WorkspaceIntent::MarkSession {
                    key: key.into(),
                    mark: "exam".into(),
                };
                mutate(device, intent);
            }),
            ("class", |device, key| {
                let intent = WorkspaceIntent::MarkSession {
                    key: key.into(),
                    mark: "class".into(),
                };
                mutate(device, intent);
            }),
            ("room", |device, key| {
                set_room(device, key, "Studio 4", RoomScope::Once).unwrap();
            }),
        ];
        let (source, key, _) = device_with_old_change(
            "matrix-new",
            json!({"mark": "cancelled", "room": "Studio 2"}),
        );
        let base = source.store.export_document().unwrap();
        let mut differ = Vec::new();
        for (a_name, a_edit) in new_edits {
            for (b_name, b_edit) in old_edits {
                let label = format!("new-{a_name}-{b_name}");
                let b = b_edit(&base, Device::B);
                let a = replica_of(&format!("{label}-a"), &base);
                a_edit(&a, &key);
                let a_doc = a.store.export_document().unwrap();
                let right = replica_of(&format!("{label}-b"), &b);
                let merged = day(
                    &merged_on_a_third_device(&a, &right, &format!("{label}-c")),
                    &key,
                );
                right.store.merge_cloud_data(&a_doc, CloudSync).unwrap();
                let b_first = day(&right.read_back().unwrap(), &key);
                a.store.merge_cloud_data(&b, CloudSync).unwrap();
                let a_first = day(&a.read_back().unwrap(), &key);
                for (order, got) in [
                    ("B converted first", b_first),
                    ("A converted and edited first", a_first),
                ] {
                    if got != merged {
                        differ.push(format!("{label}: {order} shows {got:?}, each converted then merged shows {merged:?}"));
                    }
                }
            }
        }
        assert!(differ.is_empty(), "{}", differ.join("\n"));
    }

    /// Random histories of the conversion (slotledger `7crxyp`, `h2k8tb`):
    /// three devices start from one old copy (a cancellation with a room on
    /// Monday's class, and a date added on Tuesday with a quiz), then edit on
    /// the old version, upgrade, edit on the new version, sync and reopen in
    /// a random order. Then every device upgrades and they sync until done,
    /// in two different orders. A failing history shrinks to the shortest one.
    mod random {
        use super::*;
        use proptest::prelude::*;

        #[derive(Clone, Copy, Debug)]
        enum OldKind {
            Room,
            Quiz,
            Uncancel,
            DeleteChange,
            Earlier,
            Wednesday,
            Longer,
            /// The Monday meeting moved to Wednesday: Monday's class is gone.
            ToWednesday,
            Friday,
            QuizOff,
            DropDate,
        }

        #[derive(Clone, Copy, Debug)]
        enum NewKind {
            /// A mark on the Monday lesson `0` or on Tuesday's `1`, the n-th
            /// lesson that day.
            Mark(&'static str, bool, usize),
            Room(bool, usize),
            /// Settles the first waiting change: attach to its suggestion,
            /// keep it as one's own, or discard it.
            Decide(u8),
        }

        #[derive(Clone, Copy, Debug)]
        enum Op {
            Old(usize, OldKind),
            Upgrade(usize),
            New(usize, NewKind),
            Sync(usize, usize),
            Reopen(usize),
        }

        const DEVICES: usize = 3;

        fn op() -> impl Strategy<Value = Op> {
            let device = 0..DEVICES;
            let old = prop_oneof![
                Just(OldKind::Room),
                Just(OldKind::Quiz),
                Just(OldKind::Uncancel),
                Just(OldKind::DeleteChange),
                Just(OldKind::Earlier),
                Just(OldKind::Wednesday),
                Just(OldKind::Longer),
                Just(OldKind::ToWednesday),
                Just(OldKind::Friday),
                Just(OldKind::QuizOff),
                Just(OldKind::DropDate),
            ];
            let mark = prop_oneof![Just("quiz"), Just("class"), Just("cancelled"), Just("exam")];
            let new = prop_oneof![
                (mark, any::<bool>(), 0..2usize).prop_map(|(m, t, n)| NewKind::Mark(m, t, n)),
                (any::<bool>(), 0..2usize).prop_map(|(t, n)| NewKind::Room(t, n)),
                (0..3u8).prop_map(NewKind::Decide),
            ];
            prop_oneof![
                3 => (device.clone(), old).prop_map(|(d, k)| Op::Old(d, k)),
                2 => device.clone().prop_map(Op::Upgrade),
                3 => (device.clone(), new).prop_map(|(d, k)| Op::New(d, k)),
                3 => (device.clone(), device.clone()).prop_map(|(a, b)| Op::Sync(a, b)),
                1 => device.prop_map(Op::Reopen),
            ]
        }

        /// One device: still on the old version, holding its old copy, or
        /// upgraded, with its store.
        enum Copy {
            Old(Value),
            New(WorkspaceService),
        }

        struct World {
            label: String,
            copies: Vec<Copy>,
            /// The folders of the stores this world opened, removed with it:
            /// a run opens thousands.
            folders: Vec<std::path::PathBuf>,
            /// Milliseconds past the first copy's export: when the next edit
            /// on the old version is made.
            tick: i64,
            made: usize,
            t0: chrono::DateTime<chrono::FixedOffset>,
        }

        fn base() -> &'static Value {
            static BASE: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
            BASE.get_or_init(|| {
                let (source, _, _) = device_with_old_change(
                    "random-base",
                    json!({"mark": "cancelled", "room": "Studio 2"}),
                );
                let id = id_where(&source.read_back().unwrap(), "title", "Seminar");
                source
                    .store
                    .put_user_record(
                        "course_overrides",
                        json!({"courseId":id,"sourceKey":id,"extraClasses":[EXTRA]}),
                    )
                    .unwrap();
                mark_old_date(&source, &id)
            })
        }

        impl World {
            fn new(label: &str) -> Self {
                let base = base().clone();
                let t0 = chrono::DateTime::parse_from_rfc3339(base["exportedAt"].as_str().unwrap())
                    .unwrap();
                Self {
                    label: label.to_owned(),
                    copies: (0..DEVICES).map(|_| Copy::Old(base.clone())).collect(),
                    folders: Vec::new(),
                    tick: 0,
                    made: 0,
                    t0,
                }
            }

            fn replica(&mut self, doc: &Value) -> WorkspaceService {
                self.made += 1;
                let name = format!("isct-workspace-{}-{}", self.label, self.made);
                let path = crate::test_support::folder(&name);
                let store = DataStore::initialize_dir(path.clone()).unwrap().0;
                self.folders.push(path);
                let replica = WorkspaceService::new(store);
                replica.store.merge_cloud_data(doc, CloudSync).unwrap();
                replica
            }

            fn doc(&self, i: usize) -> Value {
                match &self.copies[i] {
                    Copy::Old(doc) => doc.clone(),
                    Copy::New(store) => store.store.export_document().unwrap(),
                }
            }

            /// A copy of this world: each store read back from its own copy.
            fn fork(&mut self, label: &str) -> World {
                let docs: Vec<(bool, Value)> = (0..DEVICES)
                    .map(|i| (matches!(self.copies[i], Copy::New(_)), self.doc(i)))
                    .collect();
                let mut other = World {
                    label: label.to_owned(),
                    copies: Vec::new(),
                    folders: Vec::new(),
                    tick: self.tick,
                    made: 0,
                    t0: self.t0,
                };
                for (upgraded, doc) in docs {
                    let copy = if upgraded {
                        Copy::New(other.replica(&doc))
                    } else {
                        Copy::Old(doc)
                    };
                    other.copies.push(copy);
                }
                other
            }

            fn apply(&mut self, op: Op) {
                match op {
                    Op::Old(i, kind) => {
                        self.tick += 1;
                        let at =
                            (self.t0 + chrono::TimeDelta::milliseconds(self.tick)).to_rfc3339();
                        if let Copy::Old(doc) = &mut self.copies[i] {
                            old_edit(doc, kind, &at, &format!("device-{i}"));
                        }
                    }
                    Op::Upgrade(i) => {
                        if let Copy::Old(doc) = &self.copies[i] {
                            let doc = doc.clone();
                            self.copies[i] = Copy::New(self.replica(&doc));
                        }
                    }
                    Op::New(i, kind) => {
                        if let Copy::New(store) = &self.copies[i] {
                            new_edit(store, kind);
                        }
                    }
                    Op::Sync(from, to) if from != to => {
                        let doc = self.doc(from);
                        let upgraded = matches!(self.copies[from], Copy::New(_));
                        match &mut self.copies[to] {
                            // An old version cannot read the new format.
                            Copy::Old(_) if upgraded => {}
                            Copy::Old(held) => {
                                *held = app_rules::merge::cloud::merge(held, &doc);
                            }
                            Copy::New(store) => {
                                store.store.merge_cloud_data(&doc, CloudSync).unwrap();
                            }
                        }
                    }
                    Op::Sync(..) => {}
                    Op::Reopen(i) => {
                        if let Copy::New(store) = &self.copies[i] {
                            let doc = store.store.export_document().unwrap();
                            self.copies[i] = Copy::New(self.replica(&doc));
                        }
                    }
                }
            }

            /// Every device upgrades, then all sync with all until nothing is
            /// left to carry, in `order`.
            fn settle(&mut self, order: &[usize]) {
                for &i in order {
                    self.apply(Op::Upgrade(i));
                }
                for _ in 0..2 {
                    for &a in order {
                        for &b in order {
                            self.apply(Op::Sync(a, b));
                        }
                    }
                }
            }

            /// Every old copy first reaches every device, as the formats
            /// allow, so each device still on the old version converts the
            /// merged old copies; then [`Self::settle`].
            fn settle_old_first(&mut self) {
                for _ in 0..2 {
                    for a in 0..DEVICES {
                        if matches!(self.copies[a], Copy::Old(_)) {
                            for b in 0..DEVICES {
                                self.apply(Op::Sync(a, b));
                            }
                        }
                    }
                }
                self.settle(&[0, 1, 2]);
            }

            /// Device `gone` leaves its copy behind and is never used again,
            /// never upgrading: the others upgrade, converting their own
            /// copies first, then take that copy, as from the cloud, and
            /// settle.
            fn settle_without(&mut self, gone: usize) {
                let rest: Vec<usize> = (0..DEVICES).filter(|i| *i != gone).collect();
                for &i in &rest {
                    self.apply(Op::Upgrade(i));
                    self.apply(Op::Sync(gone, i));
                }
                self.settle(&rest);
            }

            /// What each device shows, and one more reading the first one's
            /// copy afresh.
            fn shown(&mut self) -> Vec<Seen> {
                let all: Vec<usize> = (0..DEVICES).collect();
                self.shown_by(&all)
            }

            /// What the devices `devices` show, and one more reading the
            /// first one's copy afresh.
            fn shown_by(&mut self, devices: &[usize]) -> Vec<Seen> {
                let mut seen: Vec<Seen> = devices
                    .iter()
                    .map(|&i| match &self.copies[i] {
                        Copy::New(store) => look(&store.read_back().unwrap()),
                        Copy::Old(_) => panic!("every device left has upgraded"),
                    })
                    .collect();
                let doc = self.doc(devices[0]);
                let fresh = self.replica(&doc);
                seen.push(look(&fresh.read_back().unwrap()));
                seen
            }
        }

        impl Drop for World {
            fn drop(&mut self) {
                self.copies.clear();
                for folder in &self.folders {
                    let _ = std::fs::remove_dir_all(folder);
                }
            }
        }

        /// The week's lessons of the seminar (day, start, mark, room), what
        /// waits, and what no rule can read.
        type Seen = (
            Vec<(String, String, Option<occurrence::SessionMark>, String)>,
            usize,
            usize,
        );

        fn look(view: &ReadBack) -> Seen {
            use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
            let week = WorkspaceQuery::TimetableWeeks {
                monday: "2026-04-13".into(),
                reach: 0,
            };
            let Ok(WorkspaceQueryResult::TimetableWeeks(weeks)) =
                crate::read_models::schedule::query(&view.workspace, &view.school, week)
            else {
                panic!("expected a timetable")
            };
            let mut lessons: Vec<_> = weeks[0]
                .agendas
                .iter()
                .flat_map(|d| &d.occurrences)
                .map(|o| (o.date.clone(), o.start_time.clone(), o.mark, o.room.clone()))
                .collect();
            lessons.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
            let problems =
                app_rules::schedule::occurrence::problems::schedule_problems(&view.workspace)
                    .into_iter()
                    .filter(|p| {
                        p.kind
                    == app_rules::schedule::occurrence::problems::ScheduleProblemKind::SessionRecord
                    })
                    .count();
            (lessons, waiting(view), problems)
        }

        /// One edit of the old version to its copy `doc`, stamped as its own
        /// writer stamps it.
        fn old_edit(doc: &mut Value, kind: OldKind, at: &str, device: &str) {
            let (table, find): (&str, fn(&Value) -> bool) = match kind {
                OldKind::Room | OldKind::Quiz | OldKind::Uncancel | OldKind::DeleteChange => {
                    ("schedule_overrides", |r| {
                        r["targetKey"]
                            .as_str()
                            .is_some_and(|k| k.contains("-weekly-"))
                    })
                }
                OldKind::QuizOff => ("schedule_overrides", |r| {
                    r["targetKey"]
                        .as_str()
                        .is_some_and(|k| k.contains("-extra-"))
                }),
                OldKind::Earlier
                | OldKind::Wednesday
                | OldKind::Longer
                | OldKind::ToWednesday
                | OldKind::Friday => ("manual_courses", |_| true),
                OldKind::DropDate => ("course_overrides", |_| true),
            };
            let Some(row) = doc["tables"][table]
                .as_array_mut()
                .and_then(|rows| rows.iter_mut().find(|r| find(r)))
            else {
                return;
            };
            let prior = row.clone();
            let deleted = !row["deletedAt"].is_null();
            if let Some(object) = row.as_object_mut() {
                object.remove("deletedAt");
            }
            match kind {
                OldKind::Room => row["room"] = json!("Studio 3"),
                OldKind::Quiz => row["mark"] = json!("quiz"),
                OldKind::Uncancel => {
                    row.as_object_mut().unwrap().remove("mark");
                }
                OldKind::DeleteChange | OldKind::QuizOff => {
                    if deleted {
                        return;
                    }
                    row["deletedAt"] = json!(at);
                }
                OldKind::Earlier => {
                    let mut early = row["meetings"][0].clone();
                    early["startTime"] = json!("07:00");
                    early["endTime"] = json!("08:40");
                    row["meetings"].as_array_mut().unwrap().insert(0, early);
                }
                OldKind::Wednesday => {
                    let mut other = row["meetings"][0].clone();
                    other["days"] = json!([3]);
                    row["meetings"].as_array_mut().unwrap().push(other);
                }
                OldKind::Longer => row["meetings"][0]["endTime"] = json!("12:25"),
                OldKind::ToWednesday => row["meetings"][0]["days"] = json!([3]),
                OldKind::Friday => {
                    let mut other = row["meetings"][0].clone();
                    other["days"] = json!([5]);
                    row["meetings"].as_array_mut().unwrap().push(other);
                }
                OldKind::DropDate => row["extraClasses"] = json!([]),
            }
            let rev = prior["rev"].as_u64().unwrap_or_default() + 1;
            app_rules::merge::local_edit::edit(table, Some(&prior), row, rev, at, device).unwrap();
        }

        /// One edit of the new version, on what the device shows; a refused
        /// one changes nothing.
        fn new_edit(device: &WorkspaceService, kind: NewKind) {
            let view = device.read_back().unwrap();
            let lesson = |tuesday: bool, n: usize| {
                let date = if tuesday { EXTRA } else { "2026-04-13" };
                let shown = shown_on(&view, "x-2026-04-13")
                    .into_iter()
                    .chain(if tuesday {
                        extra_lessons(&view)
                    } else {
                        Vec::new()
                    })
                    .filter(|o| o.date == date)
                    .collect::<Vec<_>>();
                (!shown.is_empty()).then(|| shown[n % shown.len()].key.clone())
            };
            let _ = match kind {
                NewKind::Mark(mark, tuesday, n) => lesson(tuesday, n).map(|key| {
                    device.apply(WorkspaceIntent::MarkSession {
                        key,
                        mark: mark.into(),
                    })
                }),
                NewKind::Room(tuesday, n) => lesson(tuesday, n)
                    .map(|key| set_room(device, &key, "Studio 4", RoomScope::Once)),
                NewKind::Decide(how) => {
                    let waiting =
                        occurrence::session_reviews(&view.workspace, &view.school).unwrap();
                    waiting.first().map(|review| {
                        let decision = match (how, &review.suggested) {
                            (0, Some(to)) => SessionDecision::Attach {
                                date: to.date.clone(),
                                start_time: to.start_time.clone(),
                                end_time: to.end_time.clone(),
                            },
                            (1, _) => SessionDecision::Personal,
                            _ => SessionDecision::Discard,
                        };
                        device.apply(WorkspaceIntent::DecideSession {
                            review: review.id.clone(),
                            version: review.version.clone(),
                            decision,
                        })
                    })
                }
            };
        }

        /// The lessons on the added date, from the week of its Monday.
        fn extra_lessons(view: &ReadBack) -> Vec<occurrence::Occurrence> {
            use app_rules::views::query::{WorkspaceQuery, WorkspaceQueryResult};
            let week = WorkspaceQuery::TimetableWeeks {
                monday: "2026-04-13".into(),
                reach: 0,
            };
            let Ok(WorkspaceQueryResult::TimetableWeeks(weeks)) =
                crate::read_models::schedule::query(&view.workspace, &view.school, week)
            else {
                return Vec::new();
            };
            weeks[0]
                .agendas
                .iter()
                .flat_map(|d| d.occurrences.clone())
                .collect()
        }

        fn cases() -> u32 {
            std::env::var("PROPTEST_CASES")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(12)
        }

        proptest! {
            #![proptest_config(ProptestConfig {
                cases: cases(),
                failure_persistence: None,
                ..ProptestConfig::default()
            })]

            /// However the devices' histories interleave: once all have
            /// upgraded and synced, they show one timetable, the same in
            /// either order of settling, after another round, after a
            /// reopen and on a new device; every record stays readable; and
            /// the same next edit on two such worlds leaves them alike.
            #[test]
            fn any_history_converges_on_one_timetable(
                history in proptest::collection::vec(op(), 0..10),
                next in (0..DEVICES, op()),
            ) {
                let run = format!("random-{:x}", rand_label(&history));
                let mut one = World::new(&run);
                for &step in &history {
                    one.apply(step);
                }
                let mut two = one.fork(&format!("{run}-fork"));
                let mut merged = one.fork(&format!("{run}-merged"));
                let mut left = one.fork(&format!("{run}-left"));
                one.settle(&[0, 1, 2]);
                two.settle(&[2, 1, 0]);
                merged.settle_old_first();
                let first = one.shown();
                let second = two.shown();
                let third = merged.shown();
                prop_assert!(first.iter().all(|seen| *seen == first[0]), "devices differ: {first:?}");
                prop_assert!(second.iter().all(|seen| *seen == second[0]), "devices differ: {second:?}");
                prop_assert_eq!(&first[0], &second[0], "the settling order changed the timetable");
                prop_assert_eq!(&first[0], &third[0], "converting each copy differs from converting the merged old copies");
                left.settle_without(0);
                let without = left.shown_by(&[1, 2]);
                prop_assert!(without.iter().all(|seen| *seen == without[0]), "devices differ: {without:?}");
                prop_assert_eq!(&first[0], &without[0], "a device that never came back after handing its copy over changed the timetable");
                // With only old-version edits, the same history with no device
                // upgrading until the end converts the merged old copies: the
                // upgrades made along the way change nothing.
                if history.iter().all(|step| !matches!(step, Op::New(..))) {
                    let mut late = World::new(&format!("{run}-late"));
                    let mut upgraded = [false; DEVICES];
                    for &step in &history {
                        match step {
                            Op::Upgrade(i) => upgraded[i] = true,
                            Op::New(..) | Op::Reopen(_) => {}
                            Op::Old(i, _) if upgraded[i] => {}
                            Op::Sync(from, to) if upgraded[from] && !upgraded[to] => {}
                            other => late.apply(other),
                        }
                    }
                    late.settle_old_first();
                    prop_assert_eq!(&first[0], &late.shown()[0], "upgrading along the way changed the timetable");
                }
                prop_assert_eq!(first[0].2, 0, "a record no rule can read");
                one.settle(&[0, 1, 2]);
                prop_assert_eq!(&one.shown()[0], &first[0], "another round changed the timetable");
                if let Op::New(_, kind) = next.1 {
                    let i = next.0;
                    one.apply(Op::New(i, kind));
                    two.apply(Op::New(i, kind));
                    one.settle(&[0, 1, 2]);
                    two.settle(&[0, 1, 2]);
                    prop_assert_eq!(&one.shown()[0], &two.shown()[0], "the same next edit gave two timetables");
                }
            }
        }

        /// A label from the history, so each case's stores have their own
        /// folders.
        fn rand_label(history: &[Op]) -> u64 {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            format!("{history:?}").hash(&mut hasher);
            static RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                .hash(&mut hasher);
            hasher.finish()
        }
    }
}

/// The seminar's second lesson with an old-format change `change` stored,
/// as an older version saved it: the device, the lesson's key and the old
/// change's key.
fn device_with_old_change(label: &str, change: Value) -> (WorkspaceService, String, String) {
    let (device, id, key) = device_with_seminar(label);
    let saved = device.read_back().unwrap();
    let class =
        lesson_plan::course_classes(&saved.workspace, &saved.school, &id).unwrap()[1].clone();
    let old_key = format!("{id}-weekly-0-{}", class.date);
    let mut row = json!({"targetKey": old_key, "targetKind": "course", "hidden": false});
    row.as_object_mut()
        .unwrap()
        .extend(change.as_object().unwrap().clone());
    device
        .store
        .put_user_record("schedule_overrides", row)
        .unwrap();
    (device, key, old_key)
}

/// What each of three devices shows of `key` once their copies are merged:
/// the merged copy read anew, and each device importing the other's.
fn shown_everywhere(
    a: &WorkspaceService,
    b: &WorkspaceService,
    label: &str,
    key: &str,
) -> Vec<(String, Option<occurrence::SessionMark>, usize)> {
    let a_doc = a.store.export_document().unwrap();
    let b_doc = b.store.export_document().unwrap();
    let mut views = vec![merged_on_a_third_device(a, b, label)];
    for (device, doc) in [(a, &b_doc), (b, &a_doc)] {
        device
            .store
            .merge_cloud_data(doc, store::WorkspaceChangeSource::CloudSync)
            .unwrap();
        views.push(device.read_back().unwrap());
    }
    views
        .iter()
        .map(|view| {
            let shown = shown_on(view, key);
            let waiting = occurrence::session_reviews(&view.workspace, &view.school).unwrap();
            (shown[0].room.clone(), shown[0].mark, waiting.len())
        })
        .collect()
}

/// Two devices hold an old cancellation, with a room. One takes the
/// cancellation back while still on the old version, by clearing it (the
/// room stays) or, with nothing else left, by deleting the old change; then
/// it converts. The other converts its copy later. Every device shows the
/// class running, as the person last left it.
fn a_cancellation_taken_back_before_converting_stays_taken_back(deleted: bool) {
    let label = format!("withdrawn-{deleted}");
    let change = if deleted {
        json!({"mark": "cancelled"})
    } else {
        json!({"mark": "cancelled", "room": "Studio 2"})
    };
    let (a, key, old_key) = device_with_old_change(&format!("{label}-a"), change);
    let old = a.store.export_document().unwrap();
    if deleted {
        let id = rows(&a.read_back().unwrap().workspace, "scheduleOverrides")
            .unwrap()
            .find(|row| row["targetKey"] == old_key.as_str())
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(a
            .store
            .delete_user_record("schedule_overrides", &id)
            .unwrap());
    } else {
        a.store
            .put_user_record(
                "schedule_overrides",
                json!({"targetKey": old_key, "targetKind": "course", "room": "Studio 2", "hidden": false}),
            )
            .unwrap();
    }
    a.store
        .convert_legacy_sessions(store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    let room = if deleted { "Studio" } else { "Studio 2" };
    let expected = (room.to_owned(), Some(occurrence::SessionMark::Class), 0);
    let mine = shown_on(&a.read_back().unwrap(), &key);
    assert_eq!((mine[0].room.clone(), mine[0].mark, 0), expected);
    let b = replica_of(&format!("{label}-b"), &old);
    assert_eq!(
        shown_on(&b.read_back().unwrap(), &key)[0].mark,
        Some(occurrence::SessionMark::Cancelled)
    );
    assert_eq!(
        shown_everywhere(&a, &b, &format!("{label}-c"), &key),
        vec![expected; 3],
        "a cancellation taken back before converting came back"
    );
}

#[test]
fn a_cancellation_cleared_before_converting_stays_cleared() {
    a_cancellation_taken_back_before_converting_stays_taken_back(false);
}

#[test]
fn a_cancellation_deleted_before_converting_stays_deleted() {
    a_cancellation_taken_back_before_converting_stays_taken_back(true);
}

/// Two devices hold an old cancellation; one lengthens the class to 12:25,
/// converts and marks the lesson `new_mark`; the other converts its copy
/// over the old 10:30 timetable. One old change is one record, whatever
/// timetable converted it, so the newer mark holds everywhere and nothing
/// waits.
fn one_old_change_converted_over_two_timetables_is_one_record(new_mark: &str) {
    let label = format!("two-timetables-{new_mark}");
    let (a, _, _) = device_with_old_change(&format!("{label}-a"), json!({"mark": "cancelled"}));
    let old = a.store.export_document().unwrap();
    let now = a.read_back().unwrap();
    let id = id_where(&now, "title", "Seminar");
    let editing = app_rules::workspace::records::EditedRow::current(course(&now, &id)).unwrap();
    let longer = WorkspaceIntent::SaveCourse {
        draft: json!({"title":"Seminar","meetings":[{"days":[1],"periods":[],"startTime":"08:50","endTime":"12:25","room":"Studio"}]}),
        term_id: "2026-1Q".into(),
        editing: Some(editing),
    };
    let saved = mutate(&a, longer);
    let key = lesson_plan::course_classes(&saved.workspace, &saved.school, &id).unwrap()[1].keys[0]
        .clone();
    a.store
        .convert_legacy_sessions(store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    let mark = WorkspaceIntent::MarkSession {
        key: key.clone(),
        mark: new_mark.into(),
    };
    let expected = shown_on(&mutate(&a, mark), &key)[0].mark;
    assert_ne!(expected, Some(occurrence::SessionMark::Cancelled));
    let b = replica_of(&format!("{label}-b"), &old);
    let views = shown_everywhere(&a, &b, &format!("{label}-c"), &key);
    let marks: Vec<_> = views
        .iter()
        .map(|(_, mark, waiting)| (*mark, *waiting))
        .collect();
    assert_eq!(marks, vec![(expected, 0); 3]);
}

#[test]
fn one_old_change_converted_over_two_timetables_keeps_a_quiz() {
    one_old_change_converted_over_two_timetables_is_one_record("quiz");
}

#[test]
fn one_old_change_converted_over_two_timetables_keeps_the_class_running() {
    one_old_change_converted_over_two_timetables_is_one_record("class");
}

/// A quiz and a room made first on two devices offline are two records of
/// one lesson. Its class then goes: one device keeps the change as its own,
/// the other, after marking the lesson `second_mark`, attaches it to 13:00
/// later. Every device shows 13:00 as the later choice left it, room
/// included, every record stays readable, and nothing waits.
fn a_change_in_two_records_attached_later_keeps_its_room(label: &str, second_mark: Option<&str>) {
    let (first, id, key) = device_with_seminar(&format!("split-{label}-1"));
    let second = replica_of(
        &format!("split-{label}-2"),
        &first.store.export_document().unwrap(),
    );
    let mark = |value: &str| WorkspaceIntent::MarkSession {
        key: key.clone(),
        mark: value.into(),
    };
    mutate(&first, mark("quiz"));
    set_room(&second, &key, "Studio 2", RoomScope::Once).unwrap();
    let shared = app_rules::merge::cloud::merge(
        &first.store.export_document().unwrap(),
        &second.store.export_document().unwrap(),
    );
    assert_eq!(
        shared["tables"]["session_records"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let a = replica_of(&format!("split-{label}-a"), &shared);
    let b = replica_of(&format!("split-{label}-b"), &shared);
    move_class_and_set_room(&a, &id, "Studio");
    let current = a.read_back().unwrap();
    let waiting = occurrence::session_reviews(&current.workspace, &current.school).unwrap();
    assert_eq!(waiting.len(), 1);
    let keep = WorkspaceIntent::DecideSession {
        review: waiting[0].id.clone(),
        version: waiting[0].version.clone(),
        decision: SessionDecision::Personal,
    };
    mutate(&a, keep);
    if let Some(value) = second_mark {
        mutate(&b, mark(value));
    }
    move_class_and_set_room(&b, &id, "Studio");
    attach_waiting_change(&b, "13:00");
    let later = shown_on(&b.read_back().unwrap(), &key);
    let chosen = later.iter().find(|v| v.start_time == "13:00").unwrap();
    assert_eq!(chosen.room, "Studio 2");
    let merged = app_rules::merge::cloud::merge(
        &a.store.export_document().unwrap(),
        &b.store.export_document().unwrap(),
    );
    for row in merged["tables"]["session_records"].as_array().unwrap() {
        assert!(
            app_rules::schedule::session_diff::check_record(row).is_ok(),
            "a merged record no device can read: {row}"
        );
    }
    let a_doc = a.store.export_document().unwrap();
    let b_doc = b.store.export_document().unwrap();
    let mut views = vec![merged_on_a_third_device(
        &a,
        &b,
        &format!("split-{label}-c"),
    )];
    for (device, doc) in [(&a, &b_doc), (&b, &a_doc)] {
        device
            .store
            .merge_cloud_data(doc, store::WorkspaceChangeSource::CloudSync)
            .unwrap();
        views.push(device.read_back().unwrap());
    }
    for view in &views {
        let shown = shown_on(view, &key);
        let at = shown.iter().find(|v| v.start_time == "13:00").unwrap();
        assert_eq!((&at.room, at.mark), (&chosen.room, chosen.mark));
        assert!(occurrence::session_reviews(&view.workspace, &view.school)
            .unwrap()
            .is_empty());
    }
}

#[test]
fn a_change_in_two_records_attached_later_keeps_its_room_and_quiz() {
    a_change_in_two_records_attached_later_keeps_its_room("quiz", None);
}

#[test]
fn a_change_in_two_records_marked_an_exam_then_attached_keeps_its_room() {
    a_change_in_two_records_attached_later_keeps_its_room("exam", Some("exam"));
}

#[test]
fn a_change_in_two_records_unmarked_then_attached_keeps_its_room() {
    a_change_in_two_records_attached_later_keeps_its_room("class", Some("class"));
}

/// Two devices hold an old cancellation. One, still on the old version,
/// changes it again (`edit` writes the old row, `None` deletes it); the
/// other converts its stale copy first, then reads the first one's old
/// copy. The old version's edit is the later, and holds on every device.
fn a_stale_copy_converted_first_keeps_the_old_versions_edit(
    label: &str,
    edit: Option<Value>,
    expected: (&str, occurrence::SessionMark),
) {
    let (a, key, old_key) = device_with_old_change(
        &format!("stale-{label}-a"),
        json!({"mark": "cancelled", "room": "Studio 2"}),
    );
    let old = a.store.export_document().unwrap();
    let b = replica_of(&format!("stale-{label}-b"), &old);
    match edit {
        Some(mut row) => {
            row["targetKey"] = old_key.clone().into();
            row["targetKind"] = "course".into();
            a.store.put_user_record("schedule_overrides", row).unwrap();
        }
        None => {
            let id = rows(&a.read_back().unwrap().workspace, "scheduleOverrides")
                .unwrap()
                .find(|row| row["targetKey"] == old_key.as_str())
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned();
            assert!(a
                .store
                .delete_user_record("schedule_overrides", &id)
                .unwrap());
        }
    }
    let old_version = a.store.export_document().unwrap();
    b.store
        .merge_cloud_data(&old_version, store::WorkspaceChangeSource::CloudSync)
        .unwrap();
    let expected = (expected.0.to_owned(), Some(expected.1), 0);
    let read = b.read_back().unwrap();
    let shown = shown_on(&read, &key);
    let waiting = occurrence::session_reviews(&read.workspace, &read.school).unwrap();
    assert_eq!(
        (shown[0].room.clone(), shown[0].mark, waiting.len()),
        expected,
        "the stale copy converted first outranked the old version's edit"
    );
    let c = replica_of(
        &format!("stale-{label}-c"),
        &b.store.export_document().unwrap(),
    );
    let fresh = shown_on(&c.read_back().unwrap(), &key);
    assert_eq!(
        (fresh[0].room.clone(), fresh[0].mark),
        (expected.0.clone(), expected.1)
    );
    assert_eq!(
        shown_everywhere(&a, &b, &format!("stale-{label}-d"), &key),
        vec![expected; 3]
    );
}

#[test]
fn a_stale_copy_converted_first_keeps_a_cancellation_cleared_since() {
    use occurrence::SessionMark::Class;
    let cleared = json!({"room": "Studio 2", "hidden": false});
    a_stale_copy_converted_first_keeps_the_old_versions_edit(
        "clear",
        Some(cleared),
        ("Studio 2", Class),
    );
}

#[test]
fn a_stale_copy_converted_first_keeps_a_change_deleted_since() {
    use occurrence::SessionMark::Class;
    a_stale_copy_converted_first_keeps_the_old_versions_edit("delete", None, ("Studio", Class));
}

#[test]
fn a_stale_copy_converted_first_keeps_a_quiz_marked_since() {
    use occurrence::SessionMark::Quiz;
    let quiz = json!({"mark": "quiz", "room": "Studio 2", "hidden": false});
    a_stale_copy_converted_first_keeps_the_old_versions_edit(
        "quiz",
        Some(quiz),
        ("Studio 2", Quiz),
    );
}

/// Two devices hold an old cancellation of the seminar's first meeting at
/// 08:50. One moves that meeting to 07:00 and adds another at 08:50, then
/// converts and marks the 07:00 lesson a quiz; the other converts its copy
/// over the old meetings, where the first meeting was still at 08:50. The
/// lesson worked out over the newer meetings holds: the quiz is at 07:00,
/// 08:50 is a class, and nothing waits.
#[test]
fn a_change_converted_over_older_meetings_follows_the_newer_ones() {
    let (a, _, _) = device_with_old_change("earlier-a", json!({"mark": "cancelled"}));
    let old = a.store.export_document().unwrap();
    let now = a.read_back().unwrap();
    let id = id_where(&now, "title", "Seminar");
    let editing = app_rules::workspace::records::EditedRow::current(course(&now, &id)).unwrap();
    let earlier = WorkspaceIntent::SaveCourse {
        draft: json!({"title":"Seminar","meetings":[
            {"days":[1],"periods":[],"startTime":"07:00","endTime":"08:40","room":"Studio"},
            {"days":[1],"periods":[],"startTime":"08:50","endTime":"10:30","room":"Studio"}
        ]}),
        term_id: "2026-1Q".into(),
        editing: Some(editing),
    };
    let saved = mutate(&a, earlier);
    let day = lesson_plan::course_classes(&saved.workspace, &saved.school, &id)
        .unwrap()
        .into_iter()
        .filter(|class| class.date == "2026-04-13")
        .collect::<Vec<_>>();
    let morning = day
        .iter()
        .flat_map(|class| &class.keys)
        .find(|key| key.contains("-weekly-0700-"))
        .unwrap()
        .clone();
    a.store
        .convert_legacy_sessions(store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    let quiz = WorkspaceIntent::MarkSession {
        key: morning.clone(),
        mark: "quiz".into(),
    };
    mutate(&a, quiz);
    let b = replica_of("earlier-b", &old);
    let a_doc = a.store.export_document().unwrap();
    let b_doc = b.store.export_document().unwrap();
    let mut views = vec![merged_on_a_third_device(&a, &b, "earlier-c")];
    for (device, doc) in [(&a, &b_doc), (&b, &a_doc)] {
        device
            .store
            .merge_cloud_data(doc, store::WorkspaceChangeSource::CloudSync)
            .unwrap();
        views.push(device.read_back().unwrap());
    }
    for view in &views {
        let shown: Vec<_> = shown_on(view, &morning)
            .into_iter()
            .map(|v| (v.start_time, v.mark))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("07:00".to_owned(), Some(occurrence::SessionMark::Quiz)),
                ("08:50".to_owned(), Some(occurrence::SessionMark::Class)),
            ]
        );
        assert!(occurrence::session_reviews(&view.workspace, &view.school)
            .unwrap()
            .is_empty());
    }
}

/// Two devices hold a class date the person added with a quiz on it. One,
/// still on the old version, takes the date out; the other converts its old
/// copy. The quiz goes with the date: no lesson comes back that day.
#[test]
fn a_quiz_on_an_added_date_taken_out_goes_with_the_date() {
    let (a, id, _) = device_with_seminar("taken-out-a");
    let date = "2026-04-14";
    let overlay = a
        .store
        .put_user_record(
            "course_overrides",
            json!({"courseId":id,"sourceKey":id,"extraClasses":[date]}),
        )
        .unwrap();
    a.store
        .put_user_record(
            "schedule_overrides",
            json!({"targetKey":format!("{id}-extra-{date}"),"targetKind":"course","mark":"quiz","hidden":false}),
        )
        .unwrap();
    let old = a.store.export_document().unwrap();
    a.store
        .put_user_record(
            "course_overrides",
            json!({"id":overlay["id"],"courseId":id,"sourceKey":id,"extraClasses":[]}),
        )
        .unwrap();
    a.store
        .convert_legacy_sessions(store::WorkspaceChangeSource::Scheduler)
        .unwrap();
    let that_day = |view: &ReadBack| {
        lesson_plan::course_classes(&view.workspace, &view.school, &id)
            .unwrap()
            .into_iter()
            .filter(|class| class.date == date)
            .count()
    };
    assert_eq!(that_day(&a.read_back().unwrap()), 0);
    let b = replica_of("taken-out-b", &old);
    assert_eq!(that_day(&b.read_back().unwrap()), 1);
    let a_doc = a.store.export_document().unwrap();
    let b_doc = b.store.export_document().unwrap();
    let mut views = vec![merged_on_a_third_device(&a, &b, "taken-out-c")];
    for (device, doc) in [(&a, &b_doc), (&b, &a_doc)] {
        device
            .store
            .merge_cloud_data(doc, store::WorkspaceChangeSource::CloudSync)
            .unwrap();
        views.push(device.read_back().unwrap());
    }
    for view in &views {
        assert_eq!(that_day(view), 0, "the taken-out date came back");
        assert!(occurrence::session_reviews(&view.workspace, &view.school)
            .unwrap()
            .is_empty());
    }
}

use super::*;

/// What a test reads back around a write: every workspace field
/// (`DataStore::load_reads`) and the commit sequence, which moves only when a
/// commit changed rows.
#[derive(Clone)]
pub(crate) struct ReadBack {
    pub workspace: Arc<Value>,
    pub school: Arc<crate::schedule::SchoolReads>,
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
        self.mutate_commit(intent)?;
        self.read_back()
    }
}

fn service(name: &str) -> WorkspaceService {
    let path = std::env::temp_dir().join(format!("isct-workspace-{name}-{}", Uuid::new_v4()));
    WorkspaceService::new(DataStore::initialize_dir(path).unwrap().0)
}

/// Settings fields a caller sets without a form (`UpdateSettings` without a baseline).
fn settings_patch(fields: Value) -> WorkspaceIntent {
    WorkspaceIntent::UpdateSettings {
        shown: None,
        edited: fields,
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
    let backup =
        |service: &WorkspaceService| crate::backup::BackupService::new(service.store.clone());
    let from_phone = backup(&phone).snapshot().unwrap();
    let from_mac = backup(&mac).snapshot().unwrap();
    let synced = crate::data::WorkspaceChangeSource::CloudSync;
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
    let backup = crate::backup::BackupService::new(service.store.clone());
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
        .apply(&document, crate::data::WorkspaceChangeSource::CloudSync)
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
    use crate::lifecycle::SchoolSite;
    use crate::schedule::Preference;
    use crate::school_browser::{presets, SchoolPageCustomization};
    let service = service("site-styles");
    let workspace = || service.read_back().unwrap().workspace;
    let listed = |site| {
        crate::schedule::phone_preferences(&workspace())
            .unwrap()
            .site_styles
            .into_iter()
            .find(|style| style.site == site)
            .map(|style| (style.on, style.edited))
    };
    let pages = |site| service.store.school_page_customization(site).unwrap();
    let source = |site| crate::schedule::site_style_source(&workspace(), site).unwrap();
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
    let built_in = presets::of_site(lms).unwrap();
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
        for site in presets::SITES {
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
        WorkspaceIntent::SetAdmissionYear {
            admission_year: Some(1999),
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
    let mut invalid_periods = crate::schedule::default_teaching_periods();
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
        WorkspaceIntent::SetAdmissionYear {
            admission_year: Some(2024),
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
    let service = service("study-profile");
    let profile = json!({
        "name":"My program",
        "admissionYear":2024,
        "studyEnrollments":[],
        "teachingPeriods":crate::schedule::default_teaching_periods(),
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
                StudyEnrollment {
                    stage: crate::study_profile::StudyStage::Undergraduate,
                    entry_kind: crate::study_profile::StudyEntryKind::Regular,
                    entry_grade: Some(1),
                    admitted_term: "2024-1Q".into(),
                },
                StudyEnrollment {
                    stage: crate::study_profile::StudyStage::Master,
                    entry_kind: crate::study_profile::StudyEntryKind::Regular,
                    entry_grade: Some(1),
                    admitted_term: "2028-1Q".into(),
                },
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
        crate::schedule::teaching_periods(&calendar).unwrap(),
        crate::schedule::default_teaching_periods()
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
    let service = service("invalid-study-profile");
    let before = service.read_back().unwrap();
    for study_enrollments in [
        vec![StudyEnrollment {
            stage: crate::study_profile::StudyStage::Undergraduate,
            entry_kind: crate::study_profile::StudyEntryKind::Regular,
            entry_grade: Some(1),
            admitted_term: "2026-spring".into(),
        }],
        vec![
            StudyEnrollment {
                stage: crate::study_profile::StudyStage::Undergraduate,
                entry_kind: crate::study_profile::StudyEntryKind::Regular,
                entry_grade: Some(1),
                admitted_term: "2026-1Q".into(),
            },
            StudyEnrollment {
                stage: crate::study_profile::StudyStage::Master,
                entry_kind: crate::study_profile::StudyEntryKind::Regular,
                entry_grade: Some(1),
                admitted_term: "2026-1Q".into(),
            },
        ],
    ] {
        let error = service
            .apply(WorkspaceIntent::SetStudyProfile {
                admission_year: Some(2026),
                study_enrollments,
            })
            .unwrap_err();
        assert!(matches!(error, DataError::StudyProfile(_)));
        let after = service.read_back().unwrap();
        assert_eq!(after.seq, before.seq);
        assert_eq!(
            after.workspace["academicProfile"],
            before.workspace["academicProfile"]
        );
    }
}

#[test]
fn invalid_record_rolls_back_the_whole_intent() {
    let service = service("rollback");
    let original = service.read_back().unwrap();
    let error = service
        .apply(WorkspaceIntent::SaveEvent {
            draft: json!({"title":"Missing required event fields"}),
            term_id: "2026-3Q".into(),
            editing: None,
        })
        .unwrap_err();
    assert!(matches!(error, DataError::InvalidInput(_)));
    let after = service.read_back().unwrap();
    assert_eq!(after.seq, original.seq);
    assert!(after.workspace["events"].as_array().unwrap().is_empty());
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
    assert!(crate::schedule::COURSE_PALETTE.contains(&color));
    assert_eq!(
        color,
        crate::schedule::event_color(&json!({"title":"Lab meeting"}))
    );

    for draft in [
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
fn schedule_override_periods_must_name_a_class_slot() {
    let service = service("override-periods");
    let original = service.read_back().unwrap();
    for draft in [
        json!({"targetKey":"course-weekly-0-2026-10-14","targetKind":"course","periods":[5,3],"hidden":false}),
        // Exams have their own intents so a link cannot freeze published facts.
        json!({"targetKey":"exam:any","targetKind":"exam","courseId":"course","hidden":false}),
    ] {
        let error = service
            .apply(WorkspaceIntent::SaveScheduleOverride {
                draft,
                editing: None,
            })
            .unwrap_err();
        assert!(matches!(error, DataError::InvalidInput(_)));
        assert_eq!(service.read_back().unwrap().seq, original.seq);
    }
}

#[test]
fn exam_corrections_keep_only_changed_fields_so_source_refreshes_still_arrive() {
    use crate::subscriptions::{
        apply_exam_feed,
        tests::{exams, science},
    };
    let service = service("exam-association");
    let added = mutate(
        &service,
        WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-3Q".into(),
            offerings: vec![science("202602425")],
        },
    );
    let course_id = added.workspace["courses"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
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
        crate::schedule::exam_views(&snapshot.workspace, &snapshot.school, "2026-3Q")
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
    let before = mutate(
        &service,
        WorkspaceIntent::LinkExam {
            exam_key: first.into(),
            course_id: Some(course_id.clone()),
        },
    );
    // Linking reports the course's other exam but no longer blocks.
    let preview = crate::schedule::exam_association(
        &before.workspace,
        &before.school,
        second,
        Some(&course_id),
    )
    .unwrap();
    assert_eq!(preview.conflicts.len(), 1);
    let linked = mutate(
        &service,
        WorkspaceIntent::LinkExam {
            exam_key: second.into(),
            course_id: Some(course_id.clone()),
        },
    );
    let rows = stored(&linked);
    assert_eq!(rows.len(), 1);
    for field in ["date", "startTime", "endTime", "periods", "room"] {
        assert!(rows[0].get(field).is_none(), "a link froze {field}");
    }
    let exam = view(&linked, second);
    assert_eq!(exam.course_id.as_deref(), Some(course_id.as_str()));
    assert!(!exam.auto_linked && !exam.edited);
    assert_eq!(
        crate::schedule::course_detail(&linked.workspace, &linked.school, &course_id)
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
    let reset = mutate(
        &service,
        WorkspaceIntent::EditExam {
            exam_key: second.into(),
            date: None,
            start_time: None,
            end_time: None,
            room: None,
            if_changed: false,
        },
    );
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
    let cleared = mutate(
        &service,
        WorkspaceIntent::LinkExam {
            exam_key: second.into(),
            course_id: None,
        },
    );
    // Unlinking an exam nothing matches is its automatic state: the row goes.
    assert!(stored(&cleared).is_empty());
    assert_eq!(view(&cleared, second).course_id, None);

    // A right-click mark is one more field of the same override, so a later
    // schedule edit keeps it and marking the source kind removes it again.
    let commit = service
        .mutate_commit(WorkspaceIntent::MarkSession {
            key: second.into(),
            mark: "cancelled".into(),
        })
        .unwrap();
    let marked = service.read_back().unwrap();
    assert_eq!(view(&marked, second).status, "cancelled");
    // The desktop window hears only what the mark changed, at the commit
    // it reads back.
    assert_eq!(commit.changes, [WorkspaceChange::Calendar]);
    assert_eq!(commit.seq, marked.seq);
    let edited = mutate(
        &service,
        WorkspaceIntent::EditExam {
            exam_key: second.into(),
            date: None,
            start_time: None,
            end_time: None,
            room: Some("Mark room".into()),
            if_changed: false,
        },
    );
    assert_eq!(view(&edited, second).mark.as_deref(), Some("cancelled"));
    // Undo puts the record back as the last mark found it: the source kind
    // drops the mark, and undoing that brings back the mark and the room.
    mutate(
        &service,
        WorkspaceIntent::MarkSession {
            key: second.into(),
            mark: "exam".into(),
        },
    );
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
        .mutate_commit(WorkspaceIntent::UndoMarkSession { key: second.into() })
        .is_err());
    mutate(
        &service,
        WorkspaceIntent::EditExam {
            exam_key: second.into(),
            date: None,
            start_time: None,
            end_time: None,
            room: None,
            if_changed: false,
        },
    );
    let restored = mutate(
        &service,
        WorkspaceIntent::MarkSession {
            key: second.into(),
            mark: "exam".into(),
        },
    );
    assert!(stored(&restored).is_empty());
    assert_eq!(view(&restored, second).status, "scheduled");

    // Both personal links follow the course's plan.
    for key in [first, second] {
        mutate(
            &service,
            WorkspaceIntent::LinkExam {
                exam_key: key.into(),
                course_id: Some(course_id.clone()),
            },
        );
    }
    let removed = mutate(
        &service,
        WorkspaceIntent::RemoveCatalogPlans {
            course_ids: vec![course_id.clone()],
            term_id: "2026-3Q".into(),
        },
    );
    assert_eq!(view(&removed, first).course_id, None);
    assert_eq!(view(&removed, second).course_id, None);
    let choices =
        crate::schedule::exam_association(&removed.workspace, &removed.school, second, None)
            .unwrap();
    assert!(choices.courses.iter().all(|course| course.id != course_id));
    assert!(matches!(
        run(
            &service,
            WorkspaceIntent::LinkExam {
                exam_key: second.into(),
                course_id: Some(course_id.clone()),
            },
        ),
        Err(DataError::InvalidInput(_))
    ));
    let replanned = mutate(
        &service,
        WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-3Q".into(),
            offerings: vec![science("202602425")],
        },
    );
    for key in [first, second] {
        assert_eq!(
            view(&replanned, key).course_id.as_deref(),
            Some(course_id.as_str())
        );
    }
}

#[test]
fn course_batch_validation_happens_before_any_row_is_changed() {
    let service = service("course-batch");
    let original = service.read_back().unwrap();
    let error = service
        .apply(WorkspaceIntent::EditCourseBatch {
            course_ids: vec!["missing".into()],
            changes: CourseBatchChanges {
                credits: Some(21.0),
                ..CourseBatchChanges::default()
            },
        })
        .unwrap_err();
    assert!(matches!(error, DataError::InvalidInput(_)));
    assert_eq!(service.read_back().unwrap().seq, original.seq);
}

/// The course form asks Core what saving would refuse (`CourseCheck`): the
/// first meeting at fault and why, by the rule saving applies.
#[test]
fn a_course_form_is_judged_as_saving_judges_it() {
    let service = service("course-check");
    let original = service.read_back().unwrap();
    let meeting = |periods: Value, start: &str, end: &str| json!({"days":[1],"periods":periods,"startTime":start,"endTime":end,"room":""});
    let check = |meetings: Vec<Value>| {
        crate::schedule::course_check(&serde_json::from_value::<Vec<_>>(json!(meetings)).unwrap())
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
            crate::schedule::MeetingProblem::Times,
        ),
        (
            vec![fine[0].clone(), meeting(json!([1, 3]), "08:50", "12:25")],
            crate::schedule::MeetingProblem::Periods,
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
    try_mutate(service, intent).unwrap()
}

fn try_mutate(service: &WorkspaceService, intent: WorkspaceIntent) -> Result<ReadBack, DataError> {
    if let WorkspaceIntent::AddCatalogCourses { offerings, .. } = &intent {
        service.store.catalog_upsert_offerings(offerings).unwrap();
    }
    service.apply(intent)
}

fn course<'a>(snapshot: &'a ReadBack, id: &str) -> &'a Value {
    snapshot.workspace["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|course| course["id"] == id)
        .unwrap()
}

/// A phone and a Mac each made an override row for one course, and sync
/// brought the phone's into the Mac without its key columns. Marks made on
/// the Mac then went to the Mac's own row while the course read the phone's
/// (the first by id): the toast said the lesson was recorded and the rail
/// never moved.
#[test]
fn a_lesson_mark_shows_after_sync_brings_another_devices_override_row() {
    let offering = json!({
        "id":"202600002", "year":2026, "quarters":["3Q"],
        "code":"CSC.T364", "title":{"en":"Systems"},
        "instructors":[{"en":"Teacher One"}],
        "syllabusUrl":"https://syllabus.s.isct.ac.jp/courses/202600002",
        "credits":{"lecture":2,"exercise":0,"lab":0},
        "instructionLanguage":"ja", "format":{"kinds":["lecture"]}, "media":{},
        "academicUnit":{}, "intensive":false, "fetchedAt":{},
        "schedule":[{"kind":"weekly","day":1,"periods":[1,2]}]
    });
    let add = |service: &WorkspaceService| {
        let added = mutate(
            service,
            WorkspaceIntent::AddCatalogCourses {
                term_id: "2026-3Q".into(),
                offerings: vec![offering.clone()],
            },
        );
        added.workspace["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|course| course["offeringId"] == "202600002")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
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
            crate::data::WorkspaceChangeSource::CloudSync,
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
            crate::data::WorkspaceChangeSource::CloudSync,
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
    assert!(crate::backup::BackupService::validate(&competing).is_err());
    competing["tables"]["course_overrides"][0]["updatedAt"] = "2099-01-01T00:00:00Z".into();
    competing["tables"]["course_overrides"]
        .as_array_mut()
        .unwrap()
        .push(old_id);
    tablet
        .store
        .merge_cloud_data(&competing, crate::data::WorkspaceChangeSource::CloudSync)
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
    for service in [phone, mac, tablet] {
        let directory = service.store.directory().to_path_buf();
        drop(service);
        let _ = std::fs::remove_dir_all(directory);
    }
}

#[test]
fn course_edits_merge_into_one_overlay_and_batch_credits_reach_every_course() {
    let service = service("course-overlay");
    let added = mutate(
        &service,
        WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-3Q".into(),
            offerings: vec![json!({
                "id":"202600002", "year":2026, "quarters":["3Q"],
                "code":"CSC.T364", "title":{"en":"Systems"},
                "instructors":[{"en":"Teacher One"}],
                "syllabusUrl":"https://syllabus.s.isct.ac.jp/courses/202600002",
                "credits":{"lecture":2,"exercise":0,"lab":0},
                "instructionLanguage":"ja", "format":{"kinds":["lecture"]}, "media":{},
                "academicUnit":{}, "intensive":false, "fetchedAt":{},
                "schedule":[{"kind":"weekly","day":1,"periods":[1,2]}]
            })],
        },
    );
    let catalog_id = added.workspace["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|course| course["offeringId"] == "202600002")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let manual = mutate(
        &service,
        WorkspaceIntent::SaveCourse {
            draft: json!({"code":"X.1","title":"Own","instructor":"Me","credits":1,"meetings":[]}),
            term_id: "2026-3Q".into(),
            editing: None,
        },
    );
    let manual_id = manual.workspace["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|course| course["title"] == "Own")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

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
    let marks_of = |snapshot: &ReadBack| -> Vec<crate::schedule::LessonAnchor> {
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
    let bad = crate::schedule::LessonAnchor {
        occurrence: "2026-10-12".into(),
        section_id: 1,
    };
    assert!(service.apply(set_all(vec![bad])).is_err());
    assert_eq!(marks_of(&mutate(&service, set_all(original))).len(), 1);

    let edited = mutate(
        &service,
        WorkspaceIntent::EditCourseBatch {
            course_ids: vec![catalog_id.clone(), manual_id.clone()],
            changes: CourseBatchChanges {
                credits: Some(4.0),
                ..CourseBatchChanges::default()
            },
        },
    );
    let catalog = course(&edited, &catalog_id);
    assert_eq!(catalog["credits"], 4.0);
    assert_eq!(catalog["overrides"]["title"], "Renamed");
    assert_eq!(catalog["overrides"]["instructor"], "Teacher A");
    assert_eq!(catalog["overrides"]["lessonLog"][0]["sectionId"], 3);
    assert_eq!(course(&edited, &manual_id)["credits"], 4.0);
    assert_eq!(course(&edited, &manual_id)["instructor"], "Me");

    let renamed = mutate(
        &service,
        WorkspaceIntent::EditCourseBatch {
            course_ids: vec![catalog_id.clone(), manual_id.clone()],
            changes: CourseBatchChanges {
                instructor: Some(" Teacher B ".into()),
                language: Some("en".into()),
                ..CourseBatchChanges::default()
            },
        },
    );
    let catalog = course(&renamed, &catalog_id);
    assert_eq!(catalog["overrides"]["instructor"], "Teacher B");
    assert_eq!(catalog["overrides"]["color"], "#123456");
    assert_eq!(catalog["instructionLanguage"], "en");
    assert_eq!(catalog["credits"], 4.0);
    assert_eq!(course(&renamed, &manual_id)["instructor"], "Teacher B");
    assert_eq!(course(&renamed, &manual_id)["instructionLanguage"], "en");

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
    let removed = mutate(
        &service,
        WorkspaceIntent::RemoveCatalogPlans {
            course_ids: vec![manual_id.clone()],
            term_id: "2026-3Q".into(),
        },
    );
    assert!(!rows(&removed.workspace, "planItems")
        .unwrap()
        .any(|row| row["courseId"] == manual_id && is_live(row)));
    assert!(
        crate::schedule::scheduled_courses(&removed.workspace, "2026-3Q")
            .iter()
            .any(|row| row["id"] == manual_id && row["instructor"] == "Teacher B")
    );
    let deleted = mutate(
        &service,
        WorkspaceIntent::DeleteCourseBatch {
            courses: vec![EditedRow::current(course(&removed, &manual_id)).unwrap(); 2],
        },
    );
    assert!(
        !crate::schedule::scheduled_courses(&deleted.workspace, "2026-3Q")
            .iter()
            .any(|row| row["id"] == manual_id)
    );
}

#[test]
fn catalog_course_preserves_localized_fields_credits_rooms_and_long_period_ranges() {
    let service = service("catalog-course");
    for (term, id) in [("2026-3Q", "202602375"), ("2026-4Q", "202602377")] {
        let course = crate::subscriptions::tests::science(id);
        service
            .store
            .catalog_upsert_offerings(std::slice::from_ref(&course))
            .unwrap();
        mutate(
            &service,
            WorkspaceIntent::AddCatalogCourses {
                term_id: term.into(),
                offerings: vec![course],
            },
        );
    }
    let switched = service
        .mutate_commit(settings_patch(json!({"contentLanguage": "ja"})))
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
    let service = service("subscription");
    let created = service
        .apply(WorkspaceIntent::SetSubscription {
            subscription_kind: "calendar".into(),
            enabled: Some(false),
            url: Some("https://example.test/index.json".into()),
        })
        .unwrap();
    let row = &created.workspace["subscriptions"][0];
    assert_eq!(row["id"], "subscription:public:calendar");
    assert_eq!(row["enabled"], false);
    assert_eq!(row["url"], "https://example.test/index.json");

    let error = service
        .apply(WorkspaceIntent::SetSubscription {
            subscription_kind: "calendar".into(),
            enabled: None,
            url: Some("http://insecure.test/index.json".into()),
        })
        .unwrap_err();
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
fn scheduled_task_run_is_committed_with_the_workspace_revision() {
    let service = service("scheduled-task-run");
    add_export_task(&service);
    let original = service.read_back().unwrap();
    let task_id = original.workspace["scheduledTasks"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let next = service
        .apply(WorkspaceIntent::RecordScheduledTaskRun {
            task_id: task_id.clone(),
            occurrence_at: "2026-09-29T12:00:00.000Z".into(),
            run_at: "2026-09-29T12:00:01.000Z".into(),
            result: "Export completed".into(),
        })
        .unwrap();
    // Run bookkeeping commits.
    assert!(next.seq > original.seq);
    let task = next.workspace["scheduledTasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|task| task["id"] == task_id)
        .unwrap();
    assert_eq!(task["lastOccurrenceAt"], "2026-09-29T12:00:00.000Z");
    assert_eq!(task["lastRunAt"], "2026-09-29T12:00:01.000Z");
    assert_eq!(task["lastResult"], "Export completed");
    assert_eq!(service.read_back().unwrap().workspace, next.workspace);

    // A run claim with a malformed clock, or for a task that is gone, is
    // rejected before any row changes.
    let before = service.read_back().unwrap();
    let tasks_before = before.workspace["scheduledTasks"].clone();
    for (task, occurrence_at, run_at) in [
        (
            task_id.clone(),
            "not-a-time".to_string(),
            "2026-09-30T12:00:01.000Z".to_string(),
        ),
        (
            task_id.clone(),
            "2026-09-30T12:00:00.000Z".to_string(),
            "not-a-time".to_string(),
        ),
        (
            "missing-task".to_string(),
            "2026-09-30T12:00:00.000Z".to_string(),
            "2026-09-30T12:00:01.000Z".to_string(),
        ),
    ] {
        let error = service
            .apply(WorkspaceIntent::RecordScheduledTaskRun {
                task_id: task.clone(),
                occurrence_at,
                run_at,
                result: "Rejected".into(),
            })
            .unwrap_err();
        assert!(matches!(error, DataError::InvalidInput(_)), "{task}");
        let after = service.read_back().unwrap();
        assert_eq!(after.seq, before.seq);
        assert_eq!(after.workspace["scheduledTasks"], tasks_before);
    }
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
            crate::data::WorkspaceChangeSource::UserIntent,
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
    try_mutate(service, intent).map(|snapshot| Value::clone(&snapshot.workspace))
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
    let today = service.read_back().unwrap().workspace["currentTerm"].clone();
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
    let course_id = saved.workspace["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|course| course["title"] == "Seminar")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let course = |snapshot: &ReadBack, id: &str| {
        snapshot.workspace["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|course| course["id"] == id)
            .unwrap()
            .clone()
    };
    // Class days (slotledger `3eb157`), edited as a draft and saved at once.
    use crate::schedule::ClassStatus;
    let classes = |snapshot: &ReadBack| {
        crate::schedule::course_classes(&snapshot.workspace, &snapshot.school, &course_id).unwrap()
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
    let extra = format!("{course_id}-extra-{free}");
    let mark = |key: &str, mark| crate::schedule::DayMark {
        key: key.into(),
        mark,
    };
    use crate::schedule::SessionMark;
    let draft = crate::schedule::ClassDayDraft {
        add: vec![free.clone()],
        marks: vec![
            mark(&first.keys[0], SessionMark::Exam),
            mark(&extra, SessionMark::Cancelled),
        ],
        ..Default::default()
    };
    let now = chrono::DateTime::parse_from_rfc3339("2026-04-01T00:00:00+09:00").unwrap();
    let preview = |snapshot: &ReadBack, draft: &crate::schedule::ClassDayDraft| {
        crate::schedule::preview_class_days(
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
    let status_in = |view: &crate::schedule::ClassDaysView, date: &str| {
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
    let save = |draft: crate::schedule::ClassDayDraft| WorkspaceIntent::EditClassDays {
        course_id: course_id.clone(),
        draft,
    };
    let saved = mutate(&service, save(draft.clone()));
    assert_eq!(
        course(&saved, &course_id)["overrides"]["extraClasses"],
        json!([free])
    );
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
        save(crate::schedule::ClassDayDraft {
            add: vec![date.into()],
            ..Default::default()
        })
    };
    assert!(service.apply(add(&first.date)).is_err());
    assert!(service.apply(add("2030-01-07")).is_err());
}

#[test]
fn catalog_add_judges_stored_content_in_every_placed_quarter_and_rejects_the_whole_batch() {
    let service = service("catalog-first-year");
    // Added before any study profile: an unknown identity does not block.
    run(
        &service,
        WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-3Q".into(),
            offerings: vec![offering("202630300", "CSC.T301", &["3Q"])],
        },
    )
    .unwrap();
    run(
        &service,
        WorkspaceIntent::SetStudyProfile {
            admission_year: Some(2026),
            study_enrollments: vec![
                StudyEnrollment {
                    stage: crate::study_profile::StudyStage::Undergraduate,
                    entry_kind: crate::study_profile::StudyEntryKind::Regular,
                    entry_grade: Some(1),
                    admitted_term: "2026-1Q".into(),
                },
                StudyEnrollment {
                    stage: crate::study_profile::StudyStage::Master,
                    entry_kind: crate::study_profile::StudyEntryKind::Regular,
                    entry_grade: Some(1),
                    admitted_term: "2026-4Q".into(),
                },
            ],
        },
    )
    .unwrap();
    let allowed = offering("202630100", "CSC.T101", &["4Q"]);
    let canonical = offering("202630209", "LAH.T209-01", &["3Q", "4Q"]);
    service
        .store
        .catalog_upsert_offerings(&[allowed.clone(), canonical.clone()])
        .unwrap();
    let before = service.read_back().unwrap();

    // The requested 4Q is a master's term, but the stored offering would
    // also be placed into undergraduate 3Q and must be rejected there, even
    // though the submitted copy claims an allowed code. The allowed course
    // in the same batch is not written either.
    let mut submitted = canonical;
    submitted["code"] = json!("CSC.T101");
    let error = service
        .apply(WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-4Q".into(),
            offerings: vec![allowed.clone(), submitted],
        })
        .unwrap_err();
    assert!(matches!(error, DataError::InvalidInput(_)));
    let rejected = service.read_back().unwrap();
    assert_eq!(rejected.seq, before.seq);
    assert!(rows(&rejected.workspace, "courses")
        .unwrap()
        .any(|course| is_live(course) && course["code"] == "CSC.T301"));
    assert!(!rows(&rejected.workspace, "courses")
        .unwrap()
        .any(|course| course["code"] == "CSC.T101"));

    let accepted = run(
        &service,
        WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-4Q".into(),
            offerings: vec![allowed],
        },
    )
    .unwrap();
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
    let add = |term: &str, offering: Value| {
        run(
            &service,
            WorkspaceIntent::AddCatalogCourses {
                term_id: term.into(),
                offerings: vec![offering],
            },
        )
        .unwrap()
    };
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
    // A 3Q–4Q offering added outside its quarters stays in the quarter on screen.
    let outside = add("2026-2Q", offering("202630030", "CCC.C300", &["3Q", "4Q"]));
    assert_eq!(placed_terms(&outside, &id("202630030")), vec!["2026-2Q"]);

    add("2026-3Q", offering("202630010", "AAA.A100", &["3Q"]));
    add("2026-4Q", offering("202630020", "BBB.B200", &["4Q"]));
    let before = live_plans(&service.read_back().unwrap().workspace);
    // Added in 3Q, the 3Q–4Q offering goes into both quarters, beside the draft
    // it clashes with in 3Q.
    let added = add("2026-3Q", offering("202630020", "BBB.B200", &["3Q", "4Q"]));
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
        course["termId"], "2026-4Q",
        "an existing course keeps its quarter"
    );
    // The snapshot reads the offering an added course names from the catalog.
    let snapshot = service.read_back().unwrap();
    let detail =
        crate::schedule::course_detail(&snapshot.workspace, &snapshot.school, &id("202630020"));
    assert_eq!(detail.format.unwrap().kinds, ["lecture"]);

    // Undo removes the 3Q plan item the add placed and keeps the earlier 4Q
    // one.
    let undone = run(
        &service,
        WorkspaceIntent::UndoCatalogCourses {
            term_id: "2026-3Q".into(),
            offering_ids: vec!["202630020".into()],
        },
    )
    .unwrap();
    assert_eq!(live_plans(&undone), before);
    assert!(matches!(
        run(
            &service,
            WorkspaceIntent::UndoCatalogCourses {
                term_id: "2026-3Q".into(),
                offering_ids: vec!["202630020".into()],
            },
        ),
        Err(DataError::InvalidInput(_))
    ));

    // Desktop removal takes the course out of every planned quarter.
    add("2026-3Q", offering("202630020", "BBB.B200", &["3Q", "4Q"]));
    let course_id = id("202630020");
    let current = service.read_back().unwrap();
    let overview = |term: &str| {
        let crate::schedule::WorkspaceQueryResult::WorkspaceOverview(view) =
            crate::schedule::query(
                &current.workspace,
                &current.school,
                crate::schedule::WorkspaceQuery::WorkspaceOverview {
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
        run(
            &service,
            WorkspaceIntent::RemoveCatalogPlans {
                course_ids: vec![course_id.clone()],
                term_id: "2026-2Q".into(),
            }
        ),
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
    let removed = mutate(
        &service,
        WorkspaceIntent::RemoveCatalogPlans {
            course_ids: vec![course_id.clone()],
            term_id: "2026-3Q".into(),
        },
    );
    assert!(placed_terms(&removed.workspace, &course_id).is_empty());
    assert!(rows(&removed.workspace, "courses")
        .unwrap()
        .all(|row| row["id"] != course_id));

    // Removing the final draft drops its course from the lecture list and
    // search while retaining its identity for a later add.
    use crate::schedule::{query, WorkspaceQuery, WorkspaceQueryResult};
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

    let removed = mutate(
        &service,
        WorkspaceIntent::RemoveCatalogPlans {
            course_ids: vec![id("202630010")],
            term_id: "2026-3Q".into(),
        },
    );
    let before_batch = live_plans(&removed.workspace);
    let batch = mutate(
        &service,
        WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-3Q".into(),
            offerings: vec![
                offering("202630010", "AAA.A100", &["3Q"]),
                offering("202630020", "BBB.B200", &["3Q", "4Q"]),
            ],
        },
    );
    assert!(!placed_terms(&batch.workspace, &id("202630010")).is_empty());
    assert!(!placed_terms(&batch.workspace, &id("202630020")).is_empty());
    let undone = mutate(
        &service,
        WorkspaceIntent::UndoCatalogCourses {
            term_id: "2026-3Q".into(),
            offering_ids: vec!["202630010".into(), "202630020".into()],
        },
    );
    assert_eq!(live_plans(&undone.workspace), before_batch);

    let backup = crate::backup::BackupService::new(service.store.clone());
    let before_add = backup.snapshot().unwrap();
    add("2026-3Q", offering("202630010", "AAA.A100", &["3Q"]));
    let with_plan = backup.snapshot().unwrap();
    add("2026-3Q", offering("202630020", "BBB.B200", &["3Q", "4Q"]));
    backup
        .restore(
            &before_add,
            crate::data::WorkspaceChangeSource::CloudRestore,
        )
        .unwrap();
    assert!(matches!(
        run(
            &service,
            WorkspaceIntent::UndoCatalogCourses {
                term_id: "2026-3Q".into(),
                offering_ids: vec!["202630020".into()],
            },
        ),
        Err(DataError::InvalidInput(_))
    ));
    assert_eq!(
        live_plans(&service.read_back().unwrap().workspace),
        before_batch
    );

    let other_device = self::service("catalog-plan-merged");
    mutate(
        &other_device,
        WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-3Q".into(),
            offerings: vec![offering("202630010", "AAA.A100", &["3Q"])],
        },
    );
    crate::backup::BackupService::new(other_device.store.clone())
        .apply(&with_plan, crate::data::WorkspaceChangeSource::CloudSync)
        .unwrap();
    let backup = crate::backup::BackupService::new(other_device.store.clone());
    backup
        .restore(&with_plan, crate::data::WorkspaceChangeSource::CloudRestore)
        .unwrap();
    let aaa_id = rows(&other_device.read_back().unwrap().workspace, "courses")
        .unwrap()
        .find(|course| course["offeringId"] == "202630010")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    mutate(
        &other_device,
        WorkspaceIntent::EditCourseBatch {
            course_ids: vec![aaa_id],
            changes: CourseBatchChanges {
                credits: Some(3.0),
                language: None,
                instructor: None,
            },
        },
    );
    let mut revised = offering("202630010", "AAA.A100", &["3Q"]);
    revised["schedule"][0]["day"] = 2.into();
    let refreshed = mutate(
        &other_device,
        WorkspaceIntent::AddCatalogCourses {
            term_id: "2026-3Q".into(),
            offerings: vec![revised],
        },
    );
    let check_tuesday = |workspace: &Value| {
        let courses = crate::schedule::scheduled_courses(workspace, "2026-3Q");
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0]["offeringId"], "202630010");
        assert_eq!(courses[0]["meetings"][0]["days"], json!([2]));
        assert_eq!(courses[0]["credits"], 3.0);
    };
    check_tuesday(&refreshed.workspace);
    let offline = self::service("catalog-updated-clock-offline");
    let offline_backup = crate::backup::BackupService::new(offline.store.clone());
    offline_backup
        .restore(
            &backup.snapshot().unwrap(),
            crate::data::WorkspaceChangeSource::CloudRestore,
        )
        .unwrap();
    check_tuesday(&offline.read_back().unwrap().workspace);
    offline_backup
        .restore(
            &before_add,
            crate::data::WorkspaceChangeSource::CloudRestore,
        )
        .unwrap();
    let old = offline.read_back().unwrap();
    assert!(crate::schedule::scheduled_courses(&old.workspace, "2026-3Q").is_empty());
    drop(offline_backup);
    let offline_dir = offline.store.directory().to_path_buf();
    drop(offline);
    std::fs::remove_dir_all(offline_dir).unwrap();
    drop(backup);
    let directory = other_device.store.directory().to_path_buf();
    drop(other_device);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn old_catalog_drafts_keep_their_own_edits_across_reopen_sync_and_restore() {
    use crate::{
        backup::BackupService,
        data::{cloud_merge, parse_import, WorkspaceChangeSource},
    };

    let term = "2026-3Q";
    let origin = service("old-catalog-draft");
    mutate(
        &origin,
        WorkspaceIntent::AddCatalogCourses {
            term_id: term.into(),
            offerings: vec![offering("202630010", "AAA.A100", &["3Q"])],
        },
    );
    let mut old = origin.store.export_document().unwrap();
    let old_id = Uuid::now_v7().to_string();
    let offline_id = Uuid::now_v7().to_string();
    old["tables"]["plan_items"][0]["id"] = json!(old_id);
    let mut offline = old.clone();
    offline["tables"]["plan_items"][0]["id"] = json!(offline_id);
    let origin_dir = origin.store.directory().to_path_buf();
    drop(origin);
    std::fs::remove_dir_all(origin_dir).unwrap();

    let device = service("offline-catalog-draft");
    BackupService::new(device.store.clone())
        .apply(&offline, WorkspaceChangeSource::CloudSync)
        .unwrap();
    let directory = device.store.directory().to_path_buf();
    drop(device);
    let device = WorkspaceService::new(DataStore::initialize_dir(directory.clone()).unwrap().0);
    let backup = BackupService::new(device.store.clone());
    let apply = |document| {
        backup
            .apply(document, WorkspaceChangeSource::CloudSync)
            .unwrap()
    };
    let live_ids = || {
        let view = device.read_back().unwrap();
        assert_eq!(
            crate::schedule::scheduled_courses(&view.workspace, term).len(),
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
    let merged = cloud_merge::merge(&backup.snapshot().unwrap(), &cloud);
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
    drop(backup);
    drop(device);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn undo_waits_for_the_catalog_add_receipt_after_its_database_commit() {
    use crate::data::{CommitObserver, WorkspaceChangeSource};
    use std::{collections::BTreeSet, sync::mpsc, time::Duration};

    // Pause the first commit at the real event boundary, before mutate_commit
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
    let directory = service.store.directory().to_path_buf();
    let course = offering("202630010", "AAA.A100", &["3Q"]);
    service
        .store
        .catalog_upsert_offerings(std::slice::from_ref(&course))
        .unwrap();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    service.store.observe(Arc::new(PauseCommit(Mutex::new(Some((
        entered_tx, release_rx,
    ))))));
    std::thread::scope(|scope| {
        let add = scope.spawn(|| {
            run(
                &service,
                WorkspaceIntent::AddCatalogCourses {
                    term_id: "2026-3Q".into(),
                    offerings: vec![course],
                },
            )
        });
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let (finished_tx, finished_rx) = mpsc::channel();
        let current = &service;
        let undo = scope.spawn(move || {
            let result = current.mutate_commit(WorkspaceIntent::UndoCatalogCourses {
                term_id: "2026-3Q".into(),
                offering_ids: vec!["202630010".into()],
            });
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
    drop(service);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reminder_times_persist_and_invalid_settings_cannot_replace_them() {
    let service = service("reminder-times");
    // Before any choice, as after the one-time preference reset, every
    // reminder is on at the product's lead times.
    let initial = service.read_back().unwrap();
    let crate::schedule::WorkspaceQueryResult::Preferences(defaults) = crate::schedule::query(
        &initial.workspace,
        &initial.school,
        crate::schedule::WorkspaceQuery::Preferences,
    )
    .unwrap() else {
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
    let crate::schedule::WorkspaceQueryResult::Records(records) = crate::schedule::query(
        &read.workspace,
        &read.school,
        crate::schedule::WorkspaceQuery::Records { fields: vec![] },
    )
    .unwrap() else {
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

use crate::schedule::RoomScope;

/// A device that plans these published courses in `term`, with the published
/// calendar, and each course's id there.
fn planning(name: &str, term: &str, offerings: &[Value]) -> (WorkspaceService, Vec<String>) {
    let service = service(name);
    let calendar = serde_json::from_str(include_str!(
        "../../tests/fixtures/subscriptions/data/2026/academic-calendar.json"
    ))
    .unwrap();
    service
        .store
        .write(None, |tx| {
            crate::subscriptions::apply_reference(tx, Some(&calendar), None)
        })
        .unwrap();
    let added = mutate(
        &service,
        WorkspaceIntent::AddCatalogCourses {
            term_id: term.into(),
            offerings: offerings.to_vec(),
        },
    );
    let ids = offerings
        .iter()
        .map(|offering| {
            let courses = added.workspace["courses"].as_array().unwrap();
            let course = courses
                .iter()
                .find(|row| row["offeringId"] == offering["id"]);
            course.unwrap()["id"].as_str().unwrap().to_owned()
        })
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
    })
}

/// The form for a class's room, and the room its dated block shows.
fn class_room(snapshot: &ReadBack, key: &str) -> crate::schedule::ClassRoom {
    let query = crate::schedule::WorkspaceQuery::ClassRoom { key: key.into() };
    match crate::schedule::query(&snapshot.workspace, &snapshot.school, query) {
        Ok(crate::schedule::WorkspaceQueryResult::ClassRoom(form)) => form,
        other => panic!("class room expected, got {other:?}"),
    }
}

/// Each class of the course on its page, with the room it shows.
fn rooms_of(snapshot: &ReadBack, id: &str) -> Vec<String> {
    crate::schedule::course_detail(&snapshot.workspace, &snapshot.school, id)
        .meetings
        .into_iter()
        .map(|meeting| meeting.room)
        .collect()
}

/// 202602375 meets on Monday 5–6限 and Thursday 3–4限 in W8E-307.
#[test]
fn a_class_takes_a_room_every_week_or_once_and_the_schools_comes_back() {
    let offering = crate::subscriptions::tests::science("202602375");
    let (mac, ids) = planning("rooms-mac", "2026-3Q", std::slice::from_ref(&offering));
    let id = ids[0].as_str();
    let monday = |date: &str| format!("{id}-weekly-0-{date}");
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
    let thursday = format!("{id}-weekly-1-2026-10-22");
    let every = set_room(&mac, &first, "W9-322", RoomScope::Course).unwrap();
    assert_eq!(rooms_of(&every, id), ["W9-322", "W9-322"]);
    let back = set_room(&mac, &thursday, "", RoomScope::Course).unwrap();
    assert_eq!(rooms_of(&back, id), ["W8E-307", "W8E-307"]);
    set_room(&mac, &second, "W9-321", RoomScope::Slot).unwrap();

    // Two devices that each set another class keep both.
    let (pc, there) = planning("rooms-pc", "2026-3Q", &[offering]);
    let thursday = format!("{}-weekly-1-2026-10-22", there[0]);
    set_room(&pc, &thursday, "W9-324", RoomScope::Slot).unwrap();
    mac.store
        .merge_cloud_data(
            &pc.store.export_document().unwrap(),
            crate::data::WorkspaceChangeSource::CloudSync,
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

/// A course of the person's own has no school room: its meeting takes the room.
#[test]
fn a_persons_own_course_takes_the_weekly_room_in_its_meeting() {
    let (service, _) = planning("rooms-own", "2026-3Q", &[]);
    let saved = mutate(
        &service,
        WorkspaceIntent::SaveCourse {
            draft: json!({"code":"OWN.O100","title":"Own","meetings":[
                {"days":[1],"periods":[1,2],"startTime":"08:50","endTime":"10:30","room":"A"},
                {"days":[3],"periods":[],"startTime":"18:00","endTime":"19:00","room":"B"}
            ]}),
            term_id: "2026-3Q".into(),
            editing: None,
        },
    );
    let id = saved.workspace["courses"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let key = format!("{id}-weekly-1-2026-10-14");
    let form = class_room(&saved, &key);
    assert_eq!(form.scopes[0], RoomScope::Course);
    assert_eq!(form.school_room, None);
    assert_eq!(form.slot.unwrap().periods, None);
    let changed = set_room(&service, &key, "C", RoomScope::Slot).unwrap();
    assert_eq!(rooms_of(&changed, &id), ["A", "C"]);
}

/// CAP.H204 moved from M-157 to M-103 between these two releases. A room set
/// before that stays and is flagged until the person decides; one the school
/// itself moved to is no conflict.
#[test]
fn a_room_the_school_changed_after_the_persons_is_theirs_to_decide() {
    let release = |raw| crate::subscriptions::tests::offering(raw, "202602729");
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
        let (service, ids) = planning("rooms-changed", "2026-4Q", std::slice::from_ref(&before));
        let id = ids[0].as_str();
        let key = format!("{id}-weekly-0-2026-12-11");
        let flagged = |snapshot: &ReadBack| {
            let detail = crate::schedule::course_detail(&snapshot.workspace, &snapshot.school, id);
            let form = class_room(snapshot, &key).conflict;
            assert_eq!(detail.room_conflicts, Vec::from_iter(form.clone()));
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
    let offering = crate::subscriptions::tests::science("202630177");
    let (service, ids) = planning("rooms-doubled", "2026-1Q", &[offering]);
    let classes = |snapshot: &ReadBack| {
        crate::schedule::scheduled_courses(&snapshot.workspace, "2026-1Q")[0]["meetings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|meeting| (meeting["days"].clone(), meeting["periods"].clone()))
            .collect::<Vec<_>>()
    };
    let before = classes(&service.read_back().unwrap());
    let key = format!("{}-weekly-0-2026-04-20", ids[0]);
    let after = set_room(&service, &key, "M-178", RoomScope::Slot).unwrap();
    assert_eq!(classes(&after), before);
    assert_eq!(rooms_of(&after, &ids[0])[0], "M-178");
}

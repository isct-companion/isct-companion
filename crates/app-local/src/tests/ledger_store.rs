use super::*;

fn files(sha256: &str) -> Vec<FileRow> {
    vec![FileRow {
        name: "report.pdf".into(),
        sha256: sha256.into(),
        bytes: 6,
    }]
}

fn operation(id: &str) -> OperationRow {
    OperationRow {
        id: id.into(),
        preparation_id: "prepared".into(),
        site: "site".into(),
        user_id: 1,
        assign_id: 2,
        key: "key".into(),
        state: "prepared",
        updated_at: 0,
        value: id.into(),
        files: files(id),
    }
}

/// `claim` writes all of an operation or nothing: a caller that refuses the
/// preparation, and an unsettled operation in the way, leave neither a record
/// nor a file reference behind.
#[test]
fn a_claim_that_is_refused_or_blocked_records_nothing() {
    let path = app_infra::files::test_support::made_folder("isct-ledger").join(FILE);
    LedgerStore::create(&path).unwrap();
    let ledger = LedgerStore::open(&path).unwrap();
    let preparation = PreparationRow {
        id: "prepared".into(),
        expires_at: 10,
        value: "value".into(),
        files: files("snapshot"),
    };
    ledger
        .publish_preparation(&preparation, |_| Ok::<_, DataError>(None::<()>))
        .unwrap();
    let named = || ledger.expire(0, 0).unwrap().into_iter().collect::<Vec<_>>();

    let refused = ledger.claim("prepared", "run", |recorded| {
        assert_eq!(recorded.as_deref(), Some("value"));
        Err::<Option<(OperationRow, ())>, _>(DataError::conflict("refused"))
    });
    assert!(matches!(refused, Err(DataError::Conflict(_))));
    assert!(ledger.latest_for("prepared").unwrap().is_none());

    let claim = |id: &str| {
        ledger
            .claim("prepared", "run", |_| {
                Ok::<_, DataError>(Some((operation(id), ())))
            })
            .unwrap()
    };
    assert!(matches!(claim("first"), Claimed::Recorded(())));
    let Claimed::Unsettled((), busy) = claim("second") else {
        panic!("the first operation is not settled");
    };
    assert_eq!(busy, ["first"]);
    assert!(ledger.operation("second").unwrap().is_none());
    assert_eq!(named(), ["first", "snapshot"]);
}

/// The in-memory deadline follows committed checks and retries, including
/// after reopening, and survives a transaction that fails to commit.
#[test]
fn deadlines_follow_only_committed_work() {
    let path = app_infra::files::test_support::made_folder("isct-ledger-deadlines").join(FILE);
    LedgerStore::create(&path).unwrap();
    let ledger = LedgerStore::open(&path).unwrap();
    ledger
        .claim("prepared", "run", |_| {
            Ok::<_, DataError>(Some((operation("first"), ())))
        })
        .unwrap();
    let mut change = OperationChange {
        state: "outcome_unknown",
        owner: "run",
        updated_at: 1,
        value: "unknown",
        next_check: 10,
    };
    ledger
        .transition("first", "prepared", &change, None, 1)
        .unwrap();
    assert_eq!(ledger.next_due(), Some(10));
    ledger.schedule_check("first", 20, false).unwrap();
    drop(ledger);
    let ledger = LedgerStore::open(&path).unwrap();
    assert_eq!(ledger.next_due(), Some(20));
    change.state = "succeeded";
    let refresh = Refresh {
        operation: "first".into(),
        lms_course_id: 1,
        revision: 1,
    };
    ledger
        .transition("first", "outcome_unknown", &change, Some(refresh), 12)
        .unwrap();
    assert_eq!(ledger.next_due(), Some(12));
    ledger.refreshed("first", Some(30)).unwrap();
    // Reject the commit after the deadline was computed.
    ledger
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TABLE parent(id INTEGER PRIMARY KEY);
         CREATE TABLE child(id INTEGER REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED);
         CREATE TRIGGER reject_clear AFTER DELETE ON refresh_outbox
         BEGIN INSERT INTO child VALUES (1); END;",
        )
        .unwrap();
    assert!(ledger.refreshed("first", None).is_err());
    assert_eq!(ledger.next_due(), Some(30));
    assert_eq!(ledger.refreshes_due(30).unwrap().len(), 1);
    ledger
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_clear")
        .unwrap();
    ledger.refreshed("first", None).unwrap();
    assert_eq!(ledger.next_due(), None);
}

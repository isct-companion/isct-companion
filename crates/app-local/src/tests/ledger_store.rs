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

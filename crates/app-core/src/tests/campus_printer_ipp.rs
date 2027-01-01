use super::*;
use crate::test_support::NoVault;
use app_school::session::auth::SchoolAuthService;

const KEYWORD: u8 = 0x44;
const MIME: u8 = 0x49;
const INTEGER: u8 = 0x21;
const NAME: u8 = 0x42;

/// A request as Windows sends it on the wire: `operation`, its attributes,
/// then the document.
fn wire(operation: u16, attributes: &[(u8, &str, Vec<u8>)], document: &[u8]) -> Bytes {
    let mut bytes = vec![0x02, 0x00];
    bytes.extend_from_slice(&operation.to_be_bytes());
    bytes.extend_from_slice(&[0, 0, 0, 1, 0x01]);
    let preamble = [
        (0x47, "attributes-charset", b"utf-8".to_vec()),
        (0x48, "attributes-natural-language", b"en".to_vec()),
    ];
    for (tag, name, value) in preamble.iter().chain(attributes) {
        bytes.push(*tag);
        bytes.extend_from_slice(&(name.len() as u16).to_be_bytes());
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(&(value.len() as u16).to_be_bytes());
        bytes.extend_from_slice(value);
    }
    bytes.push(0x03);
    bytes.extend_from_slice(document);
    bytes.into()
}

/// The job options a Print-Job with `attributes` asks for, read exactly as
/// `handle` reads them.
fn options_of(attributes: &[(u8, &str, Vec<u8>)]) -> Result<PrintOptions, StatusCode> {
    options(&parse(wire(2, attributes, b"")).unwrap().attributes)
}

fn keyword<'a>(name: &'a str, value: &str) -> (u8, &'a str, Vec<u8>) {
    (KEYWORD, name, value.as_bytes().to_vec())
}

fn copies(n: i32) -> (u8, &'static str, Vec<u8>) {
    (INTEGER, "copies", n.to_be_bytes().to_vec())
}

fn settings(sides: Sides, color: ColorMode) -> Settings {
    Settings { sides, color }
}

// A Print-Job is read as one sides and color model every platform maps into.
// With no settings it prints like the printer's defaults: one collated copy,
// long-edge duplex, monochrome. What the dialog asked for is honoured where
// the printer offers it. A value the printer does not offer never fails the
// job (Windows would show it as an error and the person would lose it): it
// falls back to the default, and copies are clamped to what LPD repeats.
// Copies are always collated, whatever the dialog's collate box said. The
// document is exactly the bytes after the attributes; a wrong offset would
// send a corrupt PDF.
#[test]
fn print_job_options_honour_offered_settings_and_fall_back_for_the_rest() {
    let defaults = options_of(&[]).unwrap();
    assert_eq!(defaults.copies, 1);
    assert_eq!(defaults.settings, settings(Sides::LongEdge, ColorMode::Mono));

    let offered = options_of(&[
        copies(3),
        keyword("sides", "two-sided-short-edge"),
        keyword("print-color-mode", "color"),
    ])
    .unwrap();
    assert_eq!(offered.copies, 3);
    assert_eq!(offered.settings, settings(Sides::ShortEdge, ColorMode::Color));
    let one_sided = options_of(&[keyword("sides", "one-sided")]).unwrap();
    assert_eq!(one_sided.settings.sides, Sides::OneSided);

    let unoffered = options_of(&[
        copies(250),
        keyword("sides", "tumble"),
        keyword("print-color-mode", "auto"),
        keyword("multiple-document-handling", "separate-documents-uncollated-copies"),
    ])
    .unwrap();
    assert_eq!(unoffered.copies, CAPABILITIES.max_copies);
    assert_eq!(unoffered.settings, settings(Sides::LongEdge, ColorMode::Mono));
    assert_eq!(options_of(&[copies(0)]).unwrap().copies, 1);
    assert_eq!(
        options_of(&[keyword("print-color-mode", "bi-level")])
            .unwrap()
            .settings
            .color,
        ColorMode::Mono
    );

    let request = parse(wire(2, &[copies(2)], b"%PDF-1.7 body")).unwrap();
    assert_eq!(&request.document[..], b"%PDF-1.7 body");
}

// Only a PDF (or bytes a client did not name) is accepted; another format
// or a compressed upload is refused before a job exists.
#[test]
fn only_uncompressed_pdf_documents_are_accepted() {
    for format in ["application/pdf", "application/octet-stream"] {
        assert!(options_of(&[(MIME, "document-format", format.into())]).is_ok());
    }
    assert!(matches!(
        options_of(&[(MIME, "document-format", b"image/pwg-raster".to_vec())]),
        Err(StatusCode::ClientErrorDocumentFormatNotSupported)
    ));
    assert!(matches!(
        options_of(&[keyword("compression", "gzip")]),
        Err(StatusCode::ClientErrorCompressionNotSupported)
    ));
}

fn job_attribute<'a>(reply: &'a IppRequestResponse, name: &str) -> Option<&'a IppValue> {
    reply
        .attributes()
        .groups_of(DelimiterTag::JobAttributes)
        .find_map(|group| group.get(name))
        .map(IppAttribute::value)
}

const BOOLEAN: u8 = 0x22;
const URI: u8 = 0x45;

/// A queue whose Core has no account to bill: every send fails.
fn queue(name: &str) -> CampusPrintQueue {
    let store = crate::test_support::data(name);
    let core = Arc::new(Core::new(store, Arc::new(SchoolAuthService::new(NoVault))));
    CampusPrintQueue::new(
        core,
        "ipp://127.0.0.1:21000/ipp/test".into(),
        "urn:uuid:test".into(),
        Box::new(|message| message.key.to_string()),
    )
}

/// What the queue answers to `operation`: its status, the jobs it describes
/// by state, and whether the person is to be told of a failure.
async fn asked(
    queue: &CampusPrintQueue,
    operation: u16,
    attributes: &[(u8, &str, Vec<u8>)],
) -> (i16, Vec<IppValue>, bool) {
    let reply = queue
        .handle(wire(operation, attributes, b"%PDF-1.7 body"))
        .await
        .unwrap();
    let answer = IppParser::new(Cursor::new(reply.body)).parse().unwrap();
    let jobs = answer
        .attributes()
        .groups_of(DelimiterTag::JobAttributes)
        .map(|group| group.get("job-state").unwrap().value().clone())
        .collect();
    (answer.header().operation_or_status, jobs, reply.failed.is_some())
}

// A job made ahead of its document waits, can be cancelled only while it
// waits, and takes one document that is also its last. Each kind of job list
// holds the jobs it names, and what the queue does not know is refused under
// IPP's own code.
#[tokio::test]
async fn a_job_waits_for_its_document_or_is_cancelled() {
    let ok = StatusCode::SuccessfulOk as i16;
    let state = |state: JobState| IppValue::Enum(state.code());
    let queue = queue("campus-ipp-jobs");
    let first = queue.jobs().unwrap().next;
    let by_id = |id: i32| (INTEGER, "job-id", id.to_be_bytes().to_vec());
    let last = |last: bool| (BOOLEAN, "last-document", vec![u8::from(last)]);

    let (status, jobs, _) = asked(&queue, 5, &[]).await;
    assert_eq!((status, jobs), (ok, vec![state(JobState::Pending)]));
    let uri = format!("ipp://127.0.0.1:21000/ipp/test/jobs/{first}");
    let (status, jobs, _) = asked(&queue, 9, &[(URI, "job-uri", uri.into())]).await;
    assert_eq!((status, jobs), (ok, vec![state(JobState::Pending)]));

    // Not the last document, then the one the job is sent with.
    let refused = StatusCode::ClientErrorNotPossible as i16;
    let more = asked(&queue, 6, &[by_id(first), last(false)]).await;
    assert_eq!(more, (refused, vec![], false));
    let sent = asked(&queue, 6, &[by_id(first), last(true)]).await;
    assert_eq!(sent, (ok, vec![state(JobState::Aborted)], true));
    let again = asked(&queue, 6, &[by_id(first), last(true)]).await;
    assert_eq!(again, (refused, vec![], false));
    assert_eq!(asked(&queue, 8, &[by_id(first)]).await.0, refused);

    assert_eq!(asked(&queue, 5, &[]).await.0, ok);
    let waiting = asked(&queue, 10, &[]).await;
    assert_eq!(waiting, (ok, vec![state(JobState::Pending)], false));
    assert_eq!(asked(&queue, 8, &[by_id(first + 1)]).await, (ok, vec![], false));
    let ended = vec![state(JobState::Aborted), state(JobState::Canceled)];
    let completed = asked(&queue, 10, &[keyword("which-jobs", "completed")]).await;
    assert_eq!(completed, (ok, ended.clone(), false));
    let all = asked(&queue, 10, &[keyword("which-jobs", "all")]).await;
    assert_eq!(all, (ok, ended, false));
    assert_eq!(asked(&queue, 10, &[]).await, (ok, vec![], false));

    let unknown = StatusCode::ClientErrorNotFound as i16;
    for operation in [6, 8, 9] {
        assert_eq!(asked(&queue, operation, &[by_id(first + 2)]).await.0, unknown);
        assert_eq!(asked(&queue, operation, &[]).await.0, unknown);
    }
    let format = |name: &str| (MIME, "document-format", name.as_bytes().to_vec());
    let bad = StatusCode::ClientErrorDocumentFormatNotSupported as i16;
    for operation in [2, 4, 5] {
        assert_eq!(asked(&queue, operation, &[format("image/urf")]).await, (bad, vec![], false));
    }
    assert_eq!(asked(&queue, 4, &[format("application/pdf")]).await, (ok, vec![], false));
    let unsupported = StatusCode::ServerErrorOperationNotSupported as i16;
    assert_eq!(asked(&queue, 0x3c, &[]).await.0, unsupported);
    let mut old = wire(11, &[], b"").to_vec();
    old[0] = 3;
    let reply = queue.handle(old.into()).await.unwrap();
    let answer = IppParser::new(Cursor::new(reply.body)).parse().unwrap();
    let version = StatusCode::ServerErrorVersionNotSupported as i16;
    assert_eq!(answer.header().operation_or_status, version);
}

// Print-Job answers once the send has ended: a job that did not print is
// aborted with Core's words for why, stays so for Windows' polls, and is
// handed back for the person's notification.
#[tokio::test]
async fn a_failed_send_aborts_the_job_with_cores_message() {
    let queue = queue("campus-ipp");
    let reply = queue
        .handle(wire(2, &[(NAME, "job-name", b"report".to_vec())], b"%PDF-1.7 body"))
        .await
        .unwrap();
    let saved = "tools.campusPrinter.saveTheTokyoTechAccount";
    assert_eq!(
        reply.failed,
        Some(Failure {
            title: "report".into(),
            text: saved.into()
        })
    );
    let answer = IppParser::new(Cursor::new(reply.body)).parse().unwrap();
    assert_eq!(answer.header().operation_or_status, StatusCode::SuccessfulOk as i16);
    assert_eq!(
        job_attribute(&answer, "job-state"),
        Some(&IppValue::Enum(JobState::Aborted.code()))
    );
    let Some(IppValue::Integer(id)) = job_attribute(&answer, "job-id").cloned() else {
        panic!("no job-id");
    };

    let poll = queue
        .handle(wire(9, &[(INTEGER, "job-id", id.to_be_bytes().to_vec())], b""))
        .await
        .unwrap();
    assert_eq!(poll.failed, None);
    let poll = IppParser::new(Cursor::new(poll.body)).parse().unwrap();
    assert_eq!(
        job_attribute(&poll, "job-state"),
        Some(&IppValue::Enum(JobState::Aborted.code()))
    );
    assert_eq!(
        job_attribute(&poll, "job-state-message").map(ToString::to_string),
        Some(saved.to_string())
    );
}

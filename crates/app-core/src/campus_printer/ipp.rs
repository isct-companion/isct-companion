//! The Windows system queue's IPP receiver. Windows renders a job to PDF and
//! posts it here; Core sends it with `Core::campus_print` and answers
//! Print-Job or Send-Document once the send has ended: `completed` when the
//! printer took every copy, `aborted` with Core's words for why otherwise.
//! IPP usernames never select the billed student account.
//!
//! Jobs live in memory only, bounded, so Windows can poll them during this
//! run. Nothing is retained or resent: the printer bills at release, so a
//! job delivered twice costs nothing (`super`).
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
use crate::Core;
use ::ipp::{parser::IppParser, prelude::*};
use app_school::printer::{
    CampusPrintMessage, ColorMode, PrintOptions, Settings, Sides, CAPABILITIES,
};
use bytes::Bytes;
use std::{
    collections::BTreeMap,
    io::Cursor,
    sync::{Arc, Mutex},
    time::Instant,
};
mod attributes;

/// Jobs kept for Windows' polls; the oldest finished one makes room.
const MAX_JOBS: usize = 128;

#[derive(Debug, thiserror::Error)]
pub enum PrintQueueError {
    #[error("Invalid IPP message: {0}")]
    Protocol(#[from] ::ipp::parser::IppParseError),
    #[error("The print queue is unavailable.")]
    Unavailable,
}

/// A job's IPP `job-state` (RFC 8011 §5.3.7), limited to the states this
/// queue uses: a Create-Job waits for its document, a document is being
/// sent, then the job ends sent, failed or cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JobState {
    Pending,
    Processing,
    Canceled,
    Aborted,
    /// Every copy reached the printer, which holds it until release and
    /// never reports back, so this is the end as far as IPP goes.
    Completed,
}

impl JobState {
    fn code(self) -> i32 {
        match self {
            Self::Pending => 3,
            Self::Processing => 5,
            Self::Canceled => 7,
            Self::Aborted => 8,
            Self::Completed => 9,
        }
    }
    fn reason(self) -> &'static str {
        match self {
            Self::Pending => "job-incoming",
            Self::Processing => "job-printing",
            Self::Canceled => "job-canceled-by-user",
            Self::Aborted => "aborted-by-system",
            Self::Completed => "job-completed-successfully",
        }
    }
    fn is_terminal(self) -> bool {
        matches!(self, Self::Canceled | Self::Aborted | Self::Completed)
    }
    /// Whether the job is in the list `which` names (`which-jobs`).
    fn is_listed(self, which: &str) -> bool {
        match which {
            "all" => true,
            "completed" => self.is_terminal(),
            "not-completed" => !self.is_terminal(),
            _ => false,
        }
    }
}

#[derive(Clone)]
struct Job {
    id: i32,
    title: String,
    options: PrintOptions,
    state: JobState,
    message: String,
    created: Instant,
}

struct Jobs {
    next: i32,
    entries: BTreeMap<i32, Job>,
}

/// Words a message in the person's language (the shell owns the catalogs).
pub type Wording = Box<dyn Fn(&CampusPrintMessage) -> String + Send + Sync>;

/// A job that ended without printing, for the shell to tell the person.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub title: String,
    pub text: String,
}

pub struct IppReply {
    pub body: Vec<u8>,
    pub failed: Option<Failure>,
}

impl IppReply {
    fn new(response: IppRequestResponse, failed: Option<Failure>) -> Self {
        Self {
            body: response.to_bytes().to_vec(),
            failed,
        }
    }
}

/// Why a request is not done.
enum Refusal {
    /// Windows is told so, with IPP's own code.
    Status(StatusCode),
    Broken(PrintQueueError),
}

impl From<StatusCode> for Refusal {
    fn from(code: StatusCode) -> Self {
        Self::Status(code)
    }
}

impl From<PrintQueueError> for Refusal {
    fn from(error: PrintQueueError) -> Self {
        Self::Broken(error)
    }
}

/// One parsed request; `document` shares the body's buffer.
struct Request {
    header: IppHeader,
    attributes: IppAttributes,
    document: Bytes,
}

pub struct CampusPrintQueue {
    core: Arc<Core>,
    uri: String,
    printer_uuid: String,
    started: Instant,
    wording: Wording,
    jobs: Mutex<Jobs>,
}

impl CampusPrintQueue {
    pub fn new(core: Arc<Core>, uri: String, printer_uuid: String, wording: Wording) -> Self {
        Self {
            core,
            uri,
            printer_uuid,
            started: Instant::now(),
            wording,
            jobs: Mutex::new(Jobs {
                next: first_job_id(),
                entries: BTreeMap::new(),
            }),
        }
    }

    fn jobs(&self) -> Result<std::sync::MutexGuard<'_, Jobs>, PrintQueueError> {
        self.jobs.lock().map_err(|_| PrintQueueError::Unavailable)
    }

    fn lookup(&self, id: i32) -> Result<Option<Job>, PrintQueueError> {
        Ok(self.jobs()?.entries.get(&id).cloned())
    }

    fn update(&self, id: i32, state: JobState, message: String) -> Result<(), PrintQueueError> {
        if let Some(job) = self.jobs()?.entries.get_mut(&id) {
            job.state = state;
            job.message = message;
        }
        Ok(())
    }

    /// Answers one request of Windows'. Only a message that is no IPP, or a
    /// queue that broke, gives no answer.
    pub async fn handle(&self, body: Bytes) -> Result<IppReply, PrintQueueError> {
        let request = parse(body)?;
        let mut response = IppRequestResponse::new_response(
            request.header.version,
            StatusCode::SuccessfulOk,
            request.header.request_id,
        )?;
        if !matches!(request.header.version.0, 0x0100 | 0x0101 | 0x0200) {
            set_status(&mut response, StatusCode::ServerErrorVersionNotSupported);
            return Ok(IppReply::new(response, None));
        }

        let failed = match self.answer(&request, &mut response).await {
            Ok(failed) => failed,
            Err(Refusal::Status(code)) => {
                set_status(&mut response, code);
                None
            }
            Err(Refusal::Broken(error)) => return Err(error),
        };
        log_answer(&request, response.header().operation_or_status);
        Ok(IppReply::new(response, failed))
    }

    /// Does what `request` asks. Returns the failure to tell the person.
    async fn answer(
        &self,
        request: &Request,
        response: &mut IppRequestResponse,
    ) -> Result<Option<Failure>, Refusal> {
        let attributes = &request.attributes;
        match Operation::from_i16(request.header.operation_or_status) {
            Some(Operation::GetPrinterAttributes) => {
                let uptime = self.started.elapsed().as_secs() as i32;
                attributes::printer(response, &self.uri, &self.printer_uuid, uptime)?;
            }
            Some(Operation::ValidateJob) => {
                options(attributes)?;
            }
            Some(Operation::PrintJob) => {
                let job = self.create(attributes)?;
                return self.submit(request, response, job.id).await;
            }
            Some(Operation::CreateJob) => {
                let job = self.create(attributes)?;
                self.describe(response, &job)?;
            }
            Some(Operation::SendDocument) => {
                let job = self.job(attributes)?;
                // One job takes one document.
                let last = value(attributes, "last-document") == Some(&IppValue::Boolean(true));
                if job.state != JobState::Pending || !last {
                    return Err(StatusCode::ClientErrorNotPossible.into());
                }
                return self.submit(request, response, job.id).await;
            }
            Some(Operation::CancelJob) => self.cancel(attributes)?,
            Some(Operation::GetJobAttributes) => {
                self.describe(response, &self.job(attributes)?)?;
            }
            Some(Operation::GetJobs) => {
                let which = text(attributes, "which-jobs");
                let which = which.as_deref().unwrap_or("not-completed");
                let jobs: Vec<_> = self.jobs()?.entries.values().cloned().collect();
                for job in jobs.iter().filter(|job| job.state.is_listed(which)) {
                    self.describe(response, job)?;
                }
            }
            _ => return Err(StatusCode::ServerErrorOperationNotSupported.into()),
        }
        Ok(None)
    }

    /// The job a request names.
    fn job(&self, attributes: &IppAttributes) -> Result<Job, Refusal> {
        let job = match job_id(attributes) {
            Some(id) => self.lookup(id)?,
            None => None,
        };
        job.ok_or(StatusCode::ClientErrorNotFound.into())
    }

    /// A new job, waiting for its document.
    fn create(&self, attributes: &IppAttributes) -> Result<Job, Refusal> {
        let options = options(attributes)?;
        if self.core.runtime.tasks().is_closed() {
            return Err(StatusCode::ServerErrorNotAcceptingJobs.into());
        }

        let mut jobs = self.jobs()?;
        if jobs.entries.len() >= MAX_JOBS {
            let mut entries = jobs.entries.iter();
            let finished = entries.find(|(_, job)| job.state.is_terminal());
            let Some(oldest) = finished.map(|(id, _)| *id) else {
                return Err(StatusCode::ServerErrorBusy.into());
            };
            jobs.entries.remove(&oldest);
        }
        let id = jobs.next;
        jobs.next = id.checked_add(1).ok_or(PrintQueueError::Unavailable)?;
        let job = Job {
            id,
            title: text(attributes, "job-name").unwrap_or_else(|| "Campus print".into()),
            options,
            state: JobState::Pending,
            message: "Waiting for document".into(),
            created: Instant::now(),
        };
        jobs.entries.insert(id, job.clone());
        Ok(job)
    }

    fn cancel(&self, attributes: &IppAttributes) -> Result<(), Refusal> {
        let id = self.job(attributes)?.id;
        let mut jobs = self.jobs()?;
        match jobs.entries.get_mut(&id) {
            Some(job) if job.state == JobState::Pending => {
                job.state = JobState::Canceled;
                job.message = "Canceled before submission".into();
                Ok(())
            }
            _ => Err(StatusCode::ClientErrorNotPossible.into()),
        }
    }

    /// Sends the request's document for pending job `id` and answers with
    /// the job as the send left it. Returns the failure to tell the person.
    async fn submit(
        &self,
        request: &Request,
        response: &mut IppRequestResponse,
        id: i32,
    ) -> Result<Option<Failure>, Refusal> {
        check_document_format(&request.attributes)?;
        let (title, options) = self.claim(id)?;

        let document = request.document.clone();
        let sent = self.core.campus_print(document, title.clone(), options);
        let outcome = sent.await;

        let text = (self.wording)(&outcome.message());
        let printed = outcome.printed();
        let state = if printed {
            JobState::Completed
        } else {
            JobState::Aborted
        };
        self.update(id, state, text.clone())?;
        if let Some(job) = self.lookup(id)? {
            self.describe(response, &job)?;
        }
        Ok((!printed).then_some(Failure { title, text }))
    }

    /// Takes a pending job for its send: a second Send-Document is refused.
    fn claim(&self, id: i32) -> Result<(String, PrintOptions), Refusal> {
        let mut jobs = self.jobs()?;
        let Some(job) = jobs.entries.get_mut(&id) else {
            return Err(StatusCode::ClientErrorNotFound.into());
        };
        if job.state != JobState::Pending {
            return Err(StatusCode::ClientErrorNotPossible.into());
        }
        job.state = JobState::Processing;
        job.message = "Sending to the campus printer".into();
        Ok((job.title.clone(), job.options))
    }

    /// Adds `job` to the answer as Windows' list of jobs reads it.
    fn describe(
        &self,
        response: &mut IppRequestResponse,
        job: &Job,
    ) -> Result<(), PrintQueueError> {
        let mut group = IppAttributeGroup::new(DelimiterTag::JobAttributes);
        for (name, val) in [
            ("job-id", IppValue::Integer(job.id)),
            ("job-uri", IppValue::new_uri(format!("{}/jobs/{}", self.uri, job.id))?),
            ("job-printer-uri", IppValue::new_uri(self.uri.clone())?),
            ("job-state", IppValue::Enum(job.state.code())),
            ("job-state-message", IppValue::new_text_without_language(job.message.clone())?),
            ("job-state-reasons", IppValue::new_keyword(job.state.reason())?),
            (
                "job-printer-up-time",
                IppValue::Integer(self.started.elapsed().as_secs() as i32),
            ),
            (
                "time-at-creation",
                IppValue::Integer(
                    job.created
                        .saturating_duration_since(self.started)
                        .as_secs() as i32,
                ),
            ),
        ] {
            group
                .attributes_mut()
                .push(IppAttribute::with_name(name, val)?);
        }
        response.attributes_mut().groups_mut().push(group);
        Ok(())
    }
}

/// A random starting point makes it unlikely that a job Windows still
/// lists after a restart points to a different job in this run.
fn first_job_id() -> i32 {
    (uuid::Uuid::new_v4().as_u128() % 1_000_000_000) as i32 + 1
}

/// The header and attributes, and the document after them as a view of the
/// same buffer: the body is never copied.
fn parse(body: Bytes) -> Result<Request, PrintQueueError> {
    let (header, attributes, reader) = IppParser::new(Cursor::new(body.clone())).parse_parts()?;
    let start = reader.into_inner().position() as usize;
    Ok(Request {
        header,
        attributes,
        document: body.slice(start..),
    })
}

fn value<'a>(attributes: &'a IppAttributes, name: &str) -> Option<&'a IppValue> {
    attributes
        .groups()
        .iter()
        .find_map(|group| group.get(name))
        .map(IppAttribute::value)
}

fn text(attributes: &IppAttributes, name: &str) -> Option<String> {
    value(attributes, name).map(ToString::to_string)
}

/// The job a request names, by its number or at the end of its address.
fn job_id(attributes: &IppAttributes) -> Option<i32> {
    if let Some(IppValue::Integer(id)) = value(attributes, "job-id") {
        return Some(*id);
    }
    let uri = text(attributes, "job-uri")?;
    uri.rsplit('/').next()?.parse().ok()
}

fn set_status(response: &mut IppRequestResponse, code: StatusCode) {
    response.header_mut().operation_or_status = code as i16;
}

/// Job operations, and any refusal, say what Windows asked and got; the
/// printer and job polls that succeed are not logged.
fn log_answer(request: &Request, answer: i16) {
    let operation = request.header.operation_or_status;
    if answer == StatusCode::SuccessfulOk as i16 && matches!(operation, 9..=11) {
        return;
    }
    let attribute = |name| text(&request.attributes, name);
    log::info!(
        "[campus-printer] IPP operation 0x{operation:04x} answered 0x{answer:04x} (format {:?}, sides {:?}, color {:?}, copies {:?})",
        attribute("document-format"),
        attribute("sides"),
        attribute("print-color-mode"),
        attribute("copies"),
    );
}

/// Each sides option and its IPP `sides` keyword.
const SIDES: [(Sides, &str); 3] = [
    (Sides::OneSided, "one-sided"),
    (Sides::LongEdge, "two-sided-long-edge"),
    (Sides::ShortEdge, "two-sided-short-edge"),
];
/// Each color option and its IPP `print-color-mode` keyword.
const COLORS: [(ColorMode, &str); 2] =
    [(ColorMode::Mono, "monochrome"), (ColorMode::Color, "color")];

fn keyword<T: PartialEq + Copy>(table: &[(T, &'static str)], option: T) -> &'static str {
    table
        .iter()
        .find_map(|(each, keyword)| (*each == option).then_some(*keyword))
        .unwrap_or_default()
}

/// The option a request's `name` keyword picks from `table`, if it is one.
fn chosen<T: Copy>(attributes: &IppAttributes, name: &str, table: &[(T, &str)]) -> Option<T> {
    let keyword = text(attributes, name)?;
    table
        .iter()
        .find_map(|(each, name)| (*name == keyword).then_some(*each))
}

/// Windows names the rendered PDF `application/pdf`; some clients send
/// `application/octet-stream`. Core checks the bytes either way.
fn check_document_format(attributes: &IppAttributes) -> Result<(), StatusCode> {
    let format = text(attributes, "document-format");
    if !matches!(format.as_deref(), None | Some("application/pdf" | "application/octet-stream")) {
        return Err(StatusCode::ClientErrorDocumentFormatNotSupported);
    }
    let compression = text(attributes, "compression");
    if !matches!(compression.as_deref(), None | Some("none")) {
        return Err(StatusCode::ClientErrorCompressionNotSupported);
    }
    Ok(())
}

/// Job settings never fail a job: a value this printer does not offer falls
/// back to the printer's default, and copies are clamped to what LPD
/// repeats. The transport always sends whole documents, so copies are
/// collated whatever `multiple-document-handling` asks.
fn options(attributes: &IppAttributes) -> Result<PrintOptions, StatusCode> {
    check_document_format(attributes)?;
    let defaults = CAPABILITIES.defaults;
    let copies = match value(attributes, "copies") {
        Some(IppValue::Integer(n)) => (*n).clamp(1, CAPABILITIES.max_copies as i32) as u32,
        _ => 1,
    };
    Ok(PrintOptions {
        copies,
        settings: Settings {
            sides: chosen(attributes, "sides", &SIDES).unwrap_or(defaults.sides),
            color: chosen(attributes, "print-color-mode", &COLORS).unwrap_or(defaults.color),
        },
    })
}

#[cfg(test)]
#[path = "../tests/campus_printer_ipp.rs"]
mod tests;

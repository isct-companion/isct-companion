//! Course reviews: tags, a self-reported grade and a short text per subject,
//! written under the anonymous identity's pen (`identity`).
//!
//! Reading needs no request about a subject: every member downloads the
//! whole tag file once a day, and the course page and the list are built
//! from it here. Only a subject's texts are asked for, with a daily pass
//! that does not name the pen.
mod browse;
mod core;
mod courses;
mod file;
mod model;
mod outbox;
mod tags;

pub use model::*;
pub(crate) use self::core::AnonymousSlot;
pub use self::core::Anonymous;

use crate::{
    data::DataStore,
    identity::{
        http::{Failure, ServiceClient},
        stored::Identity,
        IdentityError, IdentityService,
    },
    locale::ContentLanguage,
};
use file::ReviewFile;
use outbox::Outbox;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
};
use tokio::sync::Mutex;

#[derive(Debug, thiserror::Error)]
pub enum ReviewError {
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("The review request was malformed")]
    InvalidInput,
    #[error("No such subject or review")]
    NotFound,
    #[error("The subject is not one the review service knows")]
    UnknownSubject,
    #[error("Reviews could not be read or saved on this device")]
    Storage,
    #[error("Writing reviews is suspended until {until}")]
    Suspended { until: String },
    #[error("This semester's new reviews are used up")]
    Quota,
    #[error("Today's reads are used up")]
    DailyLimit,
    #[error("Reading texts is stopped for this identity")]
    ReadingStopped,
    #[error("The terms must be accepted before a text is sent")]
    Terms,
    /// "My reviews" proves authorship, so it opens behind the device check.
    #[error(transparent)]
    OwnerCheck(#[from] crate::saved_secrets::OwnerCheckError),
}

impl From<Failure> for ReviewError {
    fn from(failure: Failure) -> Self {
        match &failure {
            Failure::Refused { code, detail, .. } => match code.as_str() {
                "suspended" => Self::Suspended {
                    until: detail.get("until").and_then(Value::as_str).unwrap_or("forever").to_owned(),
                },
                "quota" => Self::Quota,
                "daily-limit" => Self::DailyLimit,
                "reading-stopped" => Self::ReadingStopped,
                "unknown-subject" => Self::UnknownSubject,
                "invalid-review" | "invalid-request" => Self::InvalidInput,
                "not-found" => Self::NotFound,
                _ => Self::Identity(failure.into()),
            },
            Failure::Transport(_) => Self::Identity(failure.into()),
        }
    }
}

impl ReviewError {
    /// The request never reached the service: what waits stays on the device.
    fn offline(&self) -> bool {
        matches!(
            self,
            Self::Identity(IdentityError::Network | IdentityError::Timeout | IdentityError::Unavailable)
        )
    }
}

/// Subjects whose texts one identity reads a day, until today's pass says
/// otherwise: the service's default, which a moderator may lower.
const DAILY_READS: u32 = 30;

/// Today in Japan, the day the service counts reads and files by.
fn today() -> String {
    crate::schedule::japan_today(crate::clock::now()).to_string()
}

#[derive(Default)]
struct State {
    file: Option<Arc<ReviewFile>>,
    etag: Option<String>,
    /// The day the file was last asked for.
    checked: Option<String>,
    pass: Option<(String, String, u32)>,
    /// Texts read today, by subject.
    texts: BTreeMap<String, Vec<ReviewText>>,
    texts_day: Option<String>,
    /// The service's answer about this pen's reviews, for the form.
    mine: Option<Vec<MyReview>>,
}

pub struct CourseReviews {
    identity: Arc<IdentityService>,
    client: Arc<ServiceClient>,
    folder: PathBuf,
    state: Mutex<State>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteMine {
    suspended_until: Option<String>,
    warning: Option<String>,
    reviews: Vec<RemoteReview>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteReview {
    subject: String,
    tags: Vec<String>,
    ai_tags: Vec<String>,
    ai_dropped: Vec<String>,
    year: Option<u16>,
    teachers: Option<Vec<String>>,
    score: Option<u8>,
    text: Option<String>,
    waiting: bool,
    text_state: TextState,
    reason: Option<String>,
}

impl CourseReviews {
    pub(crate) fn new(identity: Arc<IdentityService>, folder: PathBuf) -> Self {
        let client = identity.reviews();
        let state = State {
            file: std::fs::read(folder.join("review-file.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .map(Arc::new),
            etag: std::fs::read_to_string(folder.join("review-file.etag")).ok(),
            ..State::default()
        };
        Self { identity, client, folder, state: Mutex::new(state) }
    }

    pub(crate) async fn act(&self, action: ReviewAction, store: &DataStore) -> Result<ReviewAnswer, ReviewError> {
        match action {
            ReviewAction::Subject { subject, course_id, teacher } => {
                self.subject(store, subject, course_id, teacher).await.map(|page| ReviewAnswer::Subject { page })
            }
            ReviewAction::Browse { filter, sort, offset, limit } => {
                let file = self.file().await;
                let (workspace, _, _) = store.view(&["courses"].into()).map_err(|_| ReviewError::Storage)?;
                let language = ContentLanguage::of(&workspace);
                let year = crate::reference_refresh::academic_year(&workspace)
                    .and_then(|year| u16::try_from(year).ok());
                let offerings = match year {
                    Some(year) => crate::catalog::offerings(store, year).map_err(|_| ReviewError::Storage)?,
                    None => Vec::new(),
                };
                let index = store.subject_index().map_err(|_| ReviewError::Storage)?;
                let current = courses::current_subjects(store)?;
                Ok(ReviewAnswer::Browse {
                    page: browse::page(
                        browse::Sources {
                            file: file.as_deref(),
                            offerings: &offerings,
                            index: &index,
                            current: &current,
                            language,
                        },
                        &filter,
                        sort,
                        offset,
                        limit.min(200),
                    ),
                })
            }
            ReviewAction::Texts { subject } => self.texts(&subject).await.map(|texts| ReviewAnswer::Texts { texts }),
            ReviewAction::Taken => {
                let reviewed = self.reviewed_subjects().await;
                Ok(ReviewAnswer::Taken {
                    courses: courses::taken_courses(store, &reviewed)?,
                    quick: tags::overall(),
                })
            }
            ReviewAction::Form { subject, course_id } => {
                self.form(store, subject, course_id).await.map(|form| ReviewAnswer::Form { form })
            }
            ReviewAction::Submit { drafts, accept_terms } => {
                self.submit(drafts, accept_terms).await?;
                Ok(ReviewAnswer::Done)
            }
            ReviewAction::Delete { subject } => {
                self.change_outbox(|outbox| {
                    outbox.drafts.retain(|draft| draft.subject != subject);
                    if !outbox.deletes.contains(&subject) {
                        outbox.deletes.push(subject.clone());
                    }
                })?;
                self.flush_quietly().await?;
                Ok(ReviewAnswer::Done)
            }
            ReviewAction::Mine => self.mine(store).await.map(|mine| ReviewAnswer::Mine { mine }),
            ReviewAction::Report { id, reason } => {
                let body = serde_json::to_vec(&json!({ "id": id, "reason": reason })).map_err(|_| ReviewError::Storage)?;
                self.with_pass(|pass| {
                    let body = body.clone();
                    async move {
                        self.client
                            .send_bytes(Method::POST, "/v1/reports", body, &[("x-pass", pass)])
                            .await
                            .map(|_| ())
                    }
                })
                .await?;
                Ok(ReviewAnswer::Done)
            }
            ReviewAction::Hide { id } => {
                self.change_outbox(|outbox| {
                    if !outbox.hidden.contains(&id) {
                        outbox.hidden.push(id.clone());
                    }
                })?;
                let mut state = self.state.lock().await;
                for texts in state.texts.values_mut() {
                    texts.retain(|text| text.id != id);
                }
                Ok(ReviewAnswer::Done)
            }
        }
    }

    /// The tag file, asked for once a day; the copy here when offline.
    async fn file(&self) -> Option<Arc<ReviewFile>> {
        let mut state = self.state.lock().await;
        let day = today();
        if state.checked.as_deref() != Some(day.as_str()) {
            let headers: Vec<(&str, String)> =
                state.etag.iter().map(|etag| ("if-none-match", etag.clone())).collect();
            if let Ok((bytes, etag)) = self.client.send_bytes(Method::GET, "/v1/file", Vec::new(), &headers).await {
                state.checked = Some(day);
                if !bytes.is_empty() {
                    if let Ok(file) = serde_json::from_slice::<ReviewFile>(&bytes) {
                        // The copy on disk is a cache: losing it costs one download.
                        let _ = std::fs::create_dir_all(&self.folder)
                            .and_then(|()| std::fs::write(self.folder.join("review-file.json"), &bytes));
                        if let Some(etag) = &etag {
                            let _ = std::fs::write(self.folder.join("review-file.etag"), etag);
                        }
                        state.file = Some(Arc::new(file));
                        state.etag = etag;
                    }
                }
            }
        }
        state.file.clone()
    }

    fn hidden(&self) -> BTreeSet<String> {
        self.identity
            .held()
            .ok()
            .and_then(|identity| identity.secret.local_key().ok())
            .and_then(|key| Outbox::load(&self.folder, &key).ok())
            .map(|outbox| outbox.hidden.into_iter().collect())
            .unwrap_or_default()
    }

    async fn subject(
        &self,
        store: &DataStore,
        subject: Option<String>,
        course_id: Option<String>,
        teacher: Option<String>,
    ) -> Result<SubjectReviews, ReviewError> {
        let course = course_id.as_deref().map(|id| courses::course_subject(store, id)).transpose()?;
        let subject = subject
            .or_else(|| course.as_ref().and_then(|course| course.subject.clone()))
            .ok_or(ReviewError::NotFound)?;
        let file = self.file().await;
        let (workspace, _, _) = store.view(&["courses"].into()).map_err(|_| ReviewError::Storage)?;
        let english = ContentLanguage::of(&workspace) == ContentLanguage::En;
        let class = course.as_ref().map(|course| course.teachers.clone()).unwrap_or_default();
        let hidden = self.hidden();
        let (blocks, teachers, grades, texts) = file
            .as_ref()
            .map(|file| file.page(&subject, &class, teacher.as_deref(), &hidden))
            .unwrap_or_default();
        let state = self.state.lock().await;
        let texts_read = state.texts_day.as_deref() == Some(today().as_str()) && state.texts.contains_key(&subject);
        let read_limit = state
            .pass
            .as_ref()
            .filter(|(day, _, _)| *day == today())
            .map_or(DAILY_READS, |(_, _, limit)| *limit);
        Ok(SubjectReviews {
            title: course
                .as_ref()
                .map(|course| course.title.clone())
                .or_else(|| file.as_ref().and_then(|file| file.title(&subject, english)))
                .unwrap_or_default(),
            codes: store.subject_index().map_err(|_| ReviewError::Storage)?.codes(&subject).to_vec(),
            class_teachers: class,
            teachers,
            blocks,
            grades,
            texts,
            texts_read,
            read_limit,
            file_day: file.as_ref().map(|file| file.day.clone()),
            subject,
        })
    }

    /// The certified identity, with its pen known to the review service.
    async fn registered(&self) -> Result<Identity, ReviewError> {
        let identity = self.identity.held()?;
        if !identity.registered {
            let pen = identity.secret.pen()?;
            let certificate = identity.certificate.as_ref().ok_or(IdentityError::NotEnrolled)?.encode();
            let _: Value = self
                .client
                .signed(&pen, Method::POST, "/v1/pen", Some(&json!({ "certificate": certificate })))
                .await?;
            self.identity.mark_registered(identity.clone())?;
        }
        Ok(identity)
    }

    /// Runs `request` with today's pass, asking for a new one once if the
    /// service no longer takes it.
    async fn with_pass<F, Fut, T>(&self, request: F) -> Result<T, ReviewError>
    where
        F: Fn(String) -> Fut,
        Fut: std::future::Future<Output = Result<T, Failure>>,
    {
        for attempt in 0..2 {
            let pass = self.pass(attempt > 0).await?;
            match request(pass).await {
                Err(Failure::Refused { code, .. }) if code == "pass" && attempt == 0 => continue,
                other => return other.map_err(ReviewError::from),
            }
        }
        Err(ReviewError::Identity(IdentityError::Response))
    }

    async fn pass(&self, renew: bool) -> Result<String, ReviewError> {
        let day = today();
        if !renew {
            if let Some((pass_day, pass, _)) = &self.state.lock().await.pass {
                if *pass_day == day {
                    return Ok(pass.clone());
                }
            }
        }
        let identity = self.registered().await?;
        #[derive(Deserialize)]
        struct Issued {
            pass: String,
            day: String,
            limit: u32,
        }
        let issued: Issued = self.client.signed(&identity.secret.pen()?, Method::POST, "/v1/pass", Some(&json!({}))).await?;
        self.state.lock().await.pass = Some((issued.day, issued.pass.clone(), issued.limit));
        Ok(issued.pass)
    }

    async fn texts(&self, subject: &str) -> Result<ReviewTexts, ReviewError> {
        let day = today();
        {
            let mut state = self.state.lock().await;
            if state.texts_day.as_deref() != Some(day.as_str()) {
                state.texts.clear();
                state.texts_day = Some(day.clone());
            }
        }
        let cached = self.state.lock().await.texts.get(subject).cloned();
        let texts = match cached {
            Some(texts) => texts,
            None => {
                #[derive(Deserialize)]
                struct Answer {
                    texts: Vec<ReviewText>,
                }
                let path = format!("/v1/texts/{subject}");
                let answer: Answer = self
                    .with_pass(|pass| {
                        let path = path.clone();
                        async move {
                            let (bytes, _) = self.client.send_bytes(Method::GET, &path, Vec::new(), &[("x-pass", pass)]).await?;
                            serde_json::from_slice(&bytes).map_err(|_| Failure::Transport(IdentityError::Response))
                        }
                    })
                    .await?;
                let hidden = self.hidden();
                let texts: Vec<ReviewText> = answer.texts.into_iter().filter(|text| !hidden.contains(&text.id)).collect();
                self.state.lock().await.texts.insert(subject.to_owned(), texts.clone());
                texts
            }
        };
        let state = self.state.lock().await;
        let reads_left = state
            .pass
            .as_ref()
            .filter(|(pass_day, _, _)| *pass_day == day)
            .map(|(_, _, limit)| limit.saturating_sub(state.texts.len() as u32));
        Ok(ReviewTexts { texts, reads_left })
    }

    fn change_outbox(&self, change: impl FnOnce(&mut Outbox)) -> Result<(), ReviewError> {
        let key = self.identity.held()?.secret.local_key()?;
        let mut outbox = Outbox::load(&self.folder, &key)?;
        change(&mut outbox);
        outbox.save(&self.folder, &key)
    }

    async fn submit(&self, drafts: Vec<ReviewDraft>, accept_terms: bool) -> Result<(), ReviewError> {
        let drafts = drafts.into_iter().map(tags::settle).collect::<Result<Vec<_>, _>>()?;
        let key = self.identity.held()?.secret.local_key()?;
        let mut outbox = Outbox::load(&self.folder, &key)?;
        outbox.terms_accepted |= accept_terms;
        if !outbox.terms_accepted && drafts.iter().any(|draft| draft.text.is_some()) {
            return Err(ReviewError::Terms);
        }
        for draft in drafts {
            outbox.deletes.retain(|subject| *subject != draft.subject);
            outbox.drafts.retain(|waiting| waiting.subject != draft.subject);
            outbox.drafts.push(draft);
        }
        outbox.save(&self.folder, &key)?;
        self.flush_quietly().await
    }

    /// Sends what waits. Offline, it stays for the next try; a refusal
    /// leaves it too, so the author sees and changes it.
    async fn flush_quietly(&self) -> Result<(), ReviewError> {
        match self.flush().await {
            Err(error) if error.offline() => Ok(()),
            other => other,
        }
    }

    pub(crate) async fn flush(&self) -> Result<(), ReviewError> {
        let identity = self.registered().await?;
        let key = identity.secret.local_key()?;
        let outbox = Outbox::load(&self.folder, &key)?;
        if outbox.is_empty() {
            return Ok(());
        }
        let pen = identity.secret.pen()?;
        if !outbox.drafts.is_empty() {
            let mine: RemoteMine = self
                .client
                .signed(&pen, Method::POST, "/v1/reviews", Some(&json!({ "reviews": outbox.drafts })))
                .await?;
            self.change_outbox(|outbox| outbox.drafts.clear())?;
            self.remember(mine).await;
        }
        for subject in &outbox.deletes {
            let mine: RemoteMine = match self
                .client
                .signed(&pen, Method::POST, "/v1/reviews/delete", Some(&json!({ "subject": subject })))
                .await
            {
                // Never sent, so nothing to take back.
                Err(Failure::Refused { code, .. }) if code == "not-found" => {
                    self.change_outbox(|outbox| outbox.deletes.retain(|waiting| waiting != subject))?;
                    continue;
                }
                other => other?,
            };
            self.change_outbox(|outbox| outbox.deletes.retain(|waiting| waiting != subject))?;
            self.remember(mine).await;
        }
        Ok(())
    }

    async fn remember(&self, mine: RemoteMine) {
        self.state.lock().await.mine = Some(mine.reviews.into_iter().map(|review| review.into()).collect());
    }

    async fn reviewed_subjects(&self) -> Vec<String> {
        let mut subjects: Vec<String> = self
            .state
            .lock()
            .await
            .mine
            .iter()
            .flatten()
            .map(|review| review.draft.subject.clone())
            .collect();
        if let Ok(key) = self.identity.held().and_then(|identity| identity.secret.local_key()) {
            if let Ok(outbox) = Outbox::load(&self.folder, &key) {
                subjects.extend(outbox.drafts.into_iter().map(|draft| draft.subject));
                subjects.retain(|subject| !outbox.deletes.contains(subject));
            }
        }
        subjects
    }

    async fn mine(&self, store: &DataStore) -> Result<MyReviews, ReviewError> {
        let flushed = self.flush().await;
        let identity = self.registered().await;
        let remote = match identity {
            Ok(identity) if flushed.as_ref().is_ok() || flushed.as_ref().is_err_and(ReviewError::offline) => {
                match self.client.signed::<RemoteMine>(&identity.secret.pen()?, Method::GET, "/v1/mine", None).await {
                    Ok(mine) => Some(mine),
                    Err(Failure::Transport(_)) => None,
                    Err(refused) => return Err(refused.into()),
                }
            }
            Ok(_) => return Err(flushed.err().unwrap_or(ReviewError::Storage)),
            Err(error) if error.offline() => None,
            Err(error) => return Err(error),
        };
        let file = self.file().await;
        let (workspace, _, _) = store.view(&["courses"].into()).map_err(|_| ReviewError::Storage)?;
        let english = ContentLanguage::of(&workspace) == ContentLanguage::En;
        let title = |subject: &str| file.as_ref().and_then(|file| file.title(subject, english)).unwrap_or_default();
        let offline = remote.is_none();
        let (suspended_until, warning) = remote
            .as_ref()
            .map(|mine| (mine.suspended_until.clone(), mine.warning.clone()))
            .unwrap_or_default();
        if let Some(mine) = remote {
            self.remember(mine).await;
        }
        let mut reviews: Vec<MyReview> = self.state.lock().await.mine.clone().unwrap_or_default();
        let outbox = Outbox::load(&self.folder, &self.identity.held()?.secret.local_key()?)?;
        reviews.retain(|review| !outbox.deletes.contains(&review.draft.subject));
        for draft in outbox.drafts {
            reviews.retain(|review| review.draft.subject != draft.subject);
            reviews.push(MyReview {
                draft,
                title: String::new(),
                ai_tags: Vec::new(),
                unsent: true,
                waiting: false,
                text_state: TextState::None,
                reason: None,
            });
        }
        for review in &mut reviews {
            review.title = title(&review.draft.subject);
        }
        Ok(MyReviews { reviews, suspended_until, warning, offline })
    }

    async fn form(
        &self,
        store: &DataStore,
        subject: Option<String>,
        course_id: Option<String>,
    ) -> Result<ReviewForm, ReviewError> {
        let course = course_id.as_deref().map(|id| courses::course_subject(store, id)).transpose()?;
        let subject = subject
            .or_else(|| course.as_ref().and_then(|course| course.subject.clone()))
            .ok_or(ReviewError::NotFound)?;
        let key = self.identity.held()?.secret.local_key()?;
        let outbox = Outbox::load(&self.folder, &key)?;
        let earlier = self
            .state
            .lock()
            .await
            .mine
            .iter()
            .flatten()
            .find(|review| review.draft.subject == subject)
            .map(|review| review.draft.clone());
        let existing = earlier.is_some() || outbox.drafts.iter().any(|draft| draft.subject == subject);
        let draft = outbox
            .drafts
            .iter()
            .find(|draft| draft.subject == subject)
            .cloned()
            .or(earlier)
            .unwrap_or_else(|| ReviewDraft {
                subject: subject.clone(),
                year: course.as_ref().and_then(|course| course.year),
                teachers: course.as_ref().map(|course| course.teachers.clone()).filter(|names| !names.is_empty()),
                ..ReviewDraft::default()
            });
        let file = self.file().await;
        let (workspace, _, _) = store.view(&["courses"].into()).map_err(|_| ReviewError::Storage)?;
        let english = ContentLanguage::of(&workspace) == ContentLanguage::En;
        let class = course.as_ref().map(|course| course.teachers.clone()).unwrap_or_default();
        let teacher_choices = if class.is_empty() {
            file.as_ref()
                .map(|file| file.page(&subject, &[], None, &BTreeSet::new()).1)
                .unwrap_or_default()
        } else {
            class.clone()
        };
        Ok(ReviewForm {
            title: course
                .as_ref()
                .map(|course| course.title.clone())
                .or_else(|| file.as_ref().and_then(|file| file.title(&subject, english)))
                .unwrap_or_default(),
            rows: tags::form_rows(),
            draft,
            teachers_narrow: !class.is_empty(),
            teacher_choices,
            text_limit: tags::TEXT_LIMIT as u32,
            terms_accepted: outbox.terms_accepted,
            existing,
            hides_exam: tags::NO_EXAM.to_owned(),
            subject,
        })
    }

    /// A full reset: this device's waiting reviews and cached files go.
    pub(crate) fn forget_on_device(&self) -> Result<(), ReviewError> {
        match std::fs::remove_dir_all(&self.folder) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(ReviewError::Storage),
            _ => Ok(()),
        }
    }
}

impl From<RemoteReview> for MyReview {
    fn from(review: RemoteReview) -> Self {
        Self {
            draft: ReviewDraft {
                subject: review.subject,
                tags: review.tags,
                ai_dropped: review.ai_dropped,
                year: review.year,
                teachers: review.teachers,
                score: review.score,
                text: review.text,
            },
            title: String::new(),
            ai_tags: review.ai_tags,
            unsent: false,
            waiting: review.waiting,
            text_state: review.text_state,
            reason: review.reason,
        }
    }
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![
        ReviewSource::decl(cfg),
        YearCount::decl(cfg),
        TagCount::decl(cfg),
        TagRow::decl(cfg),
        SourceBlock::decl(cfg),
        TeacherGroup::decl(cfg),
        TeacherBlock::decl(cfg),
        GradeBands::decl(cfg),
        SubjectReviews::decl(cfg),
        ReviewText::decl(cfg),
        ReviewTexts::decl(cfg),
        BrowseSort::decl(cfg),
        BrowseTag::decl(cfg),
        BrowseFilter::decl(cfg),
        BrowseRow::decl(cfg),
        BrowsePage::decl(cfg),
        FormRow::decl(cfg),
        ReviewDraft::decl(cfg),
        ReviewForm::decl(cfg),
        TextState::decl(cfg),
        MyReview::decl(cfg),
        MyReviews::decl(cfg),
        TakenCourse::decl(cfg),
        ReportReason::decl(cfg),
        ReviewAction::decl(cfg),
        ReviewAnswer::decl(cfg),
    ]
}

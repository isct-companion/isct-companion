//! Course reviews: tags, a self-reported mark and a short text per subject,
//! written under the anonymous identity's pen (`identity`). What the pages
//! and the form say is `app_rules::reviews`; this fetches, sends and keeps.
//!
//! Reading asks for no subject: every member downloads the whole review file
//! once a day, and the pages are built from it here. Only a subject's texts
//! are asked for, with a daily pass that does not name the pen.
mod duty;
mod error;
mod outbox;

pub use app_rules::reviews::*;
pub use error::ReviewError;

use crate::identity::{
    http::{Failure, ServiceClient},
    keys::SigningKey,
    Held, IdentityError, IdentityService,
};
use crate::read_models::finder::FinderCache;
use app_infra::{files::durable_replace, lock::Guarded};
use app_local::store::DataStore;
use app_rules::{
    finder::{browse_page, FinderCatalog, Sources},
    freshness::reference::academic_year,
    schedule::school_reads::SchoolReads,
    text::locale::ContentLanguage,
    workspace::dates::japan_today,
};
use chrono::NaiveDate;
use duty::{file_day, Due};
use outbox::{Outbox, Sending, Waiting};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// The day's reads are named once no more than this are left.
const FEW_READS: u32 = 5;
const FILE: &str = "review-file.json";
const ETAG: &str = "review-file.etag";

/// Today in Japan, the day the service counts reads and files by.
fn today() -> String {
    japan_today(app_infra::clock::now()).to_string()
}

fn subjects_of<'a>(drafts: impl IntoIterator<Item = &'a ReviewDraft>) -> Vec<String> {
    let subjects = drafts.into_iter().map(|draft| draft.subject.clone());
    subjects.collect()
}

struct Pass {
    day: String,
    pass: String,
}

#[derive(Default)]
struct State {
    file: Option<Arc<ReviewFile>>,
    etag: Option<String>,
    /// The newest file day already asked for.
    checked: Option<NaiveDate>,
    /// Counts the times the device forgot everything: a download begun before
    /// one is not kept.
    forgotten: u32,
    pass: Option<Pass>,
    /// Texts read on `texts_day`, by subject.
    texts: BTreeMap<String, Vec<ReviewText>>,
    texts_day: String,
    /// What the service still allows on `texts_day`.
    reads_left: Option<u32>,
    /// The service's last answer about this pen's reviews.
    mine: Option<Vec<RemoteReview>>,
}

pub struct CourseReviews {
    identity: Arc<IdentityService>,
    client: Arc<ServiceClient>,
    store: DataStore,
    folder: PathBuf,
    state: Mutex<State>,
    /// The course finder's catalogs, which the subject list searches too.
    finder: Arc<FinderCache>,
    /// Held over each change of the outbox file.
    outbox: Mutex<()>,
    /// One download and one sending at a time.
    fetching: tokio::sync::Mutex<()>,
    sending: tokio::sync::Mutex<()>,
    due: Mutex<Due>,
    /// Tells the plan engine that `due` came forward.
    wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteMine {
    suspended_until: Option<String>,
    /// Names the pen to a moderator who lifts the suspension.
    suspension_code: Option<String>,
    warning: Option<String>,
    reviews: Vec<RemoteReview>,
    /// Drafts of this request the service did not take.
    #[serde(default)]
    refused: Vec<RemoteRefusal>,
}

#[derive(Deserialize)]
struct RemoteRefusal {
    subject: String,
    code: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteReview {
    #[serde(flatten)]
    draft: ReviewDraft,
    ai_tags: Vec<String>,
    removed_tags: Vec<String>,
    state: Option<ReviewState>,
    reason: Option<String>,
}

/// The identity, and the reviews written under it.
pub struct Anonymous {
    pub(crate) identity: Arc<IdentityService>,
    pub(crate) reviews: Arc<CourseReviews>,
}

impl Anonymous {
    /// A full reset of this device.
    pub(crate) async fn forget_on_device(&self) -> Result<(), ReviewError> {
        self.identity.forget_on_device().await?;
        self.reviews.forget_on_device()
    }
}

impl CourseReviews {
    pub(crate) fn new(
        identity: Arc<IdentityService>,
        store: DataStore,
        finder: Arc<FinderCache>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let folder = store.paths().root().join("course-reviews");
        let file = std::fs::read(folder.join(FILE)).ok();
        let file = file.and_then(|bytes| ReviewFile::read(&bytes));
        let state = State {
            etag: file
                .is_some()
                .then(|| std::fs::read_to_string(folder.join(ETAG)).ok())
                .flatten(),
            file: file.map(Arc::new),
            ..State::default()
        };
        Self {
            client: identity.reviews(),
            identity,
            store,
            folder,
            state: Mutex::new(state),
            finder,
            outbox: Mutex::default(),
            fetching: Default::default(),
            sending: Default::default(),
            due: Mutex::new(Due::now()),
            wake: Box::new(wake),
        }
    }

    pub(crate) async fn act(&self, action: ReviewAction) -> Result<ReviewAnswer, ReviewError> {
        match action {
            ReviewAction::Subject { subject, course_id } => {
                let page = self.subject(subject, course_id).await?;
                Ok(ReviewAnswer::Subject { page })
            }
            ReviewAction::Browse { filter, offset, limit } => {
                let page = self.browse(&filter, offset, limit).await?;
                Ok(ReviewAnswer::Browse { page })
            }
            ReviewAction::Texts { subject } => {
                let texts = self.texts(&subject).await?;
                Ok(ReviewAnswer::Texts { texts })
            }
            ReviewAction::Taken => {
                let reviewed = self.reviewed_subjects();
                let (workspace, school) = self.courses()?;
                let index = self.store.subject_index()?;
                let courses = taken_courses(&workspace, &school, &index, &reviewed);
                Ok(ReviewAnswer::Taken {
                    term: taken_term(&workspace, &courses),
                    courses,
                    quick: overall(),
                    needs_identity: self.identity.held().is_err(),
                })
            }
            ReviewAction::Form { subject, course_id } => {
                let form = self.form(subject, course_id)?;
                Ok(ReviewAnswer::Form { form })
            }
            ReviewAction::Check { draft } => Ok(ReviewAnswer::Check { check: check(draft) }),
            ReviewAction::Submit { drafts, accept_terms } => {
                self.submit(drafts, accept_terms, false).await?;
                Ok(ReviewAnswer::Done)
            }
            ReviewAction::SubmitQuick { mut drafts } => {
                let subjects = subjects_of(&drafts);
                let reviewed = self.reviewed_subjects();
                drafts.retain(|draft| !reviewed.contains(&draft.subject));
                self.submit(drafts, false, true).await?;
                // One refused before waits in the outbox and was not sent.
                self.none_refused(&subjects)?;
                Ok(ReviewAnswer::Done)
            }
            ReviewAction::Delete { subject } => {
                self.change_outbox(|outbox| {
                    outbox.drafts.retain(|item| item.draft.subject != subject);
                    if !outbox.deletes.contains(&subject) {
                        outbox.deletes.push(subject.clone());
                    }
                })?;
                self.send_or_wait().await?;
                Ok(ReviewAnswer::Done)
            }
            ReviewAction::DropAiTag { subject, tag } => {
                let mut draft = self.own_draft(&subject)?.ok_or(ReviewError::NotFound)?;
                draft.ai_dropped.push(tag);
                // Its text is the one the terms were accepted for.
                self.submit(vec![draft], true, false).await?;
                Ok(ReviewAnswer::Done)
            }
            ReviewAction::Mine => {
                let mine = self.mine().await?;
                Ok(ReviewAnswer::Mine { mine })
            }
            ReviewAction::Report { id, reason } => {
                self.report(&id, reason).await?;
                Ok(ReviewAnswer::Done)
            }
            ReviewAction::Hide { id } => {
                self.change_outbox(|outbox| {
                    if !outbox.hidden.contains(&id) {
                        outbox.hidden.push(id.clone());
                    }
                })?;
                for texts in self.state.guard().texts.values_mut() {
                    texts.retain(|text| text.id != id);
                }
                Ok(ReviewAnswer::Done)
            }
        }
    }

    /// Reads this person's reviews again before a view that says which subjects
    /// they reviewed or edits one: written from what this device last knew, a
    /// new answer would replace a review from before a restart or from another
    /// device. Out of reach, what was read since the start serves.
    pub(crate) async fn load_own(&self, action: &ReviewAction) -> Result<(), ReviewError> {
        if !matches!(
            action,
            ReviewAction::Taken
                | ReviewAction::Form { .. }
                | ReviewAction::SubmitQuick { .. }
                | ReviewAction::DropAiTag { .. }
        ) {
            return Ok(());
        }
        match self.fetch_mine().await {
            Ok(mine) => self.remember(mine),
            // Without an identity there is nothing to replace.
            Err(ReviewError::Identity(IdentityError::NotEnrolled)) => {}
            Err(error) if error.offline() && self.state.guard().mine.is_some() => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }

    /// Reads this person's reviews once after a start, in the background: a
    /// subject page names what it offers from them and waits for nothing. The
    /// form reads them again.
    async fn learn_own(&self) {
        if self.state.guard().mine.is_none() {
            if let Ok(mine) = self.fetch_mine().await {
                self.remember(mine);
            }
        }
    }

    async fn fetch_mine(&self) -> Result<RemoteMine, ReviewError> {
        let pen = self.registered().await?.secret.pen()?;
        let mine = self.client.signed(&pen, Method::GET, "/v1/mine", None);
        Ok(mine.await?)
    }

    /// Whether answering `action` shows or deletes what this person wrote.
    /// Without an identity there is nothing of theirs to ask the check for.
    pub(crate) fn touches_own(&self, action: &ReviewAction) -> bool {
        if matches!(self.identity.held(), Err(IdentityError::NotEnrolled)) {
            return false;
        }
        match action {
            ReviewAction::Mine | ReviewAction::DropAiTag { .. } | ReviewAction::Delete { .. } => {
                true
            }
            ReviewAction::Form { subject, course_id } => {
                let subject = self.subject_of(subject.clone(), course_id.as_deref());
                subject.is_ok_and(|(subject, _)| self.reviewed_subjects().contains(&subject))
            }
            _ => false,
        }
    }

    fn courses(&self) -> Result<(Arc<Value>, Arc<SchoolReads>), ReviewError> {
        let fields = ["courses", "lmsCourses", "memberships", "grades"];
        let (workspace, school, _) = self.store.view(&fields.into())?;
        Ok((workspace, school))
    }

    /// The subject a page is about, and the class it was opened from.
    fn subject_of(
        &self,
        subject: Option<String>,
        course_id: Option<&str>,
    ) -> Result<(String, Option<CourseSubject>), ReviewError> {
        let (workspace, school) = self.courses()?;
        let index = self.store.subject_index()?;
        let course = match course_id {
            Some(id) => match course_subject(&workspace, &school, &index, id)? {
                Some(course) => Some(course),
                None => self.store.catalog_offering(id)?.map(|offering| {
                    class_subject(&offering, &index, ContentLanguage::of(&workspace))
                }),
            },
            None => None,
        };
        let subject = subject
            .or_else(|| course.as_ref()?.subject.clone())
            .ok_or(ReviewError::NotFound)?;
        Ok((subject, course))
    }

    /// The review file on this device; a search asks nothing else of reviews.
    pub(crate) fn file(&self) -> Option<Arc<ReviewFile>> {
        self.state.guard().file.clone()
    }

    /// The file for a page. The first one is waited for; later ones come in
    /// the background while the last one shows. None without an identity.
    async fn page_file(&self) -> Result<Option<Arc<ReviewFile>>, ReviewError> {
        match self.identity.held() {
            Ok(_) => {}
            // It may be at the LMS, from another device of the person.
            Err(IdentityError::NotEnrolled) => {
                if !self.identity.found().await {
                    return Ok(None);
                }
                self.identity_changed();
            }
            Err(error) => return Err(error.into()),
        }
        if self.file().is_none() {
            match self.registered().await {
                Ok(_) => {}
                // Deleted on another device meanwhile.
                Err(ReviewError::Identity(IdentityError::NotEnrolled)) => return Ok(None),
                Err(error) => return Err(error),
            }
            self.refresh().await?;
        } else if self.state.guard().checked != Some(file_day(app_infra::clock::now())) {
            self.due.guard().refresh_now();
            (self.wake)();
        }
        // The visit also looks after the identity's copy at the LMS.
        if self.due.guard().look_now() {
            (self.wake)();
        }
        Ok(self.file())
    }

    /// Asks for the day's review file, once.
    async fn refresh(&self) -> Result<(), ReviewError> {
        let _one = self.fetching.lock().await;
        let day = file_day(app_infra::clock::now());
        let (etag, forgotten) = {
            let state = self.state.guard();
            if state.checked == Some(day) {
                return Ok(());
            }
            (state.etag.clone(), state.forgotten)
        };
        let (bytes, etag) = self
            .with_pass(|pass| {
                let known = etag.clone().map(|etag| ("if-none-match", etag));
                let headers: Vec<_> = [("x-pass", pass)].into_iter().chain(known).collect();
                async move {
                    self.client
                        .send_bytes(Method::GET, "/v1/file", Vec::new(), &headers)
                        .await
                }
            })
            .await?;
        // An unchanged file answers no bytes.
        let file = match bytes.is_empty() {
            true => None,
            false => Some(ReviewFile::read(&bytes).ok_or(IdentityError::Response)?),
        };
        // Held while the files are written, so that a reset finds them.
        let mut state = self.state.guard();
        if state.forgotten != forgotten {
            return Ok(());
        }
        if let Some(file) = file {
            // The copy on disk is a cache: losing it costs one download.
            let kept = std::fs::create_dir_all(&self.folder)
                .and_then(|()| durable_replace(&self.folder.join(FILE), &bytes))
                .and_then(|()| {
                    let etag = etag.as_deref().unwrap_or_default();
                    durable_replace(&self.folder.join(ETAG), etag.as_bytes())
                });
            if let Err(error) = kept {
                log::warn!("[course-reviews] the review file was not kept: {error}");
            }
            state.file = Some(Arc::new(file));
            state.etag = etag;
            // The file names texts published with it.
            state.texts.clear();
        }
        state.checked = Some(day);
        Ok(())
    }

    fn hidden(&self) -> BTreeSet<String> {
        self.load_outbox()
            .map(|outbox| outbox.hidden.into_iter().collect())
            .unwrap_or_default()
    }

    async fn subject(
        &self,
        subject: Option<String>,
        course_id: Option<String>,
    ) -> Result<SubjectReviews, ReviewError> {
        let (subject, course) = self.subject_of(subject, course_id.as_deref())?;
        let file = self.page_file().await?;
        let reviewed = self.reviewed_subjects().contains(&subject);
        let class = course
            .as_ref()
            .map(|course| course.teachers.clone())
            .unwrap_or_default();
        let hidden = self.hidden();
        let day = today();
        let state = self.state.guard();
        let blocks = file
            .as_ref()
            .map(|file| file.blocks(&subject, &class, &hidden))
            .unwrap_or_default();
        let class_reviewed = blocks.iter().any(|block| block.this_class);
        Ok(SubjectReviews {
            title: self.title(&subject, course.as_ref(), file.as_deref())?,
            codes: self.store.subject_index()?.codes(&subject).to_vec(),
            blocks,
            class_unreviewed: if class_reviewed { Vec::new() } else { class },
            reviewed,
            texts: file
                .as_ref()
                .map_or(0, |file| file.texts(&subject, &hidden)),
            texts_read: state.texts_day == day && state.texts.contains_key(&subject),
            file_day: file.as_ref().map(|file| file.day.clone()),
            needs_identity: file.is_none(),
            subject,
        })
    }

    fn title(
        &self,
        subject: &str,
        course: Option<&CourseSubject>,
        file: Option<&ReviewFile>,
    ) -> Result<String, ReviewError> {
        let (workspace, _) = self.courses()?;
        let (_, catalog) = self.catalog(&workspace)?;
        if let Some(title) = catalog.subject_title(subject) {
            return Ok(title.to_owned());
        }
        if let Some(course) = course {
            return Ok(course.title.clone());
        }
        let english = ContentLanguage::of(&workspace) == ContentLanguage::En;
        let named = file.and_then(|file| file.title(subject, english));
        Ok(named.unwrap_or_else(|| {
            let index = self.store.subject_index().unwrap_or_default();
            index.codes(subject).first().cloned().unwrap_or_default()
        }))
    }

    /// This year's catalog.
    fn catalog(&self, workspace: &Value) -> Result<(u64, Arc<FinderCatalog>), ReviewError> {
        let year = academic_year(workspace).and_then(|year| year.try_into().ok());
        let catalog = self
            .finder
            .catalog(&self.store, year.unwrap_or_default(), workspace)?;
        Ok(catalog)
    }

    async fn browse(
        &self,
        filter: &BrowseFilter,
        offset: u32,
        limit: u32,
    ) -> Result<BrowsePage, ReviewError> {
        let file = self.page_file().await?;
        let (workspace, school) = self.courses()?;
        let (_, catalog) = self.catalog(&workspace)?;
        let current = current_subjects(&workspace, &school, &catalog.subjects);
        let sources = Sources {
            file: file.as_deref(),
            catalog: &catalog,
            current: &current,
        };
        Ok(BrowsePage {
            needs_identity: file.is_none(),
            ..browse_page(sources, filter, offset, limit.min(200))
        })
    }

    /// The certified identity, with its pen known to the review service.
    async fn registered(&self) -> Result<Held, ReviewError> {
        Ok(self.identity.registered().await?)
    }

    /// Runs `request` with today's pass, asking for a new one once if the
    /// service no longer takes it.
    async fn with_pass<F, Fut, T>(&self, request: F) -> Result<T, ReviewError>
    where
        F: Fn(String) -> Fut,
        Fut: std::future::Future<Output = Result<T, Failure>>,
    {
        let first = request(self.pass(false).await?).await;
        let answer = match first {
            Err(Failure::Refused { code, .. }) if code == "pass" => {
                request(self.pass(true).await?).await
            }
            other => other,
        };
        Ok(answer?)
    }

    async fn pass(&self, renew: bool) -> Result<String, ReviewError> {
        let day = today();
        if !renew {
            let state = self.state.guard();
            if let Some(pass) = state.pass.as_ref().filter(|pass| pass.day == day) {
                return Ok(pass.pass.clone());
            }
        }
        let identity = self.registered().await?;
        #[derive(Deserialize)]
        struct Issued {
            pass: String,
            day: String,
        }
        let issued: Issued = self
            .client
            .signed(&identity.secret.pen()?, Method::POST, "/v1/pass", Some(&json!({})))
            .await?;
        self.state.guard().pass = Some(Pass {
            day: issued.day,
            pass: issued.pass.clone(),
        });
        Ok(issued.pass)
    }

    async fn texts(&self, subject: &str) -> Result<ReviewTexts, ReviewError> {
        let day = today();
        let read = {
            let mut state = self.state.guard();
            if state.texts_day != day {
                state.texts.clear();
                state.reads_left = None;
                state.texts_day.clone_from(&day);
            }
            state.texts.get(subject).cloned()
        };
        let texts = match read {
            Some(texts) => texts,
            None => {
                let (texts, left) = self.fetch_texts(subject).await?;
                let mut state = self.state.guard();
                state.reads_left = Some(left);
                state.texts.insert(subject.to_owned(), texts.clone());
                texts
            }
        };
        let reads_left = self.state.guard().reads_left;
        Ok(ReviewTexts {
            texts,
            reads_left: reads_left.filter(|left| *left <= FEW_READS),
        })
    }

    async fn fetch_texts(&self, subject: &str) -> Result<(Vec<ReviewText>, u32), ReviewError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Answer {
            texts: Vec<ReviewText>,
            reads_left: u32,
        }
        let path = format!("/v1/texts/{subject}");
        let answer: Answer = self
            .with_pass(|pass| {
                let path = &path;
                async move {
                    self.client
                        .send(Method::GET, path, None, &[("x-pass", pass)])
                        .await
                }
            })
            .await?;
        let hidden = self.hidden();
        let texts = answer.texts.into_iter();
        let texts = texts.filter(|text| !hidden.contains(&text.id)).collect();
        Ok((texts, answer.reads_left))
    }

    async fn report(&self, id: &str, reason: ReportReason) -> Result<(), ReviewError> {
        let body = json!({ "id": id, "reason": reason });
        self.with_pass(|pass| {
            let body = &body;
            async move {
                self.client
                    .send::<Value>(Method::POST, "/v1/reports", Some(body), &[("x-pass", pass)])
                    .await
            }
        })
        .await?;
        Ok(())
    }

    fn load_outbox(&self) -> Result<Outbox, ReviewError> {
        let key = self.identity.held()?.secret.local_key()?;
        Outbox::load(&self.folder, &key)
    }

    fn change_outbox(&self, change: impl FnOnce(&mut Outbox)) -> Result<(), ReviewError> {
        let key = self.identity.held()?.secret.local_key()?;
        let _one = self.outbox.guard();
        let mut outbox = Outbox::load(&self.folder, &key)?;
        change(&mut outbox);
        outbox.save(&self.folder, &key)
    }

    /// `only_new`: a draft gives way to a review of its subject that the service
    /// has by the time it arrives.
    async fn submit(
        &self,
        drafts: Vec<ReviewDraft>,
        accept: bool,
        only_new: bool,
    ) -> Result<(), ReviewError> {
        let drafts = drafts
            .into_iter()
            .map(settle)
            .collect::<Result<Vec<_>, _>>()?;
        let accepted = accept || self.load_outbox()?.terms_accepted;
        if !accepted && drafts.iter().any(|draft| draft.text.is_some()) {
            return Err(ReviewError::Terms);
        }
        let subjects = subjects_of(&drafts);
        self.change_outbox(|outbox| {
            outbox.terms_accepted = accepted;
            for draft in drafts {
                outbox.put(draft, only_new);
            }
        })?;
        self.send_or_wait().await?;
        self.none_refused(&subjects)
    }

    /// Whoever pressed "send" hears at once which review was refused.
    fn none_refused(&self, subjects: &[String]) -> Result<(), ReviewError> {
        let refused = self.load_outbox()?.drafts.into_iter().find_map(|item| {
            item.refused
                .filter(|_| subjects.contains(&item.draft.subject))
        });
        refused.map_or(Ok(()), |code| Err(ReviewError::Refused(code)))
    }

    /// Sends what waits. Offline, it stays and the plan engine tries again.
    async fn send_or_wait(&self) -> Result<(), ReviewError> {
        match self.send().await {
            Err(error) if error.offline() => {
                self.due.guard().send_later();
                (self.wake)();
                Ok(())
            }
            other => other,
        }
    }

    /// Deletions first: they go through for a suspended author too, and no
    /// refused draft may hold them back.
    async fn send(&self) -> Result<(), ReviewError> {
        let _one = self.sending.lock().await;
        if self.load_outbox()?.nothing_to_send() {
            return Ok(());
        }
        let pen = self.registered().await?.secret.pen()?;
        let outbox = self.load_outbox()?;
        for subject in &outbox.deletes {
            self.send_delete(&pen, subject).await?;
            self.change_outbox(|outbox| outbox.deletes.retain(|waiting| waiting != subject))?;
        }
        let sent = outbox.sendable();
        if sent.is_empty() {
            return Ok(());
        }
        let body = json!({ "reviews": sent });
        let answer = self
            .client
            .signed::<RemoteMine>(&pen, Method::POST, "/v1/reviews", Some(&body))
            .await;
        let mut mine = match answer {
            Ok(mine) => mine,
            Err(failure) => {
                let error = ReviewError::from(failure);
                // Only a request the service cannot read is the drafts' own
                // fault; after any other failure they still wait.
                if let ReviewError::Refused(code) = error {
                    self.settle_sent(&sent, |_| Some(code))?;
                }
                return Err(error);
            }
        };
        let refused = std::mem::take(&mut mine.refused);
        self.settle_sent(&sent, |subject| {
            let refusal = refused.iter().find(|item| item.subject == subject)?;
            Some(error::refusal(&refusal.code))
        })?;
        self.remember(mine);
        Ok(())
    }

    async fn send_delete(&self, pen: &SigningKey, subject: &str) -> Result<(), IdentityError> {
        let body = json!({ "subject": subject });
        let answer = self
            .client
            .signed(pen, Method::POST, "/v1/reviews/delete", Some(&body))
            .await;
        match answer {
            Ok(mine) => self.remember(mine),
            // Never sent, so nothing to take back.
            Err(Failure::Refused { code, .. }) if code == "not-found" => {}
            Err(failure) => return Err(failure.into()),
        }
        Ok(())
    }

    /// Takes what was sent out of the outbox, or notes why it was refused. A
    /// draft its author changed meanwhile still waits.
    fn settle_sent(
        &self,
        sent: &[Sending],
        refused: impl Fn(&str) -> Option<app_rules::error::ErrorCode>,
    ) -> Result<(), ReviewError> {
        self.change_outbox(|outbox| {
            let drafts = std::mem::take(&mut outbox.drafts).into_iter();
            outbox.drafts = drafts
                .filter_map(|item| {
                    if !sent.iter().any(|sent| sent.draft == item.draft) {
                        return Some(item);
                    }
                    let refused = refused(&item.draft.subject)?;
                    Some(Waiting { refused: Some(refused), ..item })
                })
                .collect();
        })
    }

    fn remember(&self, mine: RemoteMine) {
        self.state.guard().mine = Some(mine.reviews);
    }

    /// What this person last wrote about a subject, sent or not.
    fn own_draft(&self, subject: &str) -> Result<Option<ReviewDraft>, ReviewError> {
        let outbox = self.load_outbox()?;
        if outbox.deletes.iter().any(|deleted| deleted == subject) {
            return Ok(None);
        }
        let waiting = outbox.drafts.into_iter().map(|item| item.draft);
        let sent = self.state.guard().mine.clone().into_iter().flatten();
        Ok(waiting
            .chain(sent.map(|review| review.draft))
            .find(|draft| draft.subject == subject))
    }

    fn reviewed_subjects(&self) -> Vec<String> {
        let Ok(outbox) = self.load_outbox() else {
            return Vec::new();
        };
        let sent = self.state.guard().mine.clone().into_iter().flatten();
        sent.map(|review| review.draft.subject)
            .filter(|subject| !outbox.deletes.contains(subject))
            .chain(outbox.drafts.iter().map(|item| item.draft.subject.clone()))
            .collect()
    }

    async fn mine(&self) -> Result<MyReviews, ReviewError> {
        // A refused draft shows as refused below; it hides nothing else.
        if let Err(error) = self.send_or_wait().await {
            app_infra::diagnostics::report("course-reviews", &error);
        }
        let remote = self.fetch_mine().await;
        let (mut suspended_until, mut suspension_code, mut warning) = (None, None, None);
        let offline = match remote {
            Ok(mut mine) => {
                suspended_until = mine.suspended_until.take();
                suspension_code = mine.suspension_code.take();
                warning = mine.warning.take();
                self.remember(mine);
                false
            }
            Err(error) if error.offline() => true,
            Err(ReviewError::Identity(IdentityError::NotEnrolled)) => {
                return Ok(MyReviews {
                    needs_identity: true,
                    reviews: Vec::new(),
                    suspended_until,
                    suspension_code,
                    warning,
                    offline: false,
                })
            }
            Err(error) => return Err(error),
        };
        let outbox = self.load_outbox()?;
        let sent = self.state.guard().mine.clone().unwrap_or_default();
        let sent = sent.into_iter().filter(|review| {
            let subject = &review.draft.subject;
            !outbox.deletes.contains(subject)
                && !outbox
                    .drafts
                    .iter()
                    .any(|item| item.draft.subject == *subject)
        });
        let waiting = outbox.drafts.iter().cloned().map(|item| MyReview {
            draft: item.draft,
            title: String::new(),
            ai_tags: Vec::new(),
            removed_tags: Vec::new(),
            state: Some(match item.refused {
                Some(_) => ReviewState::Refused,
                None => ReviewState::Unsent,
            }),
            refused: item.refused,
            reason: None,
        });
        let file = self.file();
        let mut reviews: Vec<MyReview> = sent
            .map(|review| MyReview {
                draft: review.draft,
                title: String::new(),
                ai_tags: review.ai_tags,
                removed_tags: review.removed_tags,
                state: review.state,
                refused: None,
                reason: review.reason,
            })
            .chain(waiting)
            .collect();
        for review in &mut reviews {
            review.title = self.title(&review.draft.subject, None, file.as_deref())?;
        }
        Ok(MyReviews {
            needs_identity: false,
            reviews,
            suspended_until,
            suspension_code,
            warning,
            offline,
        })
    }

    fn form(
        &self,
        subject: Option<String>,
        course_id: Option<String>,
    ) -> Result<ReviewForm, ReviewError> {
        let (subject, opened) = self.subject_of(subject, course_id.as_deref())?;
        let (workspace, school) = self.courses()?;
        let index = self.store.subject_index()?;
        // Opened from the list, the class they took fills it in.
        let course = opened.or_else(|| taken_subject(&workspace, &school, &index, &subject));
        let earlier = self.own_draft(&subject)?;
        let class = course
            .as_ref()
            .map(|course| course.teachers.clone())
            .unwrap_or_default();
        let file = self.file();
        Ok(ReviewForm {
            title: self.title(&subject, course.as_ref(), file.as_deref())?,
            existing: earlier.is_some(),
            check: check(earlier.unwrap_or_else(|| ReviewDraft {
                subject: subject.clone(),
                year: course.as_ref().and_then(|course| course.year),
                teachers: Some(class.clone()).filter(|names| !names.is_empty()),
                ..ReviewDraft::default()
            })),
            own_score: course
                .as_ref()
                .and_then(|course| own_score(&workspace, &index, course)),
            teachers_narrow: !class.is_empty(),
            teacher_choices: if class.is_empty() {
                file.map(|file| file.teachers(&subject)).unwrap_or_default()
            } else {
                class
            },
            terms_accepted: self.load_outbox()?.terms_accepted,
            subject,
        })
    }

    /// Before the identity goes for good, deletes every review with a deletion
    /// or a change that never left this device: the version its author moved on
    /// from would stay public. The outbox keeps its drafts in case the identity
    /// stays after all.
    pub(crate) async fn take_back_unsent(&self) -> Result<(), IdentityError> {
        let _one = self.sending.lock().await;
        let outbox = self.load_outbox().map_err(|_| IdentityError::Storage)?;
        let drafts = subjects_of(outbox.drafts.iter().map(|item| &item.draft));
        let subjects: BTreeSet<String> = outbox.deletes.into_iter().chain(drafts).collect();
        if subjects.is_empty() {
            return Ok(());
        }
        let pen = self.identity.registered().await?.secret.pen()?;
        for subject in subjects {
            self.send_delete(&pen, &subject).await?;
        }
        Ok(())
    }

    /// The device has another identity now, or none.
    pub(crate) fn identity_changed(&self) {
        let mut state = self.state.guard();
        state.pass = None;
        state.mine = None;
        drop(state);
        *self.due.guard() = Due::now();
        (self.wake)();
    }

    /// The identity left this device: its waiting reviews and the files only
    /// members have go.
    pub(crate) fn forget_on_device(&self) -> Result<(), ReviewError> {
        let mut state = self.state.guard();
        *state = State {
            forgotten: state.forgotten + 1,
            ..State::default()
        };
        match std::fs::remove_dir_all(&self.folder) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(ReviewError::Storage),
            _ => Ok(()),
        }
    }
}

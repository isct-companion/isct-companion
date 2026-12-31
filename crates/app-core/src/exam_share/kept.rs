//! Subject answers kept on this device, in the account's folder, so signing out
//! erases them with its files. A list of courses then shows its past papers
//! at once, without asking the service for every course each time it opens.
//! They are kept as the service sent them: a change of content language only
//! presents them again.
use super::subjects::{ResolvedSubject, SubjectQuery};
use super::*;
use serde::Serialize;
use std::{collections::BTreeMap, path::Path};

const FILE: &str = "subjects.json";
/// How long an answer stands before the service is asked again.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// How long an older one still serves while the service cannot be reached.
const LIFETIME: Duration = Duration::from_secs(30 * 24 * 60 * 60);

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    read_at: SystemTime,
    answer: ResolvedSubject,
}

impl Kept {
    /// A clock set back makes an answer old rather than new for ever.
    fn younger_than(&self, age: Duration) -> bool {
        SystemTime::now()
            .duration_since(self.read_at)
            .is_ok_and(|elapsed| elapsed < age)
    }
}

type Shelf = BTreeMap<String, Kept>;

/// A file that is missing or cannot be read holds nothing: every answer in it
/// can be asked for again.
async fn read_shelf(folder: &Path) -> Shelf {
    let Ok(body) = tokio::fs::read(folder.join(FILE)).await else {
        return Shelf::new();
    };
    serde_json::from_slice(&body).unwrap_or_default()
}

/// The answer to `query`, unless it is older than `age`.
async fn find(folder: &Path, query: &SubjectQuery, age: Duration) -> Option<ResolvedSubject> {
    let kept = read_shelf(folder).await.remove(&query.key())?;
    kept.younger_than(age).then_some(kept.answer)
}

/// Keeps an answer under its question, and a subject under its own code too,
/// which is how its page is read again.
async fn keep(
    folder: &Path,
    query: &SubjectQuery,
    answer: &ResolvedSubject,
) -> Result<(), ExamError> {
    let mut shelf = read_shelf(folder).await;
    shelf.retain(|_, kept| kept.younger_than(LIFETIME));
    let own_code = answer.code().map(SubjectQuery::code_key);
    for key in std::iter::once(query.key()).chain(own_code) {
        let kept = Kept {
            read_at: SystemTime::now(),
            answer: answer.clone(),
        };
        shelf.insert(key, kept);
    }

    let body = serde_json::to_vec(&shelf).map_err(|_| ExamError::Storage)?;
    tokio::fs::create_dir_all(folder)
        .await
        .map_err(|_| ExamError::Storage)?;
    cache::write_atomically(&folder.join(FILE), &body).await
}

/// Forgets every answer, after the person changed what the service holds.
async fn forget(folder: &Path) -> Result<(), ExamError> {
    match tokio::fs::remove_file(folder.join(FILE)).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(ExamError::Storage),
        _ => Ok(()),
    }
}

impl ExamShare {
    /// What this device answers by itself. It needs neither the session gate,
    /// which a read of the account holds while the page opens, nor the network.
    pub(super) async fn kept_answer(
        &self,
        action: &ExamAction,
        store: &DataStore,
    ) -> Result<Option<ExamAnswer>, ExamError> {
        let Some(query) = SubjectQuery::of(action, store)? else {
            return Ok(None);
        };
        let age = match query.freshness {
            ExamFreshness::Kept => LIFETIME,
            ExamFreshness::Recent => MAX_AGE,
            ExamFreshness::Latest => return Ok(None),
        };
        let Some(uid) = self.publisher.connected_uid() else {
            return Ok(None);
        };
        let Some(answer) = find(&self.account_folder(&uid), &query, age).await else {
            return Ok(None);
        };
        answer
            .present(query.class_id, remote::content_language(store)?)
            .map(Some)
    }
}

impl Turn<'_> {
    /// Asks the service. While it cannot be reached, an older answer stands in
    /// unless the person asked for a new one.
    pub(super) async fn read_subject(
        &mut self,
        query: SubjectQuery,
        language: ContentLanguage,
    ) -> Result<ExamAnswer, ExamError> {
        let answer = match self.fetch_subject(&query).await {
            Ok(answer) => {
                if let Err(error) = keep(&self.account_folder()?, &query, &answer).await {
                    log::warn!("[exam-share] a subject was not kept: {error}");
                }
                answer
            }
            Err(error)
                if error.temporarily_unavailable() && query.freshness != ExamFreshness::Latest =>
            {
                let kept = find(&self.account_folder()?, &query, LIFETIME).await;
                kept.ok_or(error)?
            }
            Err(error) => return Err(error),
        };
        answer.present(query.class_id, language)
    }

    pub(super) async fn forget_subjects(&self) -> Result<(), ExamError> {
        forget(&self.account_folder()?).await
    }

    /// What this device keeps for the session's account.
    pub(super) fn account_folder(&self) -> Result<PathBuf, ExamError> {
        Ok(self.share.account_folder(&self.session.account()?.uid))
    }
}

#[cfg(test)]
#[path = "../tests/exam_share__kept.rs"]
mod tests;

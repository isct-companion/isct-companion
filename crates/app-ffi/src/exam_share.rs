//! Past exams on ScienceTokyoExam.
use crate::{
    json::{project, project_input},
    types::{ExamAction, ExamAnswer},
    SdkError, Session,
};

#[uniffi::export]
impl Session {
    /// One thing the person does on ScienceTokyoExam. Closing the session
    /// stops it.
    pub async fn exam_share(&self, action: ExamAction) -> Result<ExamAnswer, SdkError> {
        self.run(move |inner| async move {
            let cancel = inner.closed.child_token();
            let answer = inner.core.exam_share(project_input(action)?, cancel);
            project(answer.await?)
        })
        .await
    }
}

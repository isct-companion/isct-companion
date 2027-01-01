//! One claimed write, from the last checks before it is sent to the state a
//! read of the LMS leaves it in.
use super::*;
use app_local::store::ledger_store::Refresh;

/// What an LMS read is for; reads join only within one purpose and fence.
#[derive(Clone, Copy)]
pub(super) enum Purpose<'a> {
    Prepare,
    Preflight { operation: &'a str },
    Verify { operation: &'a str, check: u32 },
}

/// What the last checks before sending found.
enum Checked {
    /// The write may go out, under this permit of the account.
    Clear(Arc<WritePermit>),
    /// The LMS already holds it; this is the write that brought it there.
    AlreadyThere(Box<Operation>),
}

impl SubmissionService {
    /// One claimed write, from the preflight read to its settled or unknown
    /// end, under one account permit.
    pub(super) async fn run(
        &self,
        preparation: Preparation,
        mut operation: Operation,
    ) -> Result<SubmissionOperation, SubmissionError> {
        let permit = match self.check_before_sending(&preparation, &operation).await {
            Ok(Checked::Clear(permit)) => permit,
            // Nothing was sent for this write, so the ledger forgets it.
            Ok(Checked::AlreadyThere(receipt)) => {
                self.ledger.withdraw(&operation.id)?;
                return Ok(receipt.public());
            }
            Err(error) => {
                self.ledger.withdraw(&operation.id)?;
                return Err(error);
            }
        };

        let draft = match preparation.action {
            SubmissionAction::Save => {
                if !self.advance(&mut operation, OperationState::Uploading)? {
                    return Ok(self.known(&operation.id)?.public());
                }
                let files = self.snapshots.uploads(&preparation.files);
                match self.transport.upload(&self.grant, &permit, &files).await {
                    Ok(draft) => Some(draft),
                    // A draft area alone changes nothing on the submission.
                    Err(error) => return Ok(self.fail_upload(operation, &error)?.public()),
                }
            }
            SubmissionAction::Remove => None,
        };
        // The switch may have been turned off during a long upload.
        if let Err(error) = self.allowed() {
            operation.failure = Some(error.code());
            self.advance(&mut operation, OperationState::Failed)?;
            return Err(error);
        }

        // Stored before the request leaves: a crash after this point is
        // settled by reading, never by sending again.
        if !self.record_sending(&mut operation)? {
            return Ok(self.known(&operation.id)?.public());
        }
        let sent = self.send(&permit, preparation.assign_id, draft).await;
        drop(permit);
        if !self.record_answer(&mut operation, sent)? {
            return Ok(self.known(&operation.id)?.public());
        }

        // Read right away; a write is never sent again.
        Ok(self.verify(operation, 0).await?.public())
    }

    /// The account, the submission and the person's switch, looked at again
    /// just before the write goes out.
    async fn check_before_sending(
        &self,
        preparation: &Preparation,
        operation: &Operation,
    ) -> Result<Checked, SubmissionError> {
        let permit = Arc::new(self.transport.permit()?);
        if permit.generation() != preparation.account_generation {
            return Err(SubmissionError::IdentityChanged);
        }
        let purpose = Purpose::Preflight { operation: &operation.id };
        let remote = self
            .read(purpose, preparation.module, permit.clone(), false)
            .await?;
        let receipt = self.recheck(preparation, operation, &remote)?;
        self.allowed()?;
        Ok(match receipt {
            Some(receipt) => Checked::AlreadyThere(Box::new(receipt)),
            None => Checked::Clear(permit),
        })
    }

    /// Whether the LMS is still as the person confirmed it, against a fresh
    /// read. `Some` is a receipt: the LMS already holds this write.
    fn recheck(
        &self,
        preparation: &Preparation,
        operation: &Operation,
        remote: &RemoteSubmission,
    ) -> Result<Option<Operation>, SubmissionError> {
        if remote.identity != preparation.identity {
            return Err(SubmissionError::IdentityChanged);
        }
        if remote.assign_id != preparation.assign_id || remote.cmid != preparation.module.cmid {
            return Err(SubmissionError::RemoteConflict);
        }
        if let Some(receipt) = self.ledger.receipt(&operation.key, &remote.state)? {
            return Ok(Some(receipt));
        }
        // A new cut-off changes what the person confirmed they can undo.
        if remote.state != preparation.baseline
            || reversibility(preparation.action, &remote.rules) != preparation.reversibility
        {
            return Err(SubmissionError::RemoteConflict);
        }
        supported(&remote.rules)?;
        if preparation.action == SubmissionAction::Save {
            within_limits(&preparation.files, &remote.rules)?;
        }
        Ok(None)
    }

    /// A draft upload that failed: the submission was never touched.
    fn fail_upload(
        &self,
        mut operation: Operation,
        error: &TransportError,
    ) -> Result<Operation, SubmissionError> {
        operation.failure = Some(error.code());
        operation.detail = Some(error.to_string());
        if !self.advance(&mut operation, OperationState::Failed)? {
            return self.known(&operation.id);
        }
        Ok(operation)
    }

    /// Hands in the uploaded `draft`, or removes the submission without one.
    async fn send(
        &self,
        permit: &WritePermit,
        assign_id: u64,
        draft: Option<u64>,
    ) -> Result<(), TransportError> {
        let (transport, grant) = (&self.transport, &self.grant);
        match draft {
            Some(draft) => transport.save(grant, permit, assign_id, draft).await,
            None => transport.remove(grant, permit, assign_id).await,
        }
    }

    /// From here on the write may have reached the LMS.
    fn record_sending(&self, operation: &mut Operation) -> Result<bool, SubmissionError> {
        // A read of the assignment leased before this point never lands
        // over what the write leaves.
        operation.revision = match (operation.resource(), self.plan.engine()) {
            (Some((_, key)), Some(plan)) => plan.bump_resource(&key),
            _ => 0,
        };
        operation.sent = true;
        operation.sent_at = Some(self.now());
        self.advance(operation, OperationState::Saving)
    }

    fn record_answer(
        &self,
        operation: &mut Operation,
        answer: Result<(), TransportError>,
    ) -> Result<bool, SubmissionError> {
        let to = match answer {
            Ok(()) => {
                operation.answered = true;
                OperationState::Verifying
            }
            Err(TransportError::Uncertain(detail)) => {
                operation.detail = Some(detail);
                OperationState::OutcomeUnknown
            }
            // A refusal is read back too: what the LMS holds decides, and
            // the refusal names the failure while nothing changed.
            Err(error) => {
                operation.answered = true;
                operation.failure = Some(error.code());
                operation.detail = Some(error.to_string());
                OperationState::Verifying
            }
        };
        self.advance(operation, to)
    }

    /// Reads the LMS for a write that was answered or whose outcome is
    /// unknown, with the content of what it holds, and concludes it if the
    /// read can tell. A read that cannot leaves it unknown.
    pub(super) async fn verify(
        &self,
        mut operation: Operation,
        check: u32,
    ) -> Result<Operation, SubmissionError> {
        let verdict = match self.read_back(&operation, check).await {
            Ok(remote) => {
                let verdict = operation.verdict(&remote);
                if matches!(verdict, Verdict::Applied) {
                    operation.verified = Some(remote.state);
                }
                verdict
            }
            Err(error) => {
                operation.detail = Some(error.to_string());
                Verdict::Inconclusive
            }
        };

        let (to, failure) = match verdict {
            Verdict::Applied => (OperationState::Succeeded, None),
            Verdict::NotApplied(failure) => (OperationState::Failed, Some(failure)),
            Verdict::Inconclusive => (OperationState::OutcomeUnknown, operation.failure),
        };
        if to == operation.state {
            return Ok(operation);
        }
        operation.failure = failure;
        if !self.advance(&mut operation, to)? {
            return self.known(&operation.id);
        }
        if to == OperationState::Succeeded {
            self.ledger.release(&operation.preparation_id)?;
        }
        Ok(operation)
    }

    async fn read_back(
        &self,
        operation: &Operation,
        check: u32,
    ) -> Result<RemoteSubmission, TransportError> {
        let permit = Arc::new(self.transport.permit()?);
        let purpose = Purpose::Verify { operation: &operation.id, check };
        let with_content = operation.action == SubmissionAction::Save;
        self.read(purpose, operation.module, permit, with_content)
            .await
    }

    /// One LMS read through the `PlanEngine`: its holds and lanes, owned by
    /// the engine, and joined only with a read of the same purpose and
    /// fence.
    pub(super) async fn read(
        &self,
        purpose: Purpose<'_>,
        module: LmsModule,
        permit: Arc<WritePermit>,
        with_content: bool,
    ) -> Result<RemoteSubmission, TransportError> {
        let fence = match purpose {
            Purpose::Prepare => format!("prepare:{}", permit.generation()),
            Purpose::Preflight { operation } => format!("preflight:{operation}"),
            Purpose::Verify { operation, check } => format!("verify:{operation}:{check}"),
        };
        let transport = self.transport.clone();
        let Some(plan) = self.plan.engine() else {
            return Err(TransportError::NotSent("Core has stopped".into()));
        };
        let key = format!("submission:{}:{}:{fence}", module.cmid, module.course.unwrap_or(0));
        let mut remote = crate::assignments::submission_reads::read(&plan, key, move || {
            transport.read(permit, module, with_content)
        })
        .await?;
        remote.state.files.sort();
        if let Some(content) = &mut remote.content {
            content.sort();
        }
        Ok(remote)
    }

    /// Moves `operation` to `to` and stores it, only while the ledger still
    /// has it where it was. False when something else moved it first; the
    /// ledger's record then says where it is. A write that may have reached
    /// the LMS commits its settled state with the assignment to read again.
    pub(super) fn advance(
        &self,
        operation: &mut Operation,
        to: OperationState,
    ) -> Result<bool, SubmissionError> {
        let from = std::mem::replace(&mut operation.state, to);
        operation.updated_at = self.now();
        let changed = operation
            .resource()
            .filter(|_| to.settled() && operation.sent);
        let refresh = changed.map(|(lms_course_id, _)| Refresh {
            operation: operation.id.clone(),
            lms_course_id,
            revision: operation.revision,
        });
        let now = operation.updated_at;
        let moved = self
            .ledger
            .transition(operation, from, &self.owner, refresh, now)?;
        // A check (unknown) or a refresh (settled) is now due: the engine
        // looks at the deadlines again.
        if moved && (to == OperationState::OutcomeUnknown || to.settled()) {
            self.plan.duties_changed();
        }
        Ok(moved)
    }
}

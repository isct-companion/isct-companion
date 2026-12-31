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

impl SubmissionService {
    /// One LMS read through the `PlanEngine`: its holds and lanes, owned by
    /// the engine, and joined only with a read of the same purpose and
    /// fence.
    pub(super) async fn read(
        &self,
        purpose: Purpose<'_>,
        module: LmsModule,
        permit: Arc<WritePermit>,
        content: bool,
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
            transport.read(permit, module, content)
        })
        .await?;
        remote.state.files.sort();
        if let Some(content) = &mut remote.content {
            content.sort();
        }
        Ok(remote)
    }

    /// One claimed write, from the preflight read to its settled or unknown
    /// end, under one account permit.
    pub(super) async fn run(
        &self,
        preparation: Preparation,
        mut operation: Operation,
    ) -> Result<SubmissionOperation, SubmissionError> {
        let permit = match self.transport.permit() {
            Ok(permit) if permit.generation() == preparation.account_generation => Arc::new(permit),
            Ok(_) => {
                self.ledger.withdraw(&operation.id)?;
                return Err(SubmissionError::IdentityChanged);
            }
            Err(error) => {
                self.ledger.withdraw(&operation.id)?;
                return Err(error.into());
            }
        };
        let checked = match self
            .read(
                Purpose::Preflight { operation: &operation.id },
                preparation.module,
                permit.clone(),
                false,
            )
            .await
        {
            Ok(remote) => self
                .recheck(&preparation, &operation, &remote)
                .and_then(|receipt| self.allowed().map(|()| receipt)),
            Err(error) => Err(error.into()),
        };
        match checked {
            Ok(None) => {}
            Ok(Some(receipt)) => {
                self.ledger.withdraw(&operation.id)?;
                return Ok(receipt.public());
            }
            Err(error) => {
                self.ledger.withdraw(&operation.id)?;
                return Err(error);
            }
        }
        let draft = match preparation.action {
            SubmissionAction::Save => {
                if !self.advance(
                    &mut operation,
                    OperationState::Uploading,
                    OperationState::Prepared,
                )? {
                    return Ok(self.known(&operation.id)?.public());
                }
                let files = self.snapshots.uploads(&preparation.files);
                match self.transport.upload(&self.grant, &permit, &files).await {
                    Ok(draft) => Some(draft),
                    // A draft area alone changes nothing on the submission.
                    Err(error) => {
                        return self
                            .fail(operation, &error)
                            .map(|operation| operation.public())
                    }
                }
            }
            SubmissionAction::Remove => None,
        };
        // The switch may have been turned off during a long upload.
        if let Err(error) = self.allowed() {
            let from = operation.state;
            operation.failure = Some(error.code());
            self.advance(&mut operation, OperationState::Failed, from)?;
            return Err(error);
        }
        // A read of the assignment leased before this point never lands
        // over what the write leaves.
        operation.revision = match (operation.resource(), self.plan.engine()) {
            (Some((_, key)), Some(plan)) => plan.bump_resource(&key),
            _ => 0,
        };
        let from = operation.state;
        operation.sent = true;
        operation.sent_at = Some(self.now());
        // Stored before the request leaves: a crash after this point is
        // settled by reading, never by sending again.
        if !self.advance(&mut operation, OperationState::Saving, from)? {
            return Ok(self.known(&operation.id)?.public());
        }
        let sent = match draft {
            Some(draft) => {
                self.transport
                    .save(&self.grant, &permit, preparation.assign_id, draft)
                    .await
            }
            None => {
                self.transport
                    .remove(&self.grant, &permit, preparation.assign_id)
                    .await
            }
        };
        drop(permit);
        match sent {
            Ok(()) => operation.answered = true,
            Err(TransportError::Uncertain(detail)) => operation.detail = Some(detail),
            // A refusal is read back too: what the LMS holds decides, and
            // the refusal names the failure while nothing changed.
            Err(error) => {
                operation.answered = true;
                operation.failure = Some(error.code());
                operation.detail = Some(error.to_string());
            }
        }
        let to = if operation.answered {
            OperationState::Verifying
        } else {
            OperationState::OutcomeUnknown
        };
        if !self.advance(&mut operation, to, OperationState::Saving)? {
            return Ok(self.known(&operation.id)?.public());
        }
        // Read right away; a write is never sent again.
        Ok(self.verify(operation, 0).await?.public())
    }

    /// The last checks before sending, against a fresh read. `Some` is a
    /// receipt: the LMS already holds this write.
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

    /// Reads the LMS for a write that was answered or whose outcome is
    /// unknown, with the content of what it holds, and concludes it if the
    /// read can tell. A read that cannot leaves it unknown.
    pub(super) async fn verify(
        &self,
        mut operation: Operation,
        check: u32,
    ) -> Result<Operation, SubmissionError> {
        let read = match self.transport.permit() {
            Ok(permit) => {
                self.read(
                    Purpose::Verify { operation: &operation.id, check },
                    operation.module,
                    Arc::new(permit),
                    operation.action == SubmissionAction::Save,
                )
                .await
            }
            Err(error) => Err(error),
        };
        let verdict = match read {
            Ok(remote) => {
                let verdict = operation.verdict(&remote);
                if matches!(verdict, Verdict::Applied) {
                    operation.verified = Some(remote.state.clone());
                }
                verdict
            }
            Err(error) => {
                operation.detail = Some(error.to_string());
                Verdict::Inconclusive
            }
        };
        let from = operation.state;
        let (to, failure) = match verdict {
            Verdict::Applied => (OperationState::Succeeded, None),
            Verdict::NotApplied(failure) => (OperationState::Failed, Some(failure)),
            Verdict::Inconclusive => (OperationState::OutcomeUnknown, operation.failure),
        };
        if to == from {
            return Ok(operation);
        }
        operation.failure = failure;
        if !self.advance(&mut operation, to, from)? {
            return self.known(&operation.id);
        }
        if to == OperationState::Succeeded {
            self.ledger.release(&operation.preparation_id)?;
        }
        Ok(operation)
    }

    /// A draft upload that failed: the submission was never touched.
    fn fail(
        &self,
        mut operation: Operation,
        error: &TransportError,
    ) -> Result<Operation, SubmissionError> {
        let from = operation.state;
        operation.failure = Some(error.code());
        operation.detail = Some(error.to_string());
        if !self.advance(&mut operation, OperationState::Failed, from)? {
            return self.known(&operation.id);
        }
        Ok(operation)
    }

    /// Moves `operation` to `to` and stores it, only while the ledger still
    /// has it at `from`. A write that may have reached the LMS commits its
    /// settled state with the assignment to read again.
    pub(super) fn advance(
        &self,
        operation: &mut Operation,
        to: OperationState,
        from: OperationState,
    ) -> Result<bool, SubmissionError> {
        operation.state = to;
        operation.updated_at = self.now();
        let refresh = (to.settled() && operation.sent)
            .then(|| operation.resource())
            .flatten()
            .map(|(lms_course_id, _)| Refresh {
                operation: operation.id.clone(),
                lms_course_id,
                revision: operation.revision,
            });
        let moved =
            self.ledger
                .transition(operation, from, &self.owner, refresh, operation.updated_at)?;
        // A check (unknown) or a refresh (settled) is now due: the engine
        // looks at the deadlines again.
        if moved && (to == OperationState::OutcomeUnknown || to.settled()) {
            self.plan.duties_changed();
        }
        Ok(moved)
    }
}

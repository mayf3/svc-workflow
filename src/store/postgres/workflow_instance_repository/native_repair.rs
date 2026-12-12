//! CTR-M504B-005..007. The outer operation owns the only transaction.
//! On *any* error roll back to before acquire (or abort the transaction).
//! Only a newly acquired pair can produce effects. An existing receipt
//! belongs to its original command, never to a new succession.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::application::workflow_instance::idempotency::{
    compute_cancel_request_hash, compute_request_hash,
};
use crate::domain::ids::WorkflowInstanceId;
use crate::domain::workflow_instance::{
    commands::{CancelWorkflowInstanceCommand, CreateWorkflowInstanceCommand},
    errors::{
        CancelWorkflowInstanceError as CancelError, CreateWorkflowInstanceError as CreateError,
    },
    events::{COMMAND_TYPE_CANCEL_WORKFLOW_INSTANCE, COMMAND_TYPE_CREATE_INSTANCE},
};
use crate::store::postgres::admission_gate::AdmissionGate;

use super::{
    cancel_transaction::{self, AcquireResult},
    command_receipt::{self, ReceiptReplayResult},
    create_transaction, owner_obligation,
};

mod proof;
mod settlement;
pub(crate) use settlement::settled;

pub(crate) struct Plan {
    pub create: CreateWorkflowInstanceCommand,
    pub cancel: Option<Predecessor>,
}

pub(crate) struct Predecessor {
    pub instance_id: Uuid,
    pub visit_id: Uuid,
    pub definition_version_id: Uuid,
    pub workflow_state_version: i32,
    pub reason: String,
    pub key: String,
}

#[must_use]
pub(crate) struct Owned {
    plan: Plan,
    xid: String,
    create_id: Uuid,
    cancel_id: Option<Uuid>,
}

#[derive(Debug)]
pub(crate) struct Applied {
    pub instance_id: Uuid,
    pub visit_id: Uuid,
    pub create_command_id: Uuid,
    pub cancel_command_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Conflict,
    Replay,
    Processing,
    Rejected,
    Forbidden,
    Unavailable,
}

impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}

impl From<CreateError> for Error {
    fn from(err: CreateError) -> Self {
        use CreateError::*;
        match err {
            PrincipalNotFound
            | PrincipalDisabled
            | DomainMembershipRequired
            | NotDomainOwner
            | CrossDomainViolation => Self::Forbidden,
            DomainNotFound
            | DomainDisabled
            | DefinitionVersionNotFound
            | VersionNotPublished
            | ContextValidationFailed(_)
            | SizeLimitExceeded(_)
            | AssigneeResolutionFailed(_) => Self::Rejected,
            AdmissionFailed(e) if e.sanitized_status() == 422 => Self::Rejected,
            DuplicateActiveExternalReference | IdempotencyConflict { .. } => Self::Conflict,
            CommandStillProcessing => Self::Processing,
            AdmissionFailed(_)
            | CommitOutcomeUnknown { .. }
            | InternalConsistency(_)
            | StorageError(_) => Self::Unavailable,
        }
    }
}

impl From<CancelError> for Error {
    fn from(err: CancelError) -> Self {
        use CancelError::*;
        match err {
            PrincipalNotFound | PrincipalDisabled | NotDomainOwner => Self::Forbidden,
            InstanceNotFound
            | CurrentVisitNotFound
            | SourceNodeTerminal
            | AlreadyCancelled
            | InstanceArchived
            | WorkflowStateVersionConflict { .. }
            | IdempotencyConflict { .. } => Self::Conflict,
            InvalidReason(_) => Self::Rejected,
            CommandStillProcessing => Self::Processing,
            InternalConsistency(_) | StorageError(_) => Self::Unavailable,
        }
    }
}

fn valid_key(key: &str) -> bool {
    (1..=128).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic())
}

impl Plan {
    /// Stable native hashes, in CREATE, CANCEL order. The surrounding
    /// ticket also binds the keys, predecessor coordinates and authority.
    pub(crate) fn hashes(&self) -> Result<(String, Option<String>), Error> {
        let c = &self.create;
        if c.command_schema_version != "v1"
            || !valid_key(&c.idempotency_key)
            || !c
                .external_reference
                .as_deref()
                .is_some_and(|r| !r.trim().is_empty() && r.chars().count() <= 512)
        {
            return Err(Error::Rejected);
        }
        let create_hash = compute_request_hash(
            &c.command_schema_version,
            &c.idempotency_key,
            &c.principal_id,
            &c.domain_id,
            &c.execution_class,
            &c.definition_version_id,
            &c.context_payload,
            &c.metadata,
            &c.external_reference,
            &c.external_url,
        )?;
        let cancel_hash = if let Some(p) = &self.cancel {
            if p.key == c.idempotency_key {
                return Err(Error::Conflict);
            }
            if !valid_key(&p.key) || !(1..i32::MAX).contains(&p.workflow_state_version) {
                return Err(Error::Rejected);
            }
            Some(compute_cancel_request_hash(
                "v1",
                &c.principal_id,
                &WorkflowInstanceId::from_uuid(p.instance_id),
                &p.reason,
            )?)
        } else {
            None
        };
        Ok((create_hash, cancel_hash))
    }

    /// Caller has not yet taken the outer key, domain, root, K or ticket.
    /// Both native identities use the same authenticated principal, so only
    /// the UTF-8 key bytes can break the ordering tie.
    pub(crate) async fn acquire(self, tx: &mut Transaction<'_, Postgres>) -> Result<Owned, Error> {
        let (create_hash, cancel_hash) = self.hashes()?;
        let actor = self.create.principal_id.into_uuid();
        sqlx::query("SELECT pg_advisory_xact_lock_shared(51303, 1)")
            .execute(&mut **tx)
            .await?;
        let xid = sqlx::query_scalar(
            "SELECT pg_current_xact_id()::text FROM principals WHERE principal_id=$1",
        )
        .bind(actor)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::Forbidden)?;
        let create_key = &self.create.idempotency_key;
        let (create_id, cancel_id) = match (&self.cancel, cancel_hash) {
            (Some(p), Some(hash)) if p.key.as_bytes() < create_key.as_bytes() => {
                let cancel = acquire_cancel(tx, actor, &p.key, &hash).await?;
                (
                    acquire_create(tx, actor, create_key, &create_hash).await?,
                    Some(cancel),
                )
            }
            (Some(p), Some(hash)) => {
                let create = acquire_create(tx, actor, create_key, &create_hash).await?;
                (
                    create,
                    Some(acquire_cancel(tx, actor, &p.key, &hash).await?),
                )
            }
            (None, None) => (
                acquire_create(tx, actor, create_key, &create_hash).await?,
                None,
            ),
            _ => return Err(Error::Unavailable),
        };
        Ok(Owned {
            plan: self,
            xid,
            create_id,
            cancel_id,
        })
    }
}

async fn acquire_cancel(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    key: &str,
    hash: &str,
) -> Result<Uuid, Error> {
    match cancel_transaction::acquire_receipt(
        tx,
        actor,
        key,
        COMMAND_TYPE_CANCEL_WORKFLOW_INSTANCE,
        hash,
    )
    .await?
    {
        AcquireResult::Owned(id) => Ok(id),
        AcquireResult::Conflict { .. } => Err(Error::Conflict),
        AcquireResult::Replay { .. } => Err(Error::Replay),
        AcquireResult::Processing { .. } => Err(Error::Processing),
    }
}

async fn acquire_create(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    key: &str,
    hash: &str,
) -> Result<Uuid, Error> {
    if let Some(id) = command_receipt::try_insert_receipt(
        tx,
        Uuid::new_v4(),
        actor,
        key,
        COMMAND_TYPE_CREATE_INSTANCE,
        hash,
    )
    .await?
    {
        return Ok(id);
    }
    match command_receipt::replay_existing_receipt(tx, actor, key, hash).await? {
        ReceiptReplayResult::CompletedConflict { .. } => Err(Error::Conflict),
        ReceiptReplayResult::CompletedMatch { .. } => Err(Error::Replay),
        ReceiptReplayResult::StillProcessing => Err(Error::Processing),
    }
}

impl Owned {
    pub(crate) fn create_command_id(&self) -> Uuid {
        self.create_id
    }
    pub(crate) fn cancel_command_id(&self) -> Option<Uuid> {
        self.cancel_id
    }

    /// Enter only after the domain, root, K and ticket have been locked and
    /// revalidated. Commit (including the final admission deadline) stays
    /// with the caller so settlement, history and audit remain atomic.
    pub(crate) async fn apply(
        self,
        tx: &mut Transaction<'_, Postgres>,
        admission: AdmissionGate<'_>,
    ) -> Result<Applied, Error> {
        admission
            .check_commit_budget()
            .map_err(CreateError::AdmissionFailed)?;
        admission.bind_statement_deadline(tx).await?;
        self.verify_receipts(tx, None).await?;
        let c = &self.plan.create;
        let cancelled = if let (Some(p), Some(command_id)) = (&self.plan.cancel, self.cancel_id) {
            p.lock_current(tx, c).await?;
            let cmd = CancelWorkflowInstanceCommand {
                principal_id: c.principal_id,
                idempotency_key: p.key.clone(),
                command_schema_version: "v1".into(),
                workflow_instance_id: WorkflowInstanceId::from_uuid(p.instance_id),
                // Native contract. The extra version precondition was
                // checked under the instance lock above.
                expected_workflow_state_version: 0,
                reason: p.reason.clone(),
            };
            Some(cancel_transaction::cancel_on_tx(tx, &cmd, command_id).await?)
        } else {
            None
        };
        let created = create_transaction::create_on_tx(tx, admission, c, self.create_id).await?;
        create_transaction::complete_created(tx, self.create_id, &created).await?;
        self.verify_receipts(tx, Some((&created, cancelled.as_ref())))
            .await?;
        self.verify_facts(tx, &created, cancelled.as_ref()).await?;
        admission
            .check_commit_budget()
            .map_err(CreateError::AdmissionFailed)?;
        Ok(Applied {
            instance_id: created.workflow_instance_id,
            visit_id: created.current_node_visit_id,
            create_command_id: self.create_id,
            cancel_command_id: self.cancel_id,
        })
    }
}

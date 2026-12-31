//! Optional synthetic profile. Same private PG cluster, native handler, WTI
//! ledger and readers. Only the inherited control channel may pin the single
//! creation, before HTTP. No previously started process can be resumed here.
use super::*;
use crate::application::definition::{commands::PublishVersion, DefinitionService};
use crate::application::trace_admission::{
    decide, Authority, Decision, Ingress, NativeBinding, Pin, Policy, Reservation, Target,
    VerifiedCreate,
};
use crate::domain::ids::{DefinitionVersionId, DomainId, PrincipalId};
use crate::store::postgres::{
    admission_gate::AdmissionGate, definition_repository::PgDefinitionRepository,
};
use chrono::{DateTime, Utc};

pub(super) const NODES: [&str; 5] = ["discover", "locate", "annotate", "transfer", "verify"];
const ROLES: [&str; 5] = [
    "assignee",
    "assignee2",
    "assignee3",
    "assignee4",
    "assignee5",
];
const CREATE: &str = "POST /internal/v1/workflow-instances";

#[derive(Clone, Copy, Default, PartialEq, Deserialize)]
pub(super) enum Fixture {
    #[default]
    Original,
    SerialFive,
    AuthorReview,
}

impl Boot {
    pub(super) fn serial(&self) -> bool {
        matches!(self.fixture, Fixture::SerialFive | Fixture::AuthorReview)
    }
    pub(super) fn assignees(&self) -> &'static [&'static str] {
        match self.fixture {
            Fixture::SerialFive => &ROLES,
            Fixture::AuthorReview => &ROLES[..2],
            Fixture::Original if self.clients.contains_key("assignee2") => &ROLES[..2],
            Fixture::Original => &ROLES[..1],
        }
    }

    // Two authenticated clients, five assignments. The same author can
    // legitimately own many Visits. These slots must never mint extra roles.
    pub(super) fn task_owners(&self) -> &'static [&'static str] {
        if self.fixture == Fixture::AuthorReview {
            &["assignee", "assignee", "assignee", "assignee", "assignee2"]
        } else {
            self.assignees()
        }
    }

    pub(super) fn task_metadata(&self, key: &str) -> Option<Value> {
        (self.fixture == Fixture::AuthorReview && key == "verify")
            .then(|| json!({"sod_must_differ_from":"submitter_principal_id"}))
    }
}

pub(super) async fn branches(
    tx: &mut Transaction<'_, Postgres>,
    version: Uuid,
    nodes: &[Uuid],
    transitions: &mut Vec<Uuid>,
) -> Result<()> {
    ensure!(nodes.len() == 6 && transitions.len() == 5);
    let stopped = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_node_definitions(node_id,definition_version_id,node_key,display_name,order_index,node_type)
        VALUES($1,$2,'stopped','Stopped',6,'TERMINAL')")
        .bind(stopped).bind(version).execute(&mut **tx).await?;
    let edges = std::iter::once((nodes[4], nodes[0], "RETURN", "review-again".to_owned()))
        .chain((0..5).map(|i| (nodes[i], stopped, "TERMINATE", format!("stop-{}", i + 1))));
    for (from, to, effect, key) in edges {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO workflow_transition_definitions(transition_id,definition_version_id,transition_key,display_name,source_node_id,target_node_id,transition_effect)
            VALUES($1,$2,$3,$3,$4,$5,$6::text::transition_effect)")
            .bind(id).bind(version).bind(key).bind(from).bind(to).bind(effect).execute(&mut **tx).await?;
        transitions.push(id);
    }
    Ok(())
}

pub(super) async fn publish(
    pool: &PgPool,
    cfg: &Boot,
    version: Uuid,
    admission: &crate::auth::admission::AdmissionClient,
) -> Result<String> {
    let service = DefinitionService::new(PgDefinitionRepository::new(pool.clone()));
    let published = service
        .publish_version(
            PublishVersion {
                actor_principal_id: cfg.clients["source"].principal_id,
                definition_version_id: version,
                expected_revision: None,
            },
            AdmissionGate::new(Some(admission)),
        )
        .await?;
    let value = published.definition_digest.context("definition digest")?;
    ensure!(crate::domain::definition::owner_obligation::valid_digest(
        &value
    ));
    Ok(value)
}

// Only the inherited ready message may disclose this synthetic publication
// coordinate. It is not a WTI object or a caller-supplied profile selector.
pub(super) async fn published_key(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    version: Uuid,
    digest: &str,
) -> Result<String> {
    let key: String = sqlx::query_scalar(
        "SELECT d.definition_key FROM workflow_definitions d
         JOIN workflow_definition_versions v USING(workflow_definition_id)
         WHERE d.domain_id=$1 AND v.definition_version_id=$2 AND v.definition_digest=$3
           AND v.version_status='PUBLISHED' AND v.version_number=1",
    )
    .bind(domain)
    .bind(version)
    .bind(digest)
    .fetch_one(&mut **tx)
    .await?;
    ensure!(!key.is_empty());
    Ok(key)
}

pub(super) struct Approval {
    launch: Uuid,
    operation: String,
    definition: String,
    input: String,
    packet: String,
    binding: String,
    expires: i64,
}

impl Approval {
    fn parse(c: &Value, definition: &str, at: i64, until: i64) -> Result<Self> {
        fields(c, "op launchId operationId expiresAt definitionDigest inputDigest handoffDigest bindingDigest")?;
        let expires = number(&c["expiresAt"])?;
        ensure!(c["op"] == "pin" && at < expires && expires <= until && expires - at <= 60_000);
        ensure!(digest(&c["definitionDigest"])? == definition);
        Ok(Self {
            launch: uuid(text(&c["launchId"])?)?,
            operation: uuid(text(&c["operationId"])?)?.to_string(),
            definition: definition.to_owned(),
            input: digest(&c["inputDigest"])?.to_owned(),
            packet: digest(&c["handoffDigest"])?.to_owned(),
            binding: digest(&c["bindingDigest"])?.to_owned(),
            expires,
        })
    }
}

fn time(ms: i64) -> Result<DateTime<Utc>> {
    DateTime::from_timestamp_millis(ms).context("time")
}

impl Service {
    pub(super) fn pin_creation(&self, c: &Value) -> Result<()> {
        ensure!(self.cfg.serial());
        let definition = self.db.definition_digest.as_deref().context("definition")?;
        self.pin
            .set(Approval::parse(c, definition, now(), self.expiry)?)
            .map_err(|_| anyhow!("CONFLICT"))
    }

    // Called after signature and native JWT authentication, under the policy
    // row lock. None of the FD3 commitments are supplied by the HTTP caller.
    pub(super) async fn authorize_create(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        call: &ipc::Call,
        packet: &Value,
        binding: &str,
        token_until: i64,
    ) -> Result<bool> {
        let approved = self.pin.get().context("not pinned")?;
        let actor = &self.cfg.clients["creator"];
        let principal = PrincipalId(actor.principal_id);
        let signed = encode(packet)?;
        let b = &packet["body"];
        ensure!(
            b["attemptOrdinal"] == "1"
                && b["rootSet"] == json!([])
                && b["parentEventIds"] == json!([])
        );
        let observed = NativeBinding::capture(
            principal,
            &actor.client_id,
            &signed,
            &call.body,
            call.header("idempotency-key")?,
            call.header("content-type")?,
        )
        .context("binding")?;
        let expected = NativeBinding::isolated_commitment(
            principal,
            &actor.client_id,
            &approved.packet,
            &approved.input,
            &approved.binding,
        )
        .context("approval")?;
        let target = Target {
            deployment: &self.cfg.run_id,
            tenant: &self.cfg.tenant_id,
            environment: &self.cfg.environment_id,
            domain: DomainId(self.db.domain),
            version_id: DefinitionVersionId(self.db.version),
            key: "isolated-wti",
            version: 1,
            digest: Some(&approved.definition),
        };
        ensure!(Some(target.key) == self.db.definition_key.as_deref());
        let pin = Pin {
            approved: expected,
            target,
            policy_epoch: 1,
            writer_epoch: 1,
            writer: "wti_business",
            sender: "core",
            recipient: "svc",
            purpose: &self.cfg.purpose,
            intent: &approved.operation,
            launch: approved.launch,
            input_digest: &approved.input,
            deadline: time(approved.expires)?,
        };
        let route = call.route();
        let proof = VerifiedCreate {
            observed,
            route: &route,
            input: &call.body,
            signed_envelope: &signed,
            valid_from: time(number(&b["issuedAt"])?)?,
            valid_until: time(number(&b["expiresAt"])?)?,
            binding: Pin {
                approved: observed,
                launch: uuid(text(&b["launchId"])?)?,
                intent: text(&b["operationId"])?,
                input_digest: digest(&b["inputDigest"])?,
                deadline: time(number(&b["expiresAt"])?)?,
                ..pin
            },
        };
        let (definition, occupied):(String,bool)=sqlx::query_as(
            "SELECT v.definition_digest, EXISTS(SELECT FROM wti.entry WHERE route=$1)
             FROM wti.policy p JOIN workflow_definition_versions v ON v.definition_version_id=p.version_id
             WHERE p.domain_id=$2 AND p.version_id=$3 AND p.policy_version=1 AND p.rule_version=1
             AND NOT p.closed AND NOT p.fenced AND NOT p.stopped AND p.revoked_at IS NULL
             AND p.valid_from<=$4 AND p.valid_until=$5 AND v.version_number=1 AND v.version_status='PUBLISHED'")
            .bind(CREATE).bind(self.db.domain).bind(self.db.version).bind(now()).bind(self.expiry)
            .fetch_one(&mut **tx).await?;
        let reservation = if occupied {
            // A prior unresolved or mismatched slot cannot be reused. Compare
            // the retained raw input and identity before native replay audit.
            let data: Vec<u8> = sqlx::query_scalar(
                "SELECT p.encrypted FROM wti.entry e JOIN wti.payload p USING(launch)
                WHERE e.route=$1 AND e.launch=$2 AND e.actor=$3 AND e.binding_hash=$4",
            )
            .bind(CREATE)
            .bind(approved.launch)
            .bind(actor.principal_id)
            .bind(&approved.binding)
            .fetch_one(&mut **tx)
            .await?;
            let held = canonical(
                &self
                    .vault
                    .unlock(&format!("entry:{}", approved.launch), data)?,
            )?;
            ensure!(
                held["packet"] == *packet && un64(text(&held["body"])?)? == call.body,
                "CONFLICT"
            );
            Reservation::Occupied(&proof)
        } else {
            Reservation::Clear
        };
        let at = now();
        ensure!(at < token_until && binding == approved.binding, "CONFLICT");
        let actual = Target {
            digest: Some(&definition),
            ..target
        };
        let result = decide(
            Policy::Single(&pin),
            Some(actual),
            Ingress::Verified(&proof),
            Authority::Current(&pin),
            reservation,
            time(at)?,
        );
        ensure!(
            matches!(
                (occupied, result),
                (false, Decision::RequireReservation) | (true, Decision::ReconcileOnly)
            ),
            "CONFLICT"
        );
        Ok(occupied)
    }

    pub(super) async fn verify_pin(&self, tx: &mut Transaction<'_, Postgres>) -> Result<()> {
        let a = self.pin.get().context("approval")?;
        let key = published_key(tx, self.db.domain, self.db.version, &a.definition).await?;
        ensure!(Some(key.as_str()) == self.db.definition_key.as_deref());
        let valid: bool = sqlx::query_scalar(
            "SELECT count(*)=1 AND bool_and(e.actor=$1 AND e.launch=$2 AND e.handoff_hash=$3
            AND e.input_hash=$4 AND e.binding_hash=$5 AND c.launch IS NOT NULL)
            FROM wti.entry e LEFT JOIN wti.consumption c USING(launch) WHERE e.route=$6",
        )
        .bind(self.cfg.clients["creator"].principal_id)
        .bind(a.launch)
        .bind(&a.packet)
        .bind(&a.input)
        .bind(&a.binding)
        .bind(CREATE)
        .fetch_one(&mut **tx)
        .await?;
        ensure!(valid, "CONFLICT");
        Ok(())
    }
}

#[cfg(test)]
#[path = "serial_tests.rs"]
mod tests;

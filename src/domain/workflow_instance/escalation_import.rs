//! CTR-OF-003: closed-set offline verification input for
//! `m5-import-escalation-source`.
//!
//! This module is pure: it never reads files, descriptors, HTTP or SQL. It
//! parses and validates the two closed JSON documents — the inherited
//! protected approval and the independent original observation document —
//! and binds them together (authority reference and `rawDigest`). The job
//! entrypoint supplies the bytes; the store supplies the real database R.

use std::fmt;

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::domain::definition::digest::{compute_json_digest, compute_sha256};

/// Each protected input (approval or original document) is at most 64 KiB.
pub const MAX_IMPORT_INPUT_BYTES: usize = 65_536;
/// The protected job policy purpose fixed before any invocation.
pub const IMPORT_JOB_PURPOSE: &str = "OWNER_FOLLOWUP_ESCALATION_SOURCE_IMPORT_V1";

const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EscalationImportError {
    InvalidInput(String),
    JobPolicyMismatch(String),
    IdentityMismatch(String),
    IdConflict(String),
    LocatorOccupied(String),
    ProofReused(String),
    CaseNotEligible(String),
    RoutingNotApplicable(String),
    EvidenceMismatch(String),
    WindowInvalid(String),
    NotFound(String),
    InternalConsistency(String),
    StorageError(String),
}

impl EscalationImportError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "invalid_import_input",
            Self::JobPolicyMismatch(_) => "import_job_policy_mismatch",
            Self::IdentityMismatch(_) => "import_identity_mismatch",
            Self::IdConflict(_) => "import_id_conflict",
            Self::LocatorOccupied(_) => "import_locator_occupied",
            Self::ProofReused(_) => "import_proof_reused",
            Self::CaseNotEligible(_) => "import_case_not_eligible",
            Self::RoutingNotApplicable(_) => "import_routing_not_applicable",
            Self::EvidenceMismatch(_) => "import_evidence_mismatch",
            Self::WindowInvalid(_) => "import_window_invalid",
            Self::NotFound(_) => "import_not_found",
            Self::InternalConsistency(_) => "import_internal_consistency",
            Self::StorageError(_) => "import_storage_error",
        }
    }
}

impl fmt::Display for EscalationImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code())?;
        let detail = match self {
            Self::InvalidInput(detail)
            | Self::JobPolicyMismatch(detail)
            | Self::IdentityMismatch(detail)
            | Self::IdConflict(detail)
            | Self::LocatorOccupied(detail)
            | Self::ProofReused(detail)
            | Self::CaseNotEligible(detail)
            | Self::RoutingNotApplicable(detail)
            | Self::EvidenceMismatch(detail)
            | Self::WindowInvalid(detail)
            | Self::NotFound(detail)
            | Self::InternalConsistency(detail)
            | Self::StorageError(detail) => detail,
        };
        if !detail.is_empty() {
            write!(f, ": {detail}")?;
        }
        Ok(())
    }
}

impl std::error::Error for EscalationImportError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ImportDisposition {
    Published,
    Revoked,
}

impl ImportDisposition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Published => "PUBLISHED",
            Self::Revoked => "REVOKED",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "PUBLISHED" => Some(Self::Published),
            "REVOKED" => Some(Self::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReceipt {
    pub authority_ref: Uuid,
    pub domain_id: Uuid,
    pub source_version: i64,
    pub approval_digest: String,
    pub original_digest: String,
    pub disposition: ImportDisposition,
    pub disposition_at: DateTime<Utc>,
    pub revoked: bool,
    pub expired: bool,
    pub replayed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObservationKind {
    Acceptance,
    AttemptResult,
    NonCoverage,
    Necessity,
}

impl ObservationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Acceptance => "ACCEPTANCE",
            Self::AttemptResult => "ATTEMPT_RESULT",
            Self::NonCoverage => "NON_COVERAGE",
            Self::Necessity => "NECESSITY",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "ACCEPTANCE" => Some(Self::Acceptance),
            "ATTEMPT_RESULT" => Some(Self::AttemptResult),
            "NON_COVERAGE" => Some(Self::NonCoverage),
            "NECESSITY" => Some(Self::Necessity),
            _ => None,
        }
    }

    fn required_operation(self) -> ObservationOperation {
        match self {
            Self::Acceptance => ObservationOperation::VerifyOriginalGoal,
            Self::AttemptResult => ObservationOperation::EvaluateOptions,
            Self::NonCoverage => ObservationOperation::CheckPriorDecisions,
            Self::Necessity => ObservationOperation::CheckHumanRequirement,
        }
    }

    fn accepts_outcome(self, outcome: ObservationOutcome) -> bool {
        match self {
            Self::Acceptance => matches!(outcome, ObservationOutcome::GoalConfirmed),
            Self::AttemptResult => matches!(outcome, ObservationOutcome::NoDelegableOption),
            Self::NonCoverage => matches!(outcome, ObservationOutcome::NoApplicableDecision),
            Self::Necessity => matches!(
                outcome,
                ObservationOutcome::NewPermission
                    | ObservationOutcome::NewChoice
                    | ObservationOutcome::PersonalFact
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservationOperation {
    VerifyOriginalGoal,
    EvaluateOptions,
    CheckPriorDecisions,
    CheckHumanRequirement,
}

impl ObservationOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VerifyOriginalGoal => "VERIFY_ORIGINAL_GOAL",
            Self::EvaluateOptions => "EVALUATE_OPTIONS",
            Self::CheckPriorDecisions => "CHECK_PRIOR_DECISIONS",
            Self::CheckHumanRequirement => "CHECK_HUMAN_REQUIREMENT",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "VERIFY_ORIGINAL_GOAL" => Some(Self::VerifyOriginalGoal),
            "EVALUATE_OPTIONS" => Some(Self::EvaluateOptions),
            "CHECK_PRIOR_DECISIONS" => Some(Self::CheckPriorDecisions),
            "CHECK_HUMAN_REQUIREMENT" => Some(Self::CheckHumanRequirement),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservationOutcome {
    GoalConfirmed,
    NoDelegableOption,
    NoApplicableDecision,
    NewPermission,
    NewChoice,
    PersonalFact,
}

impl ObservationOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GoalConfirmed => "GOAL_CONFIRMED",
            Self::NoDelegableOption => "NO_DELEGABLE_OPTION",
            Self::NoApplicableDecision => "NO_APPLICABLE_DECISION",
            Self::NewPermission => "NEW_PERMISSION",
            Self::NewChoice => "NEW_CHOICE",
            Self::PersonalFact => "PERSONAL_FACT",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "GOAL_CONFIRMED" => Some(Self::GoalConfirmed),
            "NO_DELEGABLE_OPTION" => Some(Self::NoDelegableOption),
            "NO_APPLICABLE_DECISION" => Some(Self::NoApplicableDecision),
            "NEW_PERMISSION" => Some(Self::NewPermission),
            "NEW_CHOICE" => Some(Self::NewChoice),
            "PERSONAL_FACT" => Some(Self::PersonalFact),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub proof_ref: Uuid,
    pub kind: ObservationKind,
    pub subject_digest: String,
    pub operation: ObservationOperation,
    pub outcome: ObservationOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Original {
    pub authority_ref: Uuid,
    pub acceptance: Observation,
    pub attempt_result: Observation,
    pub non_coverage: Observation,
    pub necessity: Observation,
}

impl Original {
    pub fn observations(&self) -> [&Observation; 4] {
        [
            &self.acceptance,
            &self.attempt_result,
            &self.non_coverage,
            &self.necessity,
        ]
    }

    /// The source need written for NECESSITY (one of NEW_PERMISSION,
    /// NEW_CHOICE, PERSONAL_FACT).
    pub fn need(&self) -> &'static str {
        self.necessity.outcome.as_str()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishApproval {
    pub database: String,
    pub role: String,
    pub authority_ref: Uuid,
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub assistance_case_id: Uuid,
    pub request_command_id: Uuid,
    pub request_event_id: Uuid,
    pub context_revision_id: Uuid,
    pub workflow_state_version: i32,
    pub decision_revision: i32,
    pub owner_id: Uuid,
    pub human_principal_id: Uuid,
    pub designation_epoch: i64,
    pub verifier_id: Uuid,
    pub eligibility_epoch: i64,
    pub source_type: String,
    pub source_id: String,
    pub source_version: i64,
    pub valid_from: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub question_draft_digest: String,
    pub raw_digest: String,
    pub approval_digest: String,
}

impl PublishApproval {
    fn approval_uuids(&self) -> [Uuid; 11] {
        [
            self.authority_ref,
            self.domain_id,
            self.workflow_instance_id,
            self.node_visit_id,
            self.assistance_case_id,
            self.request_command_id,
            self.request_event_id,
            self.context_revision_id,
            self.owner_id,
            self.human_principal_id,
            self.verifier_id,
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokeApproval {
    pub database: String,
    pub role: String,
    pub authority_ref: Uuid,
    pub domain_id: Uuid,
    pub source_version: i64,
    pub approval_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishInput {
    pub approval: PublishApproval,
    pub original: Original,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokeInput {
    pub approval: RevokeApproval,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedApproval {
    Publish(PublishApproval),
    Revoke(RevokeApproval),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportJobPolicy {
    pub database: String,
    pub role: String,
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub verifier_id: Uuid,
    pub purpose: String,
}

impl ImportJobPolicy {
    pub fn validate(&self) -> Result<(), EscalationImportError> {
        validate_identifier("policy.database", &self.database)?;
        validate_identifier("policy.role", &self.role)?;
        validate_non_nil_uuid("policy.domainId", self.domain_id)?;
        validate_non_nil_uuid("policy.workflowInstanceId", self.workflow_instance_id)?;
        validate_non_nil_uuid("policy.verifierId", self.verifier_id)?;
        validate_identifier("policy.purpose", &self.purpose)?;
        if self.purpose != IMPORT_JOB_PURPOSE {
            return Err(EscalationImportError::JobPolicyMismatch(
                "unexpected job policy purpose".into(),
            ));
        }
        Ok(())
    }

    pub fn check_publish(&self, approval: &PublishApproval) -> Result<(), EscalationImportError> {
        self.validate()?;
        if approval.database != self.database
            || approval.role != self.role
            || approval.domain_id != self.domain_id
            || approval.workflow_instance_id != self.workflow_instance_id
            || approval.verifier_id != self.verifier_id
        {
            return Err(EscalationImportError::JobPolicyMismatch(
                "publish approval exceeds the protected job policy scope".into(),
            ));
        }
        Ok(())
    }

    pub fn check_revoke(&self, approval: &RevokeApproval) -> Result<(), EscalationImportError> {
        self.validate()?;
        if approval.database != self.database
            || approval.role != self.role
            || approval.domain_id != self.domain_id
        {
            return Err(EscalationImportError::JobPolicyMismatch(
                "revoke approval exceeds the protected job policy scope".into(),
            ));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Strict JSON decoding (single closed JSON value, unique object keys at every
// depth, no duplicate keys, no trailing data, valid UTF-8).
// ---------------------------------------------------------------------------

struct StrictValue(Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct StrictVisitor;

        impl<'de> Visitor<'de> for StrictVisitor {
            type Value = StrictValue;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a single JSON value without duplicate object keys")
            }

            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Bool(value)))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Number(value.into())))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Number(value.into())))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                serde_json::Number::from_f64(value)
                    .map(|number| StrictValue(Value::Number(number)))
                    .ok_or_else(|| de::Error::custom("non-finite JSON number"))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::String(value.to_owned())))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::String(value)))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Null))
            }

            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Null))
            }

            fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut values = Vec::new();
                while let Some(item) = sequence.next_element::<StrictValue>()? {
                    values.push(item.0);
                }
                Ok(StrictValue(Value::Array(values)))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut object = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if object.contains_key(&key) {
                        return Err(de::Error::custom("duplicate JSON object key"));
                    }
                    let value = map.next_value::<StrictValue>()?;
                    object.insert(key, value.0);
                }
                Ok(StrictValue(Value::Object(object)))
            }
        }

        deserializer.deserialize_any(StrictVisitor)
    }
}

pub(crate) fn parse_strict_json(bytes: &[u8]) -> Result<Value, EscalationImportError> {
    if bytes.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(EscalationImportError::InvalidInput(
            "input exceeds 65536 bytes".into(),
        ));
    }
    if bytes.is_empty() {
        return Err(EscalationImportError::InvalidInput("empty JSON input".into()));
    }
    std::str::from_utf8(bytes).map_err(|_| {
        EscalationImportError::InvalidInput("input must be a single UTF-8 JSON value".into())
    })?;
    let StrictValue(value) = serde_json::from_slice::<StrictValue>(bytes).map_err(|_| {
        EscalationImportError::InvalidInput(
            "input must be one closed JSON value with unique keys and legal types".into(),
        )
    })?;
    if !value.is_object() {
        return Err(EscalationImportError::InvalidInput(
            "input must be a JSON object".into(),
        ));
    }
    Ok(value)
}

// ---------------------------------------------------------------------------
// Field formats and closed schemas.
// ---------------------------------------------------------------------------

fn validate_identifier(label: &str, value: &str) -> Result<(), EscalationImportError> {
    if value.is_empty() || value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be a non-empty exact identifier"
        )));
    }
    Ok(())
}

fn parse_canonical_uuid(label: &str, value: &str) -> Result<Uuid, EscalationImportError> {
    let parsed = Uuid::parse_str(value).map_err(|_| {
        EscalationImportError::InvalidInput(format!("{label} must be a UUID"))
    })?;
    if parsed.is_nil() {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be a non-zero UUID"
        )));
    }
    if value != parsed.to_string() {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be a canonical lowercase hyphenated UUID"
        )));
    }
    Ok(parsed)
}

fn validate_non_nil_uuid(label: &str, value: Uuid) -> Result<(), EscalationImportError> {
    if value.is_nil() {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be a non-zero UUID"
        )));
    }
    Ok(())
}

fn validate_digest(label: &str, value: &str) -> Result<(), EscalationImportError> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be 64 lowercase hexadecimal characters"
        )));
    }
    Ok(())
}

fn parse_utc_microseconds(label: &str, value: &str) -> Result<DateTime<Utc>, EscalationImportError> {
    if value.len() != 27 || !value.ends_with('Z') {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be a UTC RFC3339 timestamp with microseconds"
        )));
    }
    let naive = NaiveDateTime::parse_from_str(&value[..26], "%Y-%m-%dT%H:%M:%S%.6f").map_err(|_| {
        EscalationImportError::InvalidInput(format!(
            "{label} must be a UTC RFC3339 timestamp with microseconds"
        ))
    })?;
    let parsed = naive.and_utc();
    if parsed.format("%Y-%m-%dT%H:%M:%S%.6fZ").to_string() != value {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be a canonical UTC RFC3339 timestamp with microseconds"
        )));
    }
    Ok(parsed)
}

fn positive_i64(
    label: &str,
    value: i64,
    upper_bound: i64,
) -> Result<i64, EscalationImportError> {
    if value <= 0 || value > upper_bound {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be a positive safe integer"
        )));
    }
    Ok(value)
}

fn positive_i32(label: &str, value: i64) -> Result<i32, EscalationImportError> {
    if value <= 0 || value > i64::from(i32::MAX) {
        return Err(EscalationImportError::InvalidInput(format!(
            "{label} must be a positive database integer"
        )));
    }
    Ok(value as i32)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawPublishApproval {
    v: i64,
    action: String,
    database: String,
    role: String,
    authority_ref: String,
    domain_id: String,
    workflow_instance_id: String,
    node_visit_id: String,
    assistance_case_id: String,
    request_command_id: String,
    request_event_id: String,
    context_revision_id: String,
    workflow_state_version: i64,
    decision_revision: i64,
    owner_id: String,
    human_principal_id: String,
    designation_epoch: i64,
    verifier_id: String,
    eligibility_epoch: i64,
    source_type: String,
    source_id: String,
    source_version: i64,
    valid_from: String,
    expires_at: String,
    question_draft_digest: String,
    raw_digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawRevokeApproval {
    v: i64,
    action: String,
    database: String,
    role: String,
    authority_ref: String,
    domain_id: String,
    source_version: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawOriginal {
    authority_ref: String,
    observations: Vec<RawObservation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawObservation {
    proof_ref: String,
    kind: String,
    subject_digest: String,
    operation: String,
    outcome: String,
}

/// Parse the inherited protected approval. `action` selects the closed schema.
pub fn parse_approval_bytes(bytes: &[u8]) -> Result<ParsedApproval, EscalationImportError> {
    let value = parse_strict_json(bytes)?;
    let action = value
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            EscalationImportError::InvalidInput("approval action must be PUBLISH or REVOKE".into())
        })?;
    let approval_digest = compute_json_digest(&value).map_err(|_| {
        EscalationImportError::InvalidInput("approval cannot be canonicalized".into())
    })?;
    match action {
        "PUBLISH" => {
            let raw: RawPublishApproval = serde_json::from_value(value).map_err(|_| {
                EscalationImportError::InvalidInput(
                    "publish approval does not match the closed schema".into(),
                )
            })?;
            Ok(ParsedApproval::Publish(validate_publish_approval(
                raw,
                approval_digest,
            )?))
        }
        "REVOKE" => {
            let raw: RawRevokeApproval = serde_json::from_value(value).map_err(|_| {
                EscalationImportError::InvalidInput(
                    "revoke approval does not match the closed schema".into(),
                )
            })?;
            Ok(ParsedApproval::Revoke(validate_revoke_approval(
                raw,
                approval_digest,
            )?))
        }
        _ => Err(EscalationImportError::InvalidInput(
            "approval action must be PUBLISH or REVOKE".into(),
        )),
    }
}

fn validate_publish_approval(
    raw: RawPublishApproval,
    approval_digest: String,
) -> Result<PublishApproval, EscalationImportError> {
    if raw.v != 1 {
        return Err(EscalationImportError::InvalidInput(
            "approval.v must equal 1".into(),
        ));
    }
    if raw.action != "PUBLISH" {
        return Err(EscalationImportError::InvalidInput(
            "approval.action must equal PUBLISH".into(),
        ));
    }
    validate_identifier("database", &raw.database)?;
    validate_identifier("role", &raw.role)?;
    validate_identifier("sourceType", &raw.source_type)?;
    validate_identifier("sourceId", &raw.source_id)?;

    let authority_ref = parse_canonical_uuid("authorityRef", &raw.authority_ref)?;
    let domain_id = parse_canonical_uuid("domainId", &raw.domain_id)?;
    let workflow_instance_id =
        parse_canonical_uuid("workflowInstanceId", &raw.workflow_instance_id)?;
    let node_visit_id = parse_canonical_uuid("nodeVisitId", &raw.node_visit_id)?;
    let assistance_case_id = parse_canonical_uuid("assistanceCaseId", &raw.assistance_case_id)?;
    let request_command_id = parse_canonical_uuid("requestCommandId", &raw.request_command_id)?;
    let request_event_id = parse_canonical_uuid("requestEventId", &raw.request_event_id)?;
    let context_revision_id =
        parse_canonical_uuid("contextRevisionId", &raw.context_revision_id)?;
    let owner_id = parse_canonical_uuid("ownerId", &raw.owner_id)?;
    let human_principal_id = parse_canonical_uuid("humanPrincipalId", &raw.human_principal_id)?;
    let verifier_id = parse_canonical_uuid("verifierId", &raw.verifier_id)?;

    let workflow_state_version = positive_i32("workflowStateVersion", raw.workflow_state_version)?;
    let decision_revision = positive_i32("decisionRevision", raw.decision_revision)?;
    let designation_epoch = positive_i64("designationEpoch", raw.designation_epoch, MAX_SAFE_INTEGER)?;
    let eligibility_epoch = positive_i64("eligibilityEpoch", raw.eligibility_epoch, MAX_SAFE_INTEGER)?;
    let source_version = positive_i64("sourceVersion", raw.source_version, MAX_SAFE_INTEGER)?;

    validate_digest("questionDraftDigest", &raw.question_draft_digest)?;
    validate_digest("rawDigest", &raw.raw_digest)?;

    let valid_from = parse_utc_microseconds("validFrom", &raw.valid_from)?;
    let expires_at = parse_utc_microseconds("expiresAt", &raw.expires_at)?;
    if expires_at <= valid_from {
        return Err(EscalationImportError::InvalidInput(
            "approval expiresAt must be after validFrom".into(),
        ));
    }

    if owner_id == human_principal_id {
        return Err(EscalationImportError::InvalidInput(
            "ownerId must differ from humanPrincipalId".into(),
        ));
    }
    if verifier_id == owner_id || verifier_id == human_principal_id {
        return Err(EscalationImportError::InvalidInput(
            "verifierId must be independent from ownerId and humanPrincipalId".into(),
        ));
    }

    Ok(PublishApproval {
        database: raw.database,
        role: raw.role,
        authority_ref,
        domain_id,
        workflow_instance_id,
        node_visit_id,
        assistance_case_id,
        request_command_id,
        request_event_id,
        context_revision_id,
        workflow_state_version,
        decision_revision,
        owner_id,
        human_principal_id,
        designation_epoch,
        verifier_id,
        eligibility_epoch,
        source_type: raw.source_type,
        source_id: raw.source_id,
        source_version,
        valid_from,
        expires_at,
        question_draft_digest: raw.question_draft_digest,
        raw_digest: raw.raw_digest,
        approval_digest,
    })
}

fn validate_revoke_approval(
    raw: RawRevokeApproval,
    approval_digest: String,
) -> Result<RevokeApproval, EscalationImportError> {
    if raw.v != 1 {
        return Err(EscalationImportError::InvalidInput(
            "approval.v must equal 1".into(),
        ));
    }
    if raw.action != "REVOKE" {
        return Err(EscalationImportError::InvalidInput(
            "approval.action must equal REVOKE".into(),
        ));
    }
    validate_identifier("database", &raw.database)?;
    validate_identifier("role", &raw.role)?;
    let authority_ref = parse_canonical_uuid("authorityRef", &raw.authority_ref)?;
    let domain_id = parse_canonical_uuid("domainId", &raw.domain_id)?;
    let source_version = positive_i64("sourceVersion", raw.source_version, MAX_SAFE_INTEGER)?;
    Ok(RevokeApproval {
        database: raw.database,
        role: raw.role,
        authority_ref,
        domain_id,
        source_version,
        approval_digest,
    })
}

/// Parse and validate the independent original document against the approval.
pub fn parse_original(
    approval: &PublishApproval,
    bytes: &[u8],
) -> Result<Original, EscalationImportError> {
    if bytes.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(EscalationImportError::InvalidInput(
            "original input exceeds 65536 bytes".into(),
        ));
    }
    let actual_digest = compute_sha256(bytes);
    if actual_digest != approval.raw_digest {
        return Err(EscalationImportError::EvidenceMismatch(
            "rawDigest does not match the original input bytes".into(),
        ));
    }
    let value = parse_strict_json(bytes)?;
    let raw: RawOriginal = serde_json::from_value(value).map_err(|_| {
        EscalationImportError::InvalidInput(
            "original document does not match the closed schema".into(),
        )
    })?;
    let authority_ref = parse_canonical_uuid("original.authorityRef", &raw.authority_ref)?;
    if authority_ref != approval.authority_ref {
        return Err(EscalationImportError::EvidenceMismatch(
            "original authorityRef differs from the approval".into(),
        ));
    }
    if raw.observations.len() != 4 {
        return Err(EscalationImportError::InvalidInput(
            "original observations must contain exactly four items".into(),
        ));
    }

    let approval_ids = approval.approval_uuids();
    let mut seen_kinds = std::collections::HashSet::new();
    let mut seen_proofs = std::collections::HashSet::new();
    let mut parsed: Vec<Observation> = Vec::with_capacity(4);
    for item in raw.observations {
        let proof_ref = parse_canonical_uuid("proofRef", &item.proof_ref)?;
        validate_digest("subjectDigest", &item.subject_digest)?;
        let kind = ObservationKind::parse(&item.kind).ok_or_else(|| {
            EscalationImportError::InvalidInput(
                "observation kind is not an allowed closed value".into(),
            )
        })?;
        let operation = ObservationOperation::parse(&item.operation).ok_or_else(|| {
            EscalationImportError::InvalidInput(
                "observation operation is not an allowed closed value".into(),
            )
        })?;
        let outcome = ObservationOutcome::parse(&item.outcome).ok_or_else(|| {
            EscalationImportError::InvalidInput(
                "observation outcome is not an allowed closed value".into(),
            )
        })?;
        if operation != kind.required_operation() || !kind.accepts_outcome(outcome) {
            return Err(EscalationImportError::InvalidInput(
                "observation operation/outcome does not match its kind".into(),
            ));
        }
        if !seen_proofs.insert(proof_ref) || approval_ids.contains(&proof_ref) {
            return Err(EscalationImportError::EvidenceMismatch(
                "proofRef must be distinct from the approval identifiers and other proofs"
                    .into(),
            ));
        }
        if !seen_kinds.insert(kind) {
            return Err(EscalationImportError::InvalidInput(
                "observation kinds must be unique".into(),
            ));
        }
        parsed.push(Observation {
            proof_ref,
            kind,
            subject_digest: item.subject_digest,
            operation,
            outcome,
        });
    }
    if parsed.len() != 4 {
        return Err(EscalationImportError::InvalidInput(
            "original observations must contain exactly four items".into(),
        ));
    }
    let mut acceptance = None;
    let mut attempt_result = None;
    let mut non_coverage = None;
    let mut necessity = None;
    for observation in parsed {
        match observation.kind {
            ObservationKind::Acceptance => acceptance = Some(observation),
            ObservationKind::AttemptResult => attempt_result = Some(observation),
            ObservationKind::NonCoverage => non_coverage = Some(observation),
            ObservationKind::Necessity => necessity = Some(observation),
        }
    }
    Ok(Original {
        authority_ref,
        acceptance: acceptance.ok_or_else(|| {
            EscalationImportError::InvalidInput("missing ACCEPTANCE observation".into())
        })?,
        attempt_result: attempt_result.ok_or_else(|| {
            EscalationImportError::InvalidInput("missing ATTEMPT_RESULT observation".into())
        })?,
        non_coverage: non_coverage.ok_or_else(|| {
            EscalationImportError::InvalidInput("missing NON_COVERAGE observation".into())
        })?,
        necessity: necessity.ok_or_else(|| {
            EscalationImportError::InvalidInput("missing NECESSITY observation".into())
        })?,
    })
}

/// Parse the PUBLISH approval and bind the stdin original document.
pub fn parse_publish_input(
    approval_bytes: &[u8],
    original_bytes: &[u8],
) -> Result<PublishInput, EscalationImportError> {
    match parse_approval_bytes(approval_bytes)? {
        ParsedApproval::Publish(approval) => {
            let original = parse_original(&approval, original_bytes)?;
            Ok(PublishInput {
                approval,
                original,
            })
        }
        ParsedApproval::Revoke(_) => Err(EscalationImportError::InvalidInput(
            "PUBLISH input requires action PUBLISH".into(),
        )),
    }
}

/// Parse the REVOKE approval and require empty stdin.
pub fn parse_revoke_input(
    approval_bytes: &[u8],
    stdin_bytes: &[u8],
) -> Result<RevokeInput, EscalationImportError> {
    if !stdin_bytes.is_empty() {
        return Err(EscalationImportError::InvalidInput(
            "REVOKE requires empty stdin".into(),
        ));
    }
    match parse_approval_bytes(approval_bytes)? {
        ParsedApproval::Revoke(approval) => Ok(RevokeInput { approval }),
        ParsedApproval::Publish(_) => Err(EscalationImportError::InvalidInput(
            "REVOKE input requires action REVOKE".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hex(ch: char) -> String {
        std::iter::repeat(ch).take(64).collect()
    }

    fn original_json(authority_ref: Uuid, necessity_outcome: &str) -> Value {
        json!({
            "authorityRef": authority_ref.to_string(),
            "observations": [
                {
                    "proofRef": Uuid::new_v4().to_string(),
                    "kind": "ATTEMPT_RESULT",
                    "subjectDigest": hex('2'),
                    "operation": "EVALUATE_OPTIONS",
                    "outcome": "NO_DELEGABLE_OPTION"
                },
                {
                    "proofRef": Uuid::new_v4().to_string(),
                    "kind": "ACCEPTANCE",
                    "subjectDigest": hex('1'),
                    "operation": "VERIFY_ORIGINAL_GOAL",
                    "outcome": "GOAL_CONFIRMED"
                },
                {
                    "proofRef": Uuid::new_v4().to_string(),
                    "kind": "NECESSITY",
                    "subjectDigest": hex('2'),
                    "operation": "CHECK_HUMAN_REQUIREMENT",
                    "outcome": necessity_outcome
                },
                {
                    "proofRef": Uuid::new_v4().to_string(),
                    "kind": "NON_COVERAGE",
                    "subjectDigest": hex('3'),
                    "operation": "CHECK_PRIOR_DECISIONS",
                    "outcome": "NO_APPLICABLE_DECISION"
                }
            ]
        })
    }

    fn publish_approval_json(authority_ref: Uuid, raw_digest: &str) -> Value {
        json!({
            "v": 1,
            "action": "PUBLISH",
            "database": "svc_fixture",
            "role": "m5_import_job",
            "authorityRef": authority_ref.to_string(),
            "domainId": Uuid::new_v4().to_string(),
            "workflowInstanceId": Uuid::new_v4().to_string(),
            "nodeVisitId": Uuid::new_v4().to_string(),
            "assistanceCaseId": Uuid::new_v4().to_string(),
            "requestCommandId": Uuid::new_v4().to_string(),
            "requestEventId": Uuid::new_v4().to_string(),
            "contextRevisionId": Uuid::new_v4().to_string(),
            "workflowStateVersion": 2,
            "decisionRevision": 1,
            "ownerId": Uuid::new_v4().to_string(),
            "humanPrincipalId": Uuid::new_v4().to_string(),
            "designationEpoch": 1,
            "verifierId": Uuid::new_v4().to_string(),
            "eligibilityEpoch": 1,
            "sourceType": "acceptance",
            "sourceId": "release",
            "sourceVersion": 1,
            "validFrom": "2026-12-16T00:00:00.000000Z",
            "expiresAt": "2026-12-16T01:00:00.000000Z",
            "questionDraftDigest": hex('a'),
            "rawDigest": raw_digest
        })
    }

    fn valid_publish_pair() -> (Vec<u8>, Vec<u8>, Value, Value) {
        let authority_ref = Uuid::new_v4();
        let original = original_json(authority_ref, "NEW_CHOICE");
        let original_bytes = serde_json::to_vec(&original).unwrap();
        let raw_digest = compute_sha256(&original_bytes);
        let approval = publish_approval_json(authority_ref, &raw_digest);
        let approval_bytes = serde_json::to_vec(&approval).unwrap();
        (approval_bytes, original_bytes, approval, original)
    }

    fn revoke_approval_json(authority_ref: Uuid, domain_id: Uuid) -> Value {
        json!({
            "v": 1,
            "action": "REVOKE",
            "database": "svc_fixture",
            "role": "m5_import_job",
            "authorityRef": authority_ref.to_string(),
            "domainId": domain_id.to_string(),
            "sourceVersion": 1
        })
    }

    fn policy(approval: &PublishApproval) -> ImportJobPolicy {
        ImportJobPolicy {
            database: approval.database.clone(),
            role: approval.role.clone(),
            domain_id: approval.domain_id,
            workflow_instance_id: approval.workflow_instance_id,
            verifier_id: approval.verifier_id,
            purpose: IMPORT_JOB_PURPOSE.to_string(),
        }
    }

    #[test]
    fn publish_and_original_parse_strict_closed_input() {
        let (approval_bytes, original_bytes, _, _) = valid_publish_pair();
        let input = parse_publish_input(&approval_bytes, &original_bytes).unwrap();
        assert_eq!(input.approval.authority_ref, input.original.authority_ref);
        assert_eq!(input.original.need(), "NEW_CHOICE");
        assert_eq!(input.original.observations().len(), 4);
        assert_eq!(input.approval.approval_digest.len(), 64);

        for need in ["NEW_PERMISSION", "NEW_CHOICE", "PERSONAL_FACT"] {
            let authority_ref = Uuid::new_v4();
            let original = original_json(authority_ref, need);
            let original_bytes = serde_json::to_vec(&original).unwrap();
            let raw_digest = compute_sha256(&original_bytes);
            let approval_bytes =
                serde_json::to_vec(&publish_approval_json(authority_ref, &raw_digest)).unwrap();
            let input = parse_publish_input(&approval_bytes, &original_bytes).unwrap();
            assert_eq!(input.original.need(), need);
        }
    }

    #[test]
    fn duplicate_keys_are_rejected_at_any_depth() {
        let duplicate_root = br#"{"v":1,"v":1,"action":"REVOKE"}"#;
        assert!(matches!(
            parse_approval_bytes(duplicate_root),
            Err(EscalationImportError::InvalidInput(_))
        ));

        let (_, _, _, original) = valid_publish_pair();
        let nested = original.clone();
        let text = serde_json::to_string(&nested).unwrap();
        let nested_dup = text.replacen(
            "\"kind\":\"ATTEMPT_RESULT\"",
            "\"kind\":\"ATTEMPT_RESULT\",\"kind\":\"ATTEMPT_RESULT\"",
            1,
        );
        assert_ne!(text, nested_dup);
        let authority_ref = Uuid::parse_str(nested["authorityRef"].as_str().unwrap()).unwrap();
        let raw_digest = compute_sha256(nested_dup.as_bytes());
        let approval_bytes =
            serde_json::to_vec(&publish_approval_json(authority_ref, &raw_digest)).unwrap();
        assert!(matches!(
            parse_publish_input(&approval_bytes, nested_dup.as_bytes()),
            Err(EscalationImportError::InvalidInput(_))
        ));
    }

    #[test]
    fn missing_extra_null_and_wrong_type_rejected() {
        let (approval_bytes, original_bytes, approval, original) = valid_publish_pair();
        assert!(parse_publish_input(&approval_bytes, &original_bytes).is_ok());

        for mutation in ["missing", "extra", "null", "float"] {
            let mut value = approval.clone();
            match mutation {
                "missing" => {
                    value.as_object_mut().unwrap().remove("sourceType");
                }
                "extra" => {
                    value["purpose"] = json!("escalation-source");
                }
                "null" => {
                    value["sourceId"] = Value::Null;
                }
                "float" => {
                    value["workflowStateVersion"] = json!(2.0);
                }
                _ => unreachable!(),
            }
            let bytes = serde_json::to_vec(&value).unwrap();
            assert!(
                matches!(
                    parse_publish_input(&bytes, &original_bytes),
                    Err(EscalationImportError::InvalidInput(_))
                ),
                "{mutation}"
            );
        }

        for mutation in ["missing", "extra", "null"] {
            let mut value = original.clone();
            match mutation {
                "missing" => {
                    value.as_object_mut().unwrap().remove("authorityRef");
                }
                "extra" => {
                    value["note"] = json!("not closed");
                }
                "null" => {
                    value["observations"][0]["proofRef"] = Value::Null;
                }
                _ => unreachable!(),
            }
            let bytes = serde_json::to_vec(&value).unwrap();
            let raw_digest = compute_sha256(&bytes);
            let mut approval_value = approval.clone();
            approval_value["rawDigest"] = json!(raw_digest);
            let approval_bytes = serde_json::to_vec(&approval_value).unwrap();
            assert!(
                matches!(
                    parse_publish_input(&approval_bytes, &bytes),
                    Err(EscalationImportError::InvalidInput(_))
                ),
                "{mutation}"
            );
        }
    }

    #[test]
    fn canonical_identifiers_digest_timestamp_and_ranges_rejected() {
        let (approval_bytes, original_bytes, approval, _) = valid_publish_pair();
        let base = parse_publish_input(&approval_bytes, &original_bytes).unwrap();
        assert!(policy(&base.approval).check_publish(&base.approval).is_ok());

        let cases: Vec<(&str, Value)> = vec![
            ("upper-uuid", json!(approval["domainId"].as_str().unwrap().to_uppercase())),
            ("nil-uuid", json!(Uuid::nil().to_string())),
            ("empty-db", json!("")),
            ("space-db", json!(" svc_fixture")),
            ("space-source", json!(" acceptance")),
            ("short-digest", json!("abc")),
            ("upper-digest", json!(hex('a').to_uppercase())),
            ("offset-time", json!("2026-12-16T00:00:00.000000+00:00")),
            ("millis-time", json!("2026-12-16T00:00:00.000Z")),
            ("zero-version", json!(0)),
            ("negative-version", json!(-1)),
            ("unsafe-epoch", json!(9_007_199_254_740_992i64)),
            ("xlarge-version", json!(i32::MAX as i64 + 1)),
            ("same-owner-human", json!(approval["ownerId"])),
            ("same-verifier-owner", json!(approval["ownerId"])),
        ];
        for (name, bad) in cases {
            let mut value = approval.clone();
            match name {
                "upper-uuid" => value["domainId"] = bad,
                "nil-uuid" => value["nodeVisitId"] = bad,
                "empty-db" => value["database"] = bad,
                "space-db" => value["role"] = bad,
                "space-source" => value["sourceId"] = bad,
                "short-digest" => value["questionDraftDigest"] = bad,
                "upper-digest" => value["rawDigest"] = bad,
                "offset-time" => value["validFrom"] = bad,
                "millis-time" => value["expiresAt"] = bad,
                "zero-version" => value["workflowStateVersion"] = bad,
                "negative-version" => value["decisionRevision"] = bad,
                "unsafe-epoch" => value["designationEpoch"] = bad,
                "xlarge-version" => value["workflowStateVersion"] = bad,
                "same-owner-human" => value["humanPrincipalId"] = bad,
                "same-verifier-owner" => value["verifierId"] = bad,
                _ => unreachable!(),
            }
            let bytes = serde_json::to_vec(&value).unwrap();
            assert!(
                matches!(
                    parse_publish_input(&bytes, &original_bytes),
                    Err(EscalationImportError::InvalidInput(_))
                ),
                "{name}"
            );
        }

        // A reverse window is rejected too.
        let mut value = approval.clone();
        value["expiresAt"] = value["validFrom"].clone();
        let bytes = serde_json::to_vec(&value).unwrap();
        assert!(matches!(
            parse_publish_input(&bytes, &original_bytes),
            Err(EscalationImportError::InvalidInput(_))
        ));
    }

    #[test]
    fn observation_mapping_uniqueness_and_proof_separation() {
        let authority_ref = Uuid::new_v4();
        let make_pair = |original: Value| {
            let bytes = serde_json::to_vec(&original).unwrap();
            let raw = compute_sha256(&bytes);
            let approval = serde_json::to_vec(&publish_approval_json(authority_ref, &raw)).unwrap();
            parse_publish_input(&approval, &bytes)
        };

        // Duplicate kind.
        let mut duplicate_kind = original_json(authority_ref, "NEW_CHOICE");
        duplicate_kind["observations"][2]["kind"] = json!("ACCEPTANCE");
        duplicate_kind["observations"][2]["operation"] = json!("VERIFY_ORIGINAL_GOAL");
        duplicate_kind["observations"][2]["outcome"] = json!("GOAL_CONFIRMED");
        assert!(matches!(
            make_pair(duplicate_kind),
            Err(EscalationImportError::InvalidInput(_))
        ));

        // Wrong operation.
        let mut wrong_op = original_json(authority_ref, "NEW_CHOICE");
        wrong_op["observations"][0]["operation"] = json!("VERIFY_ORIGINAL_GOAL");
        assert!(matches!(
            make_pair(wrong_op),
            Err(EscalationImportError::InvalidInput(_))
        ));

        // Wrong outcome for kind.
        let mut wrong_outcome = original_json(authority_ref, "UNKNOWN");
        wrong_outcome["observations"][2]["outcome"] = json!("UNKNOWN");
        assert!(matches!(
            make_pair(wrong_outcome),
            Err(EscalationImportError::InvalidInput(_))
        ));

        // Duplicate proofRef.
        let mut duplicate_proof = original_json(authority_ref, "NEW_CHOICE");
        let proof = duplicate_proof["observations"][0]["proofRef"].clone();
        duplicate_proof["observations"][1]["proofRef"] = proof;
        assert!(matches!(
            make_pair(duplicate_proof),
            Err(EscalationImportError::EvidenceMismatch(_))
        ));

        // proofRef equal to the approval's authorityRef.
        let mut colliding_proof = original_json(authority_ref, "NEW_CHOICE");
        colliding_proof["observations"][0]["proofRef"] = json!(authority_ref.to_string());
        assert!(matches!(
            make_pair(colliding_proof),
            Err(EscalationImportError::EvidenceMismatch(_))
        ));

        // Only four observations; order is immaterial.
        let mut five = original_json(authority_ref, "NEW_CHOICE");
        let extra = five["observations"][0].clone();
        five["observations"].as_array_mut().unwrap().push(extra);
        assert!(matches!(
            make_pair(five),
            Err(EscalationImportError::InvalidInput(_))
        ));
    }

    #[test]
    fn raw_digest_binds_original_bytes_and_authority_reference() {
        let (approval_bytes, original_bytes, _, original) = valid_publish_pair();
        let input = parse_publish_input(&approval_bytes, &original_bytes).unwrap();
        assert_eq!(
            compute_sha256(&original_bytes),
            input.approval.raw_digest
        );
        // Different bytes with the same JSON semantics still change rawDigest.
        let mut spaced = original_bytes.clone();
        spaced.push(b' ');
        assert!(matches!(
            parse_publish_input(&approval_bytes, &spaced),
            Err(EscalationImportError::EvidenceMismatch(_))
        ));

        // Same bytes but an authorityRef that differs from the approval.
        let mut other = original.clone();
        other["authorityRef"] = json!(Uuid::new_v4().to_string());
        let other_bytes = serde_json::to_vec(&other).unwrap();
        let raw = compute_sha256(&other_bytes);
        let approval: Value = serde_json::from_slice(&approval_bytes).unwrap();
        let mut approval_value = approval;
        approval_value["rawDigest"] = json!(raw);
        let approval_bytes = serde_json::to_vec(&approval_value).unwrap();
        assert!(matches!(
            parse_publish_input(&approval_bytes, &other_bytes),
            Err(EscalationImportError::EvidenceMismatch(_))
        ));
    }

    #[test]
    fn revoke_requires_empty_stdin_and_requested_action() {
        let authority_ref = Uuid::new_v4();
        let domain_id = Uuid::new_v4();
        let approval = serde_json::to_vec(&revoke_approval_json(authority_ref, domain_id)).unwrap();
        let input = parse_revoke_input(&approval, b"").unwrap();
        assert_eq!(input.approval.authority_ref, authority_ref);
        assert_eq!(input.approval.domain_id, domain_id);
        assert_eq!(input.approval.approval_digest.len(), 64);

        assert!(matches!(
            parse_revoke_input(&approval, b"{}"),
            Err(EscalationImportError::InvalidInput(_))
        ));
        let (publish_bytes, original_bytes, _, _) = valid_publish_pair();
        assert!(matches!(
            parse_revoke_input(&publish_bytes, b""),
            Err(EscalationImportError::InvalidInput(_))
        ));
        assert!(matches!(
            parse_publish_input(&approval, &original_bytes),
            Err(EscalationImportError::InvalidInput(_))
        ));

        let mut extra = revoke_approval_json(authority_ref, domain_id);
        extra["ownerId"] = json!(Uuid::new_v4().to_string());
        let bytes = serde_json::to_vec(&extra).unwrap();
        assert!(matches!(
            parse_revoke_input(&bytes, b""),
            Err(EscalationImportError::InvalidInput(_))
        ));
    }

    #[test]
    fn job_policy_scope_and_purpose_required() {
        let (approval_bytes, original_bytes, approval, _) = valid_publish_pair();
        let input = parse_publish_input(&approval_bytes, &original_bytes).unwrap();
        let mut job = policy(&input.approval);
        assert!(job.check_publish(&input.approval).is_ok());

        let mut wrong_purpose = job.clone();
        wrong_purpose.purpose = "UNRELATED".into();
        assert!(matches!(
            wrong_purpose.validate(),
            Err(EscalationImportError::JobPolicyMismatch(_))
        ));

        let mut wrong_domain = job.clone();
        wrong_domain.domain_id = Uuid::new_v4();
        assert!(matches!(
            wrong_domain.check_publish(&input.approval),
            Err(EscalationImportError::JobPolicyMismatch(_))
        ));

        job.workflow_instance_id = Uuid::new_v4();
        assert!(matches!(
            job.check_publish(&input.approval),
            Err(EscalationImportError::JobPolicyMismatch(_))
        ));

        let revoke = parse_revoke_input(
            &serde_json::to_vec(&revoke_approval_json(
                approval["authorityRef"].as_str().unwrap().parse().unwrap(),
                approval["domainId"].as_str().unwrap().parse().unwrap(),
            ))
            .unwrap(),
            b"",
        )
        .unwrap();
        let job = policy(&input.approval);
        assert!(job.check_revoke(&revoke.approval).is_ok());
    }

    #[test]
    fn approval_digest_is_jcs_stable_across_object_key_order() {
        let (approval_bytes, original_bytes, approval, _) = valid_publish_pair();
        let reordered = format!(
            "{{\"rawDigest\":\"{}\",\"v\":1,\"action\":\"PUBLISH\",\"database\":\"svc_fixture\",\"role\":\"m5_import_job\",\"authorityRef\":\"{}\",\"domainId\":\"{}\",\"workflowInstanceId\":\"{}\",\"nodeVisitId\":\"{}\",\"assistanceCaseId\":\"{}\",\"requestCommandId\":\"{}\",\"requestEventId\":\"{}\",\"contextRevisionId\":\"{}\",\"workflowStateVersion\":2,\"decisionRevision\":1,\"ownerId\":\"{}\",\"humanPrincipalId\":\"{}\",\"designationEpoch\":1,\"verifierId\":\"{}\",\"eligibilityEpoch\":1,\"sourceType\":\"acceptance\",\"sourceId\":\"release\",\"sourceVersion\":1,\"validFrom\":\"2026-12-16T00:00:00.000000Z\",\"expiresAt\":\"2026-12-16T01:00:00.000000Z\",\"questionDraftDigest\":\"{}\"}}",
            approval["rawDigest"].as_str().unwrap(),
            approval["authorityRef"].as_str().unwrap(),
            approval["domainId"].as_str().unwrap(),
            approval["workflowInstanceId"].as_str().unwrap(),
            approval["nodeVisitId"].as_str().unwrap(),
            approval["assistanceCaseId"].as_str().unwrap(),
            approval["requestCommandId"].as_str().unwrap(),
            approval["requestEventId"].as_str().unwrap(),
            approval["contextRevisionId"].as_str().unwrap(),
            approval["ownerId"].as_str().unwrap(),
            approval["humanPrincipalId"].as_str().unwrap(),
            approval["verifierId"].as_str().unwrap(),
            approval["questionDraftDigest"].as_str().unwrap(),
        );
        let first = parse_approval_bytes(&approval_bytes).unwrap();
        let second = parse_approval_bytes(reordered.as_bytes()).unwrap();
        let digest = |parsed: ParsedApproval| match parsed {
            ParsedApproval::Publish(a) => a.approval_digest,
            ParsedApproval::Revoke(a) => a.approval_digest,
        };
        assert_eq!(digest(first), digest(second));
        // Cross-action semantics remain distinct (no action confusion).
        assert!(parse_publish_input(reordered.as_bytes(), &original_bytes).is_ok());
    }
}

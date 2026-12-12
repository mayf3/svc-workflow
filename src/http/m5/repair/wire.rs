use super::*;

// Deserialize into a fixed struct first: serde rejects repeated keys before
// conversion to a map. Compare the canonical shape, including explicit nulls.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Call {
    pub protocol: String,
    pub operation: String,
    pub request_id: Uuid,
    pub domain_id: Uuid,
    pub source_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_version: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_mode_epoch: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visit_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<Uuid>,
}
impl Call {
    pub(super) fn parse(bytes: &[u8]) -> Result<(Self, String), ErrCode> {
        let bad = ErrCode::Bad;
        let q: Self = serde_json::from_slice(bytes).map_err(|_| bad)?;
        let mut value: Value = serde_json::from_slice(bytes).map_err(|_| bad)?;
        if q.protocol != "M5RepairV1"
            || serde_json::to_value(&q).map_err(|_| bad)? != value
            || [q.domain_id, q.source_id, q.request_id]
                .iter()
                .any(Uuid::is_nil)
            || [
                q.target_version,
                q.order_id,
                q.predecessor,
                q.visit_id,
                q.decision_id,
                q.plan_id,
                q.workflow_id,
                q.ticket,
            ]
            .into_iter()
            .flatten()
            .any(|i| i.is_nil())
            || q.kind.as_ref().is_some_and(|s| {
                s.is_empty()
                    || s.len() > 64
                    || !s
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(&c))
            })
            || q.idempotency_key.as_ref().is_some_and(|s| {
                s.is_empty() || s.len() > 128 || !s.bytes().all(|c| c.is_ascii_graphic())
            })
            || [
                q.expected_generation,
                q.expected_revision,
                q.expected_mode_epoch,
            ]
            .into_iter()
            .flatten()
            .any(|i| !(0..=wire::MAX_NUMBER).contains(&i))
            || q.state_version.is_some_and(|i| i < 1)
        {
            return Err(bad);
        }
        let extra=match q.operation.as_str(){
        "coordinates"=>"kind target_version",
        "lookup"=>"kind target_version expected_generation",
        "admit"=>"kind target_version expected_generation expected_revision expected_mode_epoch idempotency_key order_id",
        "succeed"=>"kind target_version expected_generation expected_revision expected_mode_epoch idempotency_key order_id predecessor visit_id state_version decision_id",
        "closure"=>"kind target_version expected_generation expected_revision expected_mode_epoch idempotency_key plan_id workflow_id state_version",
        "result"=>"idempotency_key", "reconcile"=>"ticket", _=>return Err(bad)
    };
        let map = value.as_object_mut().ok_or(bad)?;
        if map.len() != 5 + extra.split_whitespace().count()
            || !extra.split_whitespace().all(|k| map.contains_key(k))
        {
            return Err(bad);
        }
        map.remove("request_id");
        Ok((
            q,
            jcs_canonicalize::sha256_jcs_hex(&value).map_err(|_| bad)?,
        ))
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum ErrCode {
    Bad,
    Forbidden,
    Missing,
    Conflict,
    Rejected,
    Unavailable,
    Unknown,
}
impl From<sqlx::Error> for ErrCode {
    fn from(e: sqlx::Error) -> Self {
        tracing::warn!(sqlstate=?e.as_database_error().and_then(|v|v.code()),"M5 repair storage failure");
        Self::Unavailable
    }
}
impl From<WorkflowQueryError> for ErrCode {
    fn from(_: WorkflowQueryError) -> Self {
        Self::Unavailable
    }
}
impl ErrCode {
    pub(super) fn reply(self) -> Reply {
        let (status, reason) = match self {
            Self::Bad => (400, "INVALID_INPUT"),
            Self::Forbidden => (403, "FORBIDDEN"),
            Self::Missing => (404, "NOT_FOUND_OR_NOT_VISIBLE"),
            Self::Conflict => (409, "CONFLICT"),
            Self::Rejected => (422, "NOT_ADMITTED"),
            Self::Unavailable => (503, "UNAVAILABLE"),
            Self::Unknown => return Reply::new(202, "OUTCOME_UNKNOWN", "READ_ORIGINAL_KEY"),
        };
        Reply::new(status, "REJECTED", reason)
    }
}
pub(super) struct Reply {
    pub status: u16,
    pub body: Value,
}
impl Reply {
    pub fn new(status: u16, decision: &str, reason: &str) -> Self {
        Self {
            status,
            body: json!({"decision":decision,"reason":reason}),
        }
    }
    pub fn field(mut self, k: &str, v: impl Serialize) -> Self {
        self.body[k] = json!(v);
        self
    }
    pub fn response(self) -> Response {
        no_store(
            (
                StatusCode::from_u16(self.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                Json(self.body),
            )
                .into_response(),
        )
    }
}

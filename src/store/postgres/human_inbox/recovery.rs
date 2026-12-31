//! CTR-CD-002 + CTR-HIA-004. Exhaustion can point at a published creator
//! gate. It cannot invent the gate, create a case, choose a person or reset
//! the budget. The authenticated inbox re-reads the same source at display.
use super::projection::{creator_select, Gate};
use sqlx::{FromRow, PgPool, Row};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Default, Eq, PartialEq)]
pub struct ExhaustionRoutes {
    // No actor, title, payload or reference may be emitted by the worker log.
    gates: BTreeSet<(Uuid, Uuid, i32, String)>,
    pub missing_gate: i64,
    pub incomplete_gate: i64,
    pub missing_credit: i64,
}

impl ExhaustionRoutes {
    pub fn gate_count(&self) -> usize {
        self.gates.len()
    }

    /// Correlation only. Never use the worker snapshot as read or write authority.
    pub fn contains(&self, item: &super::ActionableHumanItem) -> bool {
        item.admission == "creator"
            && item.kind == "HUMAN_GATE"
            && self.gates.contains(&(
                item.domain_id,
                item.workflow_instance_id,
                item.workflow_state_version,
                item.item_key.clone(),
            ))
            && item.item_key == format!("human-gate:{}", item.node_visit_id)
    }
}

impl std::fmt::Debug for ExhaustionRoutes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExhaustionRoutes")
            .field("creator_gates", &self.gate_count())
            .field("missing_gate", &self.missing_gate)
            .field("incomplete_gate", &self.incomplete_gate)
            .field("missing_credit", &self.missing_credit)
            .finish()
    }
}

/// One MVCC cut. Never derive exhaustion from remaining=0 alone. A pre-credit
/// instance is conservatively blocked and cannot enter recovery on that basis.
pub(in crate::store::postgres) async fn overdue(
    pool: &PgPool,
) -> Result<((i64, i64, i64, i64), ExhaustionRoutes), sqlx::Error> {
    let query = format!(
        "WITH due AS MATERIALIZED (
            SELECT c.workflow_instance_id,c.domain_id,c.definition_version_id,c.node_visit_id,
                   c.role,c.reason,c.recovery_remaining,credit.remaining
              FROM workflow_custody c
              LEFT JOIN workflow_custody_credit credit USING(workflow_instance_id)
             WHERE c.next_trigger_at <= statement_timestamp()
        ), counts AS (
            SELECT count(*) FILTER (WHERE role='AG') AS agents,
                   count(*) FILTER (WHERE role='OW') AS owners,
                   count(*) FILTER (WHERE role='SY') AS system,
                   count(*) FILTER (WHERE recovery_remaining=0) AS zero_credit
              FROM due
        ), exhausted AS (
            SELECT * FROM due
             WHERE reason='RECOVERY_EXHAUSTED' AND recovery_remaining=0 AND role IN ('AG','SY')
        )
        SELECT counts.*, e.workflow_instance_id AS exhausted_id, e.remaining, gate.*
          FROM counts LEFT JOIN exhausted e ON true
          LEFT JOIN LATERAL (
              {}
              AND e.remaining=0 AND e.workflow_instance_id=w.workflow_instance_id
              AND e.node_visit_id=v.node_visit_id AND e.domain_id=w.domain_id
              AND e.definition_version_id=w.definition_version_id
          ) gate ON true",
        creator_select()
    );
    let rows = sqlx::query(&query).fetch_all(pool).await?;
    let first = rows.first().ok_or(sqlx::Error::RowNotFound)?;
    let counts = (
        first.try_get("agents")?,
        first.try_get("owners")?,
        first.try_get("system")?,
        first.try_get("zero_credit")?,
    );
    let mut routes = ExhaustionRoutes::default();
    for row in rows {
        if row.try_get::<Option<Uuid>, _>("exhausted_id")?.is_none() {
            continue;
        }
        if row.try_get::<Option<i16>, _>("remaining")? != Some(0) {
            routes.missing_credit += 1;
        } else if row.try_get::<Option<Uuid>, _>("node_visit_id")?.is_none() {
            routes.missing_gate += 1;
        } else {
            let gate = Gate::from_row(&row)?;
            match gate.key() {
                Ok(key) => {
                    let inserted = routes.gates.insert((
                        row.try_get("domain_id")?,
                        row.try_get("workflow_instance_id")?,
                        row.try_get("workflow_state_version")?,
                        key,
                    ));
                    if !inserted {
                        return Err(sqlx::Error::Protocol("duplicate recovery gate".into()));
                    }
                }
                Err(_) => routes.incomplete_gate += 1,
            }
        }
    }
    Ok((counts, routes))
}

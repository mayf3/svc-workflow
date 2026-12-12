//! CTR-M504B-012. Successful acknowledgements are discarded by the sender.
//! Every publication derives from a fresh, independently verified observation.
use super::*;

pub(super) async fn check(
    ctx: &Ctx,
    host: &Adapter,
    id: Uuid,
    explicit: bool,
    prior: &[HostError],
) -> Result<Reply, ErrCode> {
    let (mut tx, g) = ctx.begin().await?;
    let plan = Plan::load(ctx, &mut tx, &g, id).await?;
    let original = pair(&mut tx, &plan).await?;
    let eligible = plan.eligible(ctx, &mut tx, &g).await?;
    tx.rollback().await?;

    let mut observations = [Effect::Unknown, Effect::Unknown];
    let mut issues = prior.to_vec();
    for (leg, observation) in original.iter().zip(&mut observations) {
        // A stop alone does not revoke a committed host operation. A
        // PREPARED leg, by contrast, can no longer claim an earlier epoch.
        let expired = leg.intent.target.live().is_err();
        *observation = match leg.phase.as_str() {
            "PREPARED"
                if explicit
                    && (!eligible
                        || !plan.mode(&g)
                        || expired
                        || original.iter().any(|l| l.phase == "FENCED_ABSENT")) =>
            {
                Effect::FencedAbsent
            }
            "PREPARED" => Effect::Unknown,
            "FENCED_ABSENT" => Effect::FencedAbsent,
            "UNKNOWN" | "CONFIRMED" => {
                let read = if leg.phase == "UNKNOWN" && explicit && (!eligible || expired) {
                    host.fence_and_read(&leg.intent).await
                } else {
                    host.read_effect(&leg.intent).await
                };
                match read {
                    Ok(effect) => effect,
                    Err(error) => {
                        issues.push(error);
                        Effect::Unknown
                    }
                }
            }
            _ => return Err(ErrCode::Unavailable),
        };
    }

    let (mut tx, mut now) = ctx.begin().await?;
    if g.revision != now.revision
        || plan != Plan::load(ctx, &mut tx, &now, id).await?
        || original != pair(&mut tx, &plan).await?
    {
        return Err(ErrCode::Conflict);
    }
    let valid = eligible && plan.eligible(ctx, &mut tx, &now).await?;
    let mut changed = false;
    let mut evidence = Vec::new();
    let mut absent = 0;
    for (leg, observation) in original.iter().zip(observations) {
        let (phase, oid) = match observation {
            Effect::Confirmed { oid } => ("CONFIRMED", Some(oid)),
            Effect::FencedAbsent => ("FENCED_ABSENT", None),
            Effect::Unknown | Effect::Queued => continue,
        };
        // The proof reference binds the immutable target, intent, plan and
        // observed effect. It is never itself evidence for a future release.
        let intent = &leg.intent;
        let proof = digest(&(intent, phase, &oid))?;
        if leg.phase == "CONFIRMED" || leg.phase == "FENCED_ABSENT" {
            if leg.phase != phase || leg.oid != oid || leg.proof.as_ref() != Some(&proof) {
                continue;
            }
        } else {
            let rows = sqlx::query(
                "UPDATE m5r_delivery_intents SET phase=$1,oid=$2,proof=$3
                 WHERE intent_id=$4 AND phase=$5 AND plan_id=$6",
            )
            .bind(phase)
            .bind(&oid)
            .bind(&proof)
            .bind(intent.intent_id)
            .bind(&leg.phase)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if rows != 1 {
                return Err(ErrCode::Conflict);
            }
            changed = true;
        }
        if let Some(oid) = oid {
            let m = &intent.target.member;
            evidence.push(json!({"repo":m.repo,"pr":m.pr,"url":format!("https://github.com/{}/pull/{}",m.repo,m.pr),
                "head":m.candidate_head,"base":m.required_base,"mergeCommit":oid,
                "intent_id":intent.intent_id,"proof":proof}));
        } else {
            absent += 1;
        }
    }

    let (mut reply, code) = if absent == 2 {
        let released = sqlx::query(
            "UPDATE m5r_delivery_runs SET released=true WHERE plan_id=$1 AND NOT released",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if released == 1 {
            let slots = sqlx::query(
                "UPDATE m5r_delivery_intents SET released=true WHERE plan_id=$1 AND NOT released",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if slots != 2 {
                return Err(ErrCode::Unavailable);
            }
            changed = true;
        }
        (
            Reply::new(422, "FENCED_ABSENT", "NO_EFFECT"),
            "FENCED_ABSENT",
        )
    } else if valid && evidence.len() == 2 {
        plan.limit(&mut tx, &mut now).await?;
        let receipt = json!({"plan_id":id,"plan_digest":original[0].intent.plan_digest,
            "workflow_id":plan.workflow_id,"state_version":plan.workflow_state,
            "workflow_visit":plan.workflow_visit,"workflow_version":plan.workflow_version,
            "repair_visit":plan.repair_visit,"repair_version":plan.repair_version,"repair_state":plan.repair_state,
            "repair_id":plan.repair_id,"generation":plan.generation,"prs":evidence});
        let hash = digest(&receipt)?;
        let row = sqlx::query(
            "INSERT INTO m5r_delivery_receipts(plan_id,receipt,digest) VALUES ($1,$2,$3)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(&receipt)
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
        if row.rows_affected() == 1 {
            let n=sqlx::query(
                "UPDATE m5r_requests SET status=200,body=$2 WHERE ticket=$1 AND operation='closure' AND status=202",
            ).bind(id).bind(json!({"decision":"GIT_MERGED","reason":"VERIFIED","receipt_digest":hash}))
             .execute(&mut *tx).await?.rows_affected();
            if n != 1 {
                return Err(ErrCode::Unavailable);
            }
            changed = true;
        } else {
            let same:bool=sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM m5r_delivery_receipts WHERE plan_id=$1 AND receipt=$2 AND digest=$3)",
            ).bind(id).bind(&receipt).bind(&hash).fetch_one(&mut *tx).await?;
            if !same {
                return Err(ErrCode::Unavailable);
            }
        }
        (
            Reply::new(200, "GIT_MERGED", "VERIFIED")
                .field("merged", true)
                .field("receipt", receipt),
            "GIT_MERGED",
        )
    } else if evidence.len() == 1 {
        (Reply::new(202, "PARTIAL", "VERIFY_EFFECTS"), "PARTIAL")
    } else if original.iter().all(|l| l.phase == "PREPARED") && absent == 0 {
        (
            Reply::new(202, "PREPARED", "AWAITING_COMMITMENT"),
            "PREPARED",
        )
    } else {
        (Reply::new(202, "UNKNOWN", "VERIFY_EFFECTS"), "UNKNOWN")
    };
    if changed {
        ctx.bump(&mut tx, &now).await?;
    }
    for error in &issues {
        ctx.audit(&mut tx, &now, error.code()).await?;
    }
    if reply.status == 202 {
        if let Some(error) = issues.last() {
            reply = reply.field("reason", error.code());
        }
    }
    reply = reply.field("ticket", id);
    ctx.commit(tx, &now, code).await?;
    Ok(reply)
}

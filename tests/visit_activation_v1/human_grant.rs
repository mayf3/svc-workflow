//! The installed CLI and the HTTP resource consume the same grant ledger.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use svc_workflow::domain::definition::digest::compute_json_digest;

#[tokio::test]
async fn non_member_owns_only_the_current_item_and_downgraded_receipt() {
    let mut c = Case::new().await;
    let (recipient, _) = common::seed_principal_and_domain(&c.pool).await;
    let (_, id) = c
        .seed(
            Some(json!({"humanWorkItem":{"material":"none","submission":null}})),
            json!({}),
            recipient,
        )
        .await;
    let (_, out) = c.success(id, "ADVANCE").await;
    let next = c.activation(uuid(&out["result"]["nextNodeVisitId"])).await;
    let path = format!("{ROOT}/{next}");
    assert_eq!(
        work_item_get(c.app.clone(), &path, &c.token(READ)).await.0,
        404
    );
    c.actor = recipient;
    let memberships = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM domain_role_bindings WHERE principal_id=$1",
        )
        .bind(recipient)
        .fetch_one(&c.pool)
        .await
        .unwrap()
    };
    assert_eq!(memberships().await, 0);
    assert_eq!(
        work_item_get(c.app.clone(), &path, &c.token(WRITE)).await.0,
        403
    );
    c.epoch = grant(&c.pool, c.domain, recipient, "submit").await;
    let old = c.token(READ);
    let (signed, reply) = c.success(next, "ADVANCE").await;
    c.epoch = grant(&c.pool, c.domain, recipient, "read").await;
    assert_eq!(c.request(&c.app, &signed, &old, true).await.0, 403);
    assert_eq!(
        c.request(&c.app, &signed, &c.token(READ), true).await,
        (200, reply)
    );
    assert_eq!(
        c.request(&c.app, &signed, &c.token(WRITE), true).await.0,
        403
    );
    assert_eq!(memberships().await, 0);
}

#[tokio::test]
async fn old_dedicated_roles_never_authorize() {
    let mut c = Case::new().await;
    let (_, id) = c.start().await;
    // The original dedicated grant has been revoked. Legacy roles must
    // neither resurrect that epoch nor authorize the membership epoch.
    grant(&c.pool, c.domain, c.actor, "revoke").await;
    for scope in ["read", "submit"] {
        sqlx::query(
            "INSERT INTO domain_role_bindings
            (binding_id,domain_id,principal_id,role_key,enabled) VALUES ($1,$2,$3,$4,true)",
        )
        .bind(Uuid::new_v4())
        .bind(c.domain)
        .bind(c.actor)
        .bind(format!("workflow.work_item.{scope}:test-client"))
        .execute(&c.pool)
        .await
        .unwrap();
    }
    let path = format!("{ROOT}/{id}");
    assert_eq!(
        work_item_get(c.app.clone(), &path, &c.token(READ)).await.0,
        403
    );
    c.epoch =
        sqlx::query_scalar("SELECT eligibility_epoch FROM workflow_m5_epochs WHERE domain_id=$1")
            .bind(c.domain)
            .fetch_one(&c.pool)
            .await
            .unwrap();
    assert_eq!(
        work_item_get(c.app.clone(), &path, &c.token(WRITE)).await.0,
        403
    );
}

#[derive(Clone)]
struct Job {
    operator: Uuid,
    reviewer: Uuid,
    database: String,
    role: String,
    cluster: String,
}
impl Job {
    fn run(&self, body: &Value, valid_approval: bool) -> Option<Value> {
        let now = chrono::Utc::now().timestamp();
        let hash = compute_json_digest(&json!([
            "MANAGE_HUMAN_WORK_ITEM_GRANT",
            "v1",
            self.cluster,
            self.database,
            self.role,
            self.operator,
            body
        ]))
        .unwrap();
        let approval =
            json!({"operatorId":self.operator,"reviewerId":self.reviewer,"database":self.database,
           "clusterId":self.cluster,"role":self.role,"notBefore":now-2,"expiresAt":now+60,
           "requestSha256":if valid_approval {hash}else{"0".repeat(64)}})
            .to_string()
                + "\n";
        let mut child = Command::new("/bin/sh")
            .env_clear()
            .args([
                "-c",
                "exec \"$1\" work-item-grant 3<<EOF\n$APPROVAL\nEOF",
                "issuer",
                env!("CARGO_BIN_EXE_svc-workflow"),
            ])
            .env("APPROVAL", approval.trim_end())
            .env(
                "WORKFLOW_WORK_ITEM_JOB_APPROVAL_SHA256",
                hex::encode(Sha256::digest(approval.as_bytes())),
            )
            .env(
                "WORKFLOW_WORK_ITEM_JOB_OPERATOR_ID",
                self.operator.to_string(),
            )
            .env(
                "WORKFLOW_WORK_ITEM_JOB_REVIEWER_ID",
                self.reviewer.to_string(),
            )
            .env("WORKFLOW_WORK_ITEM_JOB_DATABASE", &self.database)
            .env("WORKFLOW_WORK_ITEM_JOB_ROLE", &self.role)
            .env("WORKFLOW_WORK_ITEM_JOB_CLUSTER_ID", &self.cluster)
            .env(
                "WORKFLOW_WORK_ITEM_JOB_DATABASE_URL",
                common::test_database_url(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(body.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        if out.status.success() {
            Some(serde_json::from_slice(&out.stdout).unwrap())
        } else {
            assert!(out.stdout.is_empty());
            assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
            None
        }
    }
}

// This job requires the protected Unix primary profile. The shared TCP suite
// must never grant its application database user access to pg_control_system.
// CLI calls block the test thread. The pool must be free to finish the
// asynchronous rollback of the previous denied HTTP view concurrently.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the isolated primary Unix socket"]
async fn installed_cli_primary_cas_and_original_key() {
    let options = common::test_database_url()
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap();
    assert!(common::isolated_socket(&options));
    let pool = common::create_pool().await;
    let (recipient, domain) = common::seed_principal_and_domain(&pool).await;
    let operator = seed_agent(&pool).await;
    let reviewer = seed_agent(&pool).await;
    let (database,role,cluster):(String,String,String)=sqlx::query_as(
        "SELECT current_database()::text,current_user::text,system_identifier::text FROM pg_control_system()")
        .fetch_one(&pool).await.unwrap();
    let job = Job {
        operator,
        reviewer,
        database,
        role,
        cluster,
    };
    let new = |permission: &str, previous: i64| {
        json!({"domainId":domain,"principalId":recipient,"clientId":"test-client",
        "idempotencyKey":Uuid::new_v4(),"previousEpoch":previous,"permission":permission,
        "expiresAt":(permission!="revoke").then(||chrono::Utc::now().timestamp()+300)})
    };
    let req = new("submit", 0);
    for j in [
        Job {
            cluster: "0".into(),
            ..job.clone()
        },
        Job {
            role: "wrong".into(),
            ..job.clone()
        },
        Job {
            database: "wrong".into(),
            ..job.clone()
        },
        Job {
            reviewer: operator,
            ..job.clone()
        },
    ] {
        assert!(j.run(&req, true).is_none());
    }
    assert!(job.run(&req, false).is_none());
    for (field, val) in [
        ("previousEpoch", json!(1)),
        ("expiresAt", json!(1)),
        ("operatorId", json!(operator)),
        ("principalId", json!(reviewer)),
        ("clientId", json!("*")),
    ] {
        let mut bad = req.clone();
        bad[field] = val;
        assert!(job.run(&bad, true).is_none());
    }
    let jwks = common::MockJwksServer::start().await;
    let app = paired(domain, &pool, &jwks.url, Some("test-client"), None);
    let mut c = Case {
        pool: pool.clone(),
        jwks,
        app,
        actor: recipient,
        domain,
        epoch: 1,
    };
    let list = format!("{ROOT}?domainId={domain}&limit=1");
    let legacy = c.token(WRITE);
    let first = job.run(&req, true).expect("approved CLI grant");
    c.epoch = first["grantEpoch"].as_i64().unwrap();
    assert!(c.epoch > 1);
    assert_eq!(work_item_get(c.app.clone(), &list, &legacy).await.0, 403);
    assert_eq!(
        work_item_get(c.app.clone(), &list, &c.token(WRITE)).await.0,
        200
    );
    assert_eq!(Some(first.clone()), job.run(&req, true));
    let mut other = req.clone();
    other["permission"] = json!("read");
    assert!(job.run(&other, true).is_none());
    let epoch = first["grantEpoch"].as_i64().unwrap();
    let winners = std::thread::scope(|s| {
        let a = s.spawn(|| job.run(&new("read", epoch), true));
        let b = s.spawn(|| job.run(&new("read", epoch), true));
        [a.join().unwrap(), b.join().unwrap()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
    });
    assert_eq!(winners.len(), 1);
    let next = winners[0]["grantEpoch"].as_i64().unwrap();
    assert!(next > epoch);
    sqlx::query("UPDATE principals SET enabled=false WHERE principal_id=$1")
        .bind(recipient)
        .execute(&pool)
        .await
        .unwrap();
    let revoked = job.run(&new("revoke", next), true).unwrap()["grantEpoch"]
        .as_i64()
        .unwrap();
    assert!(revoked > next);
    assert!(job.run(&new("submit", revoked), true).is_none());
    assert_eq!(job.run(&req, true), Some(first));
    sqlx::query("UPDATE principals SET enabled=true WHERE principal_id=$1")
        .bind(recipient)
        .execute(&pool)
        .await
        .unwrap();
    assert!(job.run(&new("submit", epoch), true).is_none());
    let mut short = new("read", revoked);
    let expires = chrono::Utc::now().timestamp() + 4;
    short["expiresAt"] = json!(expires);
    let active = job.run(&short, true).unwrap();
    let expiring = active["grantEpoch"].as_i64().unwrap();
    c.epoch = expiring;
    let mut claims = c.claims();
    claims["exp"] = json!(expires);
    claims["scope"] = json!(READ);
    let old = c.sign(&claims);
    assert_eq!(work_item_get(c.app.clone(), &list, &old).await.0, 200);
    while chrono::Utc::now().timestamp() < expires {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(work_item_get(c.app.clone(), &list, &old).await.0, 401);
    let expired_epoch = c.token(READ);
    assert_eq!(
        work_item_get(c.app.clone(), &list, &expired_epoch).await.0,
        403
    );
    assert_eq!(job.run(&short, true), Some(active));
    assert!(job.run(&new("read", revoked), true).is_none());
    c.epoch = job.run(&new("read", expiring), true).unwrap()["grantEpoch"]
        .as_i64()
        .unwrap();
    assert!(c.epoch > expiring);
    assert_eq!(
        work_item_get(c.app.clone(), &list, &expired_epoch).await.0,
        403
    );
    assert_eq!(
        work_item_get(c.app.clone(), &list, &c.token(READ)).await.0,
        200
    );
    let after: (i64, i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT count(*) FROM domain_role_bindings WHERE principal_id=$1),
        (SELECT count(*) FROM workflow_human_work_item_grants WHERE principal_id=$1),
        (SELECT count(*) FROM workflow_command_receipts WHERE principal_id=$2)",
    )
    .bind(recipient)
    .bind(operator)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after, (0, 5, 5));
    assert!(
        sqlx::query("DELETE FROM workflow_human_work_item_grants WHERE principal_id=$1")
            .bind(recipient)
            .execute(&pool)
            .await
            .is_err()
    );
}

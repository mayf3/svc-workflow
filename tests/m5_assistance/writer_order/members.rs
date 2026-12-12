//! CTR-WPE-003 / CTR-M5B-002. Use the real membership commands and a
//! single connection to catch any second pool checkout inside a write.
use crate::support;
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::{env, path::PathBuf, time::Duration};
use svc_workflow::application::domain_membership::{
    add_member, remove_member, DomainMembershipError,
};
use tokio::time::timeout;
use uuid::Uuid;

pub(super) async fn run(p: &PgPool) {
    timeout(Duration::from_secs(15), verify(p))
        .await
        .expect("membership operations did not drain");
}

async fn verify(p: &PgPool) {
    let socket = PathBuf::from(env::var_os("PGHOST").expect("private PG socket required"));
    assert!(socket.is_absolute());
    let options = p.connect_options();
    assert_eq!(options.get_socket(), Some(&socket));
    assert_eq!(options.get_port().to_string(), env::var("PGPORT").unwrap());
    let one = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(2))
        .connect_with(options.as_ref().clone())
        .await
        .unwrap();
    assert_eq!(one.connect_options().get_socket(), Some(&socket));

    let (owner, domain) = support::seed(p).await;
    let target = support::actor(p).await;
    let add = |request| add_member(&one, owner, "add", domain, target, request);
    let first = add("first").await.unwrap();
    assert_eq!(
        first,
        json!({"domainId":domain,"principalId":target,
                             "role":"DOMAIN_MEMBER","outcome":"added"})
    );
    let before = facts(p, domain, owner, target).await;
    assert_eq!(before["binding"]["enabled"], true);
    assert_eq!(before["receipt"]["receipt_status"], "COMPLETED");
    assert_eq!(before["receipt"]["response_status"], 200);
    assert_eq!(before["receipt"]["response_body"], first);
    assert_eq!(before["receipt"]["idempotency_key"], "add");
    assert_eq!(before["audit"]["action"], "member_added");
    assert_eq!(add("same-key").await.unwrap(), first);
    assert_eq!(facts(p, domain, owner, target).await, before);

    let worker: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&one)
        .await
        .unwrap();
    let mut revoker = p.begin().await.unwrap();
    let holder: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *revoker)
        .await
        .unwrap();
    assert_ne!(worker, holder);
    sqlx::query("SELECT workflow_m5_writer(NULL)")
        .execute(&mut *revoker)
        .await
        .unwrap();
    let remove = remove_member(&one, owner, "remove", domain, target, "after-revoke");
    tokio::pin!(remove);
    tokio::select! {
        result=&mut remove=>panic!("remove skipped authority fence: {result:?}"),
        ()=blocked(p,holder,worker)=>{}
    }
    // Only invalidate the old owner's role after observing the command at
    // the global shared barrier. A stale pre-barrier check would allow removal.
    let changed = sqlx::query(
        "UPDATE domain_role_bindings SET enabled=false,disabled_at=clock_timestamp()
         WHERE domain_id=$1 AND principal_id=$2 AND role_key='DOMAIN_OWNER' AND enabled",
    )
    .bind(domain)
    .bind(owner)
    .execute(&mut *revoker)
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    revoker.commit().await.unwrap();
    assert_eq!(remove.await, Err(DomainMembershipError::NotDomainOwner));
    assert_eq!(facts(&one, domain, owner, target).await, before);
    one.close().await;
    println!(
        "membership one-connection add/replay and removal after observed owner revocation PASS"
    );
}

// Require the exact physical worker backend, lock tag and blocking writer.
async fn blocked(p: &PgPool, holder: i32, worker: i32) {
    timeout(Duration::from_secs(4), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM pg_locks h JOIN pg_locks w
                     USING (locktype,database,classid,objid,objsubid)
                 WHERE h.pid=$1 AND w.pid=$2 AND h.locktype='advisory'
                   AND h.classid=51303 AND h.objid=1 AND h.objsubid=2
                   AND h.mode='ExclusiveLock' AND h.granted
                   AND w.mode='ShareLock' AND NOT w.granted
                   AND h.pid=ANY(pg_blocking_pids(w.pid)))",
            )
            .bind(holder)
            .bind(worker)
            .fetch_one(p)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("remove never waited on the revoker's global publication lock");
}

// Scalar subqueries also fail if a second receipt or membership audit appears.
async fn facts(p: &PgPool, domain: Uuid, owner: Uuid, target: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'binding',(SELECT to_jsonb(b) FROM domain_role_bindings b
                WHERE domain_id=$1 AND principal_id=$3 AND role_key='DOMAIN_MEMBER'),
            'receipt',(SELECT to_jsonb(r) FROM workflow_command_receipts r WHERE principal_id=$2),
            'audit',(SELECT to_jsonb(a) FROM workflow_security_audits a
                WHERE principal_id=$2 AND resource_type='DOMAIN_MEMBERSHIP'))",
    )
    .bind(domain)
    .bind(owner)
    .bind(target)
    .fetch_one(p)
    .await
    .unwrap()
}

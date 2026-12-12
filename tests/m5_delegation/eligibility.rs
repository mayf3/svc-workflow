//! CTR-A48-002. Restoring exactly the same facts cannot revive an earlier
//! grant. Exercise each change through actual isolated storage and mTLS.
use super::*;

async fn generation(s: &FixtureState) -> i64 {
    sqlx::query_scalar("SELECT eligibility_epoch FROM workflow_m5_epochs WHERE domain_id=$1")
        .bind(s.f.domain)
        .fetch_one(&s.pool)
        .await
        .unwrap()
}

pub(super) async fn run(s: &FixtureState) {
    let before = business(s).await;
    let mut current = s.disclosure(SUMMARY, 300).await;
    let principal = "UPDATE principals SET enabled=$2 WHERE principal_id=$1";
    for (statement,target,actor) in [
        ("UPDATE domains SET enabled=$2 WHERE domain_id=$1",s.f.domain,s.f.agent),
        (principal,s.f.agent,s.f.agent),
        (principal,s.f.outsider,s.f.outsider),
        (principal,s.f.owner,s.f.agent),
        ("UPDATE domain_role_bindings SET enabled=$2 WHERE principal_id=$1 AND role_key='DOMAIN_OWNER'",s.f.owner,s.f.agent),
    ] {
        let (original,_)=s.projection(current).await;
        let prior=generation(s).await;
        assert_eq!(sqlx::query(statement).bind(target).bind(false).execute(&s.pool).await.unwrap().rows_affected(),1);
        let inactive=generation(s).await;
        assert!(inactive>prior);
        let error=s.try_grant(actor,"fresh-read",s.instance,false).await.unwrap_err();
        assert_eq!(error.as_database_error().unwrap().code().as_deref(),Some("P0001"));
        assert_eq!(sqlx::query(statement).bind(target).bind(true).execute(&s.pool).await.unwrap().rows_affected(),1);
        let restored=generation(s).await;
        assert!(restored>inactive);
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM workflow_m5_current_grants WHERE domain_id=$1")
            .bind(s.f.domain).fetch_one(&s.pool).await.unwrap(),0);
        let reused=s.detail("snapshot-v1",current,s.instance,&s.issuer).send().await.unwrap();
        assert_eq!(reused.status(),403);
        assert!(!reused.headers().contains_key("workflow-m5-snapshot"));
        s.post(DECISIONS,&s.recipient,&original,403).await;

        let next=s.disclosure(SUMMARY,300).await;
        assert_ne!(next,current);
        assert_eq!(generation(s).await,restored);
        let (new,_)=s.projection(next).await;
        assert_eq!(s.post(DECISIONS,&s.recipient,&new,200).await["verdict"],"allowed");
        let mut old=original;
        old["correlation_id"]=json!(Uuid::new_v4());
        assert_eq!(s.post(DECISIONS,&s.recipient,&old,200).await["verdict"],"denied");
        current=next;
    }
    assert_eq!(business(s).await, before);
}

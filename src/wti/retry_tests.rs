use super::*;

#[test]
fn only_registered_fixture_can_request_the_rejection() {
    assert_eq!(TransportCase::default(), TransportCase::Normal);
    assert_eq!(
        serde_json::from_str::<TransportCase>(r#""FirstTransition""#).unwrap(),
        TransportCase::FirstTransition
    );
    for raw in ["true", "null", "1", r#""retry""#, r#""AllTransitions""#] {
        assert!(serde_json::from_str::<TransportCase>(raw).is_err());
    }
    assert!(classify::response(RESPONSE, 401, false, true, false, false).is_ok());
}

#[test]
fn physical_sends_need_fresh_identities_and_identical_operation() -> Result<()> {
    let first = json!({
        "actorPrincipalId":Uuid::new_v4(),"routeId":"POST /test","operationId":Uuid::new_v4(),
        "sender":"core","recipient":"svc","tenantId":"synthetic","environmentId":"lab",
        "rootSet":[[1]],"producerEpoch":"1","senderKey":["core","worker","1","1","0"],
        "inputDigest":bytes(b"{}"),"attemptOrdinal":"1","retryOf":null,
        "invocationId":Uuid::new_v4(),"launchId":Uuid::new_v4()
    });
    let mut next = first.clone();
    next["attemptOrdinal"] = json!("2");
    next["invocationId"] = json!(Uuid::new_v4());
    next["launchId"] = json!(Uuid::new_v4());
    next["retryOf"] = first["invocationId"].clone();
    next["senderKey"][3] = json!("9");
    check_pair(&first, &next)?;
    assert!(check_pair(&next, &first).is_err());
    for k in first.as_object().unwrap().keys() {
        let mut changed = next.clone();
        changed[k] = if next[k] == first[k] {
            Value::Null
        } else {
            first[k].clone()
        };
        assert!(check_pair(&first, &changed).is_err(), "{k}");
    }
    Ok(())
}

#[test]
fn native_binding_and_no_effect_evidence_are_checked_separately() -> Result<()> {
    let launch = Uuid::new_v4();
    let cfg = database::fixture();
    let c = &cfg.clients["assignee"];
    let vault = Vault::new()?;
    let packet = json!({"body":{"launchId":launch,"actorPrincipalId":c.principal_id,"routeId":"POST /test",
        "inputDigest":bytes(b"{}")}});
    let encrypted = vault.lock(
        &format!("entry:{launch}"),
        &encode(&json!({"packet":packet,"body":b64(b"{}")}))?,
    )?;
    let mut item = Entry {
        launch,
        encrypted,
        code: Some(401),
        decision: Some("REJECTED".into()),
        response_hash: Some(bytes(RESPONSE)),
        binding_hash: hash(&json!([
            hash(&packet)?,
            bytes(b"{}"),
            c.principal_id,
            c.client_id,
            "POST /test",
            "example",
            "application/json"
        ]))?,
        untouched: true,
    };
    assert_eq!(item.packet(&vault, c, "example")?, packet["body"]);
    assert!(item.packet(&vault, c, "other").is_err());
    assert!(item
        .packet(&vault, &cfg.clients["assignee2"], "example")
        .is_err());
    item.rejected()?;
    item.untouched = false;
    assert!(item.rejected().is_err());
    item.untouched = true;
    item.response_hash = Some(bytes(b"wrong"));
    assert!(item.rejected().is_err());
    item.response_hash = Some(bytes(RESPONSE));
    item.decision = Some("APPLIED".into());
    assert!(item.rejected().is_err());
    item.decision = Some("REJECTED".into());
    item.code = None;
    assert!(item.rejected().is_err());
    Ok(())
}

#[tokio::test]
async fn both_roles_observe_the_same_order_and_a_missing_outcome_never_counts_as_a_rejection(
) -> Result<()> {
    let cfg = database::fixture();
    let actor = cfg.clients["assignee"].principal_id;
    let db = database::Db::new(&cfg, now() + 120_000).await?;
    // Fresh synthetic ingress facts only. No business call, no controls
    // bypassed, and no inference about the rest of a cut from these rows.
    let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    for i in [1usize, 0, 2] {
        let l = ids[i];
        sqlx::query(
            "INSERT INTO wti.entry(launch,invocation,actor,route,handoff_hash,
                     sender_hash,binding_hash,input_hash,ordinal)
                     VALUES($1,$2,$3,'POST /test',$4,$4,'test','test',$5)",
        )
        .bind(l)
        .bind(Uuid::new_v4())
        .bind(actor)
        .bind(l.to_string())
        .bind(i as i64 + 1)
        .execute(&db.append)
        .await?;
        sqlx::query("INSERT INTO wti.payload VALUES($1,$2)")
            .bind(l)
            .bind([0u8].as_slice())
            .execute(&db.append)
            .await?;
    }
    sqlx::query("INSERT INTO wti.outcome VALUES($1,401,'REJECTED',$2,clock_timestamp())")
        .bind(ids[0])
        .bind(bytes(RESPONSE))
        .execute(&db.append)
        .await?;
    for pool in [&db.append, &db.verify] {
        let mut tx = pool.begin().await?;
        let rows = entries(&mut tx, actor, "POST /test").await?;
        assert_eq!(rows.iter().map(|r| r.launch).collect::<Vec<_>>(), ids);
        rows[0].rejected()?;
        assert!(rows[1].rejected().is_err());
        assert!(
            entries(&mut tx, cfg.clients["assignee2"].principal_id, "POST /test")
                .await?
                .is_empty()
        );
        assert!(entries(&mut tx, actor, "GET /test").await?.is_empty());
        tx.rollback().await?;
    }
    Ok(())
}

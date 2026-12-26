use super::*;

#[test]
fn census_matches_wire_for_empty_inline_and_detached_events() -> Result<()> {
    let catalog = json!({"producers":[
        {"streamId":"work","writerEpoch":"1"},
        {"streamId":"empty","writerEpoch":"1"}
    ]});
    let mut events = Vec::new();
    for seq in 1..=11 {
        let data = vec![b'x'; if seq == 10 { 520_000 } else { 3 }];
        events.push(json!({
          "eventKey":["svc","work","1",seq.to_string(),"0"],
          "objects":[facts::raw("TEST",&data,now()+60_000)]
        }));
    }
    let native = BTreeMap::from([("work".to_owned(), events), ("empty".to_owned(), vec![])]);
    let expected = census::from_verified(&catalog, &native)?;
    assert_eq!(expected[0]["count"], "11");
    assert_eq!(expected[1]["count"], "0");
    assert_eq!(expected[1]["membersDigest"], hash(&json!([]))?);
    let mut emitted = native.clone();
    let sid = Uuid::new_v4();
    let mut wire = Pages::new();
    let mut parts = vec![];
    for stream in ["work", "empty"] {
        parts.push(pages(
            sid,
            emitted.get_mut(stream).unwrap(),
            stream,
            &None,
            &mut wire,
        )?);
    }
    let expected = Value::Array(expected);
    census::compare(&expected, &parts)?;
    // No mutations, bytes or transport cursors entered the control commitment.
    assert!(native["work"][9]["objects"][0]["chunkMap"][0]["data"].is_string());
    assert!(emitted["work"][9]["objects"][0]["chunkMap"][0]["data"].is_null());
    assert_eq!(native["work"][0], emitted["work"][0]);
    for row in expected.as_array().unwrap() {
        fields(row, "streamId writerEpoch count membersDigest")?;
    }
    for row in &parts {
        let mut pairs = Vec::new();
        let mut cursor = &row["cursor"];
        while let Some(c) = cursor.as_str() {
            let p = &wire[c];
            for event in p["items"].as_array().unwrap() {
                pairs.push(json!([event["eventKey"], hash(event)?]));
            }
            cursor = &p["nextCursor"];
        }
        assert_eq!(hash(&Value::Array(pairs))?, row["membersDigest"]);
    }
    assert!(census::compare(&expected, &parts[..1]).is_err());
    parts[0]["membersDigest"] = parts[1]["membersDigest"].clone();
    assert!(census::compare(&expected, &parts).is_err());
    let mut out_of_order = native.clone();
    out_of_order.get_mut("work").unwrap().swap(1, 9);
    assert!(census::from_verified(&catalog, &out_of_order).is_err());
    Ok(())
}

#[tokio::test]
async fn next_cut_advances_every_stream_and_rejects_a_mixed_or_forked_tip() -> Result<()> {
    let db = database::Db::new(&database::fixture(), now() + 90_000).await?;
    let mut rows = vec![json!({"previousSealDigest":null}); database::PRODUCERS.len()];
    for sequence in 0..2 {
        let mut tx = db.reader.begin().await?;
        let prior = previous(&mut tx).await?;
        same_predecessor(&rows, &prior)?;
        if sequence > 0 {
            let mut mixed = rows.clone();
            mixed.last_mut().unwrap()["previousSealDigest"] = Value::Null;
            assert!(same_predecessor(&mixed, &prior).is_err());
        }
        let barrier = Uuid::new_v4();
        let digest = hash(&json!(["relational-test", sequence]))?;
        sqlx::query("INSERT INTO wti.snapshot VALUES($1,gen_random_uuid(),'scope',$2,'manifest',$3,''::bytea)")
          .bind(barrier).bind(now()+60_000).bind(&prior).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO wti.seal(barrier,vector,digest,closure,data,prior) VALUES($1,'v',$2,'c',''::bytea,$3)")
          .bind(barrier).bind(&digest).bind(&prior).execute(&mut *tx).await?;
        tx.commit().await?;
        let mut tx = db.verify.begin().await?;
        let next = previous(&mut tx).await?;
        assert_eq!(next.as_ref(), Some(&digest));
        assert!(same_predecessor(&rows, &next).is_err());
        tx.commit().await?;
        for row in &mut rows {
            row["previousSealDigest"] = json!(digest);
        }
    }
    let fork = Uuid::new_v4();
    sqlx::query("INSERT INTO wti.snapshot VALUES($1,gen_random_uuid(),'scope',$2,'manifest',NULL,''::bytea)")
       .bind(fork).bind(now()+60_000).execute(&db.reader).await?;
    assert!(sqlx::query(
        "INSERT INTO wti.seal(barrier,vector,digest,closure,data,prior)
        VALUES($1,'v','fork','c',''::bytea,NULL)"
    )
    .bind(fork)
    .execute(&db.reader)
    .await
    .is_err());
    Ok(())
}

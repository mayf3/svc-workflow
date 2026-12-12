//! M5LedgerCases.vectors: 15 projection rows, 22 observations. The separate
//! delayed host-commit vector belongs to the delivery transport suite.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Default)]
struct Trace {
    fields: BTreeMap<String, String>,
    input: BTreeMap<String, Value>,
}

impl Trace {
    fn observe(&mut self, name: &str, input: Value, values: Value) {
        assert!(self.input.insert(name.to_owned(), input).is_none());
        for (k, v) in values.as_object().unwrap() {
            assert!(self
                .fields
                .insert(format!("ledger.{name}.{k}"), v.to_string())
                .is_none());
        }
    }

    fn compare(self) {
        // Read expectations only after the independent observations are complete.
        let bytes =
            std::fs::read(std::env::var_os("M5_VECTORS").expect("frozen M5DistributedOracle.emit"))
                .unwrap();
        let digest = hex::encode(Sha256::digest(&bytes));
        assert_eq!(
            digest,
            "686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da"
        );
        let mut model = BTreeMap::new();
        for row in std::str::from_utf8(&bytes)
            .unwrap()
            .lines()
            .filter(|l| l.starts_with("ledger."))
        {
            let columns = row.split('\t').collect::<Vec<_>>();
            assert_eq!(columns.len(), 3);
            assert!(model
                .insert(
                    format!("{}.{}", columns[0], columns[1]),
                    columns[2].to_owned()
                )
                .is_none());
        }
        let mut differences = vec![];
        for k in model.keys().chain(self.fields.keys()) {
            if model.get(k) != self.fields.get(k) && !differences.contains(&k) {
                differences.push(k);
            }
        }
        super::super::support::persist_probe(
            "ledger-vectors",
            &json!({
                "oracle_sha256":digest,"input":self.input,"model":model,"observed":self.fields,"differences":differences
            }),
        );
        assert_eq!(self.input.len(), 15);
        for (k, v) in &self.fields {
            let (case, field) = k.rsplit_once('.').unwrap();
            println!("{case}\t{field}\t{v}");
        }
        assert_eq!(self.fields.len(), 22);
        assert_eq!(self.fields, model);
        println!(
            "M5LedgerCases.vectors ledger.* IMPLEMENTATION_CONFORMANT: 15/15 cases, 22/22 fields"
        );
    }
}

async fn pair_race(s: &FixtureState, tr: &mut Trace, name: &str, pair: (Uuid, Uuid)) {
    let (mut a, mut b) = pair_jobs(s, 2, "split", pair).await;
    match name {
        "sameRequest" => a = b,
        "alias" => {
            b.source = Uuid::new_v4();
            source(s, b).await;
        }
        "twoRoots" | "sharedRef" => b = pair_jobs(s, 2, "split", pair).await.1,
        _ => {}
    }
    let left = match name {
        "nullRef" => None,
        _ => Some("shared-source"),
    };
    let right = if name == "twoRoots" {
        Some("second-source")
    } else {
        left
    };
    let p = order(s, a, left, None).await;
    let mut q = if name == "sameRequest" {
        p.clone()
    } else {
        order(s, b, right, None).await
    };
    q["request_id"] = json!(Uuid::new_v4());
    let (x, y) = tokio::join!(call(s, &p, false), call(s, &q, true));
    for r in [&x, &y] {
        assert!(matches!(r.0, 200 | 202 | 409), "{name} {r:?}");
    }
    let roots = [a.root, b.root];
    let (active,distinct,commands,refs):(i64,i64,i64,i64)=sqlx::query_as(
        "SELECT count(*),count(DISTINCT g.root_id),count(DISTINCT e.command_id),count(DISTINCT i.external_reference)
         FROM m5r_generations g JOIN m5r_liveness l USING(instance_id)
           JOIN workflow_instances i ON i.workflow_instance_id=g.instance_id
           JOIN workflow_events e ON e.workflow_instance_id=g.instance_id AND e.command_id=g.create_command
         WHERE g.root_id=ANY($1) AND g.active AND l.active AND e.event_type='INSTANCE_CREATED'")
        .bind(roots.as_slice()).fetch_one(&s.pool).await.unwrap();
    assert_eq!(commands, active);
    assert_eq!(refs, active);
    assert_eq!(
        x.1["created_delta"].as_i64().unwrap_or(0) + y.1["created_delta"].as_i64().unwrap_or(0),
        active
    );
    assert_eq!(balance(s, a).await, (1, 0, 2, 1));
    assert_eq!(balance(s, b).await, (1, 0, 2, 1));
    tr.observe(
        name,
        json!({"a":p,"b":q,"refs":[left,right],"roots":roots,"outcomes":[x,y]}),
        json!({"active":active,"distinctRoots":distinct}),
    );
}

async fn lookup(s: &FixtureState, j: Job, gen: i64) -> (Value, u16, Value) {
    let mut q = envelope(s, j, "lookup");
    q["expected_generation"] = json!(gen);
    let (status, body) = call(s, &q, true).await;
    (q, status, body)
}

#[tokio::test]
async fn ledger_model_against_real_service() {
    let mut tr = Trace::default();
    let s = &setup().await;
    provision(s).await;
    let pair = publish_pair(s, "split", false).await;
    let compatible = publish_pair(s, "aligned", true).await;
    enable(s).await;
    let later_unregistered: Uuid = sqlx::query_scalar(
        "SELECT definition_version_id FROM workflow_definition_versions
         WHERE workflow_definition_id=(SELECT family FROM m5r_versions WHERE version_id=$1)
           AND version_number=5 AND version_status='PUBLISHED'",
    )
    .bind(pair.0)
    .fetch_one(&s.pool)
    .await
    .unwrap();
    // The family was enrolled at version 4. Native calls cannot use a
    // version added later to evade the permit, even before its own approval.
    for v in [pair.0, later_unregistered, pair.1] {
        let error = native_create(s, v, &Uuid::new_v4().to_string(), None, json!({}))
            .await
            .unwrap_err();
        assert!(
            error.contains("missing bound repair reservation"),
            "{error}"
        );
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM workflow_instances")
            .fetch_one(&s.pool)
            .await
            .unwrap(),
        0
    );

    // Per-root budget is shared even where the kinds map to different
    // Definitions, and conflicts are not decided by reference equality.
    let a = job(s, 1).await;
    let b = Job {
        kind: "split",
        version: pair.1,
        ..a
    };
    authorize(s, b).await;
    let left = order(s, a, None, None).await;
    let right = order(s, b, None, None).await;
    let (one, two) = tokio::join!(call(s, &left, false), call(s, &right, true));
    let mut statuses = [one.0, two.0];
    statuses.sort();
    assert_eq!(statuses, [200, 409], "{one:?} {two:?}");
    assert_eq!(balance(s, a).await, (1, 0, 1, 1));
    let unspent_kind = if one.0 == 200 { b } else { a };
    let excess = order(s, unspent_kind, None, None).await;
    send(s, &excess, 422, "REJECTED").await;
    assert_eq!(balance(s, a).await, (1, 0, 1, 1));

    for name in [
        "sameRef",
        "sameRequest",
        "alias",
        "nullRef",
        "twoRoots",
        "sharedRef",
    ] {
        pair_race(s, &mut tr, name, pair).await;
    }

    // The same version numbers are approved independently in two families.
    for (name, kind, versions) in [
        ("compatible", "aligned", compatible),
        ("incompatible", "split", pair),
    ] {
        let (old, new) = pair_jobs(s, 3, kind, versions).await;
        let first = create(s, old, None).await;
        settle(s, first).await;
        let second = create(s, old, Some(first)).await;
        let (q, status, b) = lookup(s, new, 2).await;
        if name == "compatible" {
            assert_eq!(status, 200);
            assert_eq!(uuid(&b["instance_id"]), second);
        } else {
            assert_eq!(status, 409);
            assert_eq!(b["decision"], "NEEDS_RECONCILIATION");
            let ordinary = order(s, new, None, None).await;
            send(s, &ordinary, 409, "NEEDS_RECONCILIATION").await;
        }
        assert_eq!(balance(s, new).await, (2, 0, 3, 1));
        tr.observe(
            name,
            json!({"query":q,"versions":versions,"live_v4":second,"reply":b}),
            json!({"reuse":b["decision"]=="REUSED"}),
        );
    }

    let (old, new) = pair_jobs(s, 3, "split", pair).await;
    let first = create(s, old, None).await;
    settle(s, first).await;
    let second = create(s, new, Some(first)).await;
    assert_ne!(first, second);
    let mut prior_tick = 0;
    for name in ["identical", "clock", "history"] {
        let tick: i64 =
            sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp())*1000000)::bigint")
                .fetch_one(&s.pool)
                .await
                .unwrap();
        assert!(tick > prior_tick);
        prior_tick = tick;
        let (q, code, b) = lookup(s, new, 2).await;
        assert_eq!(code, 200, "{b}");
        let selected = uuid(&b["instance_id"]);
        let mut obs = json!({"reuse":b["decision"]=="REUSED" && selected==second});
        if name == "history" {
            obs["pickedRetired"] = json!(selected == first);
        }
        tr.observe(
            name,
            json!({"query":q,"observed_at":tick,"retired":first,"active":second,"reply":b}),
            obs,
        );
    }
    let (q, code, b) = lookup(s, new, 3).await;
    assert_eq!(code, 409);
    tr.observe(
        "stale",
        json!({"query":q,"reply":b}),
        json!({"reuse":b["decision"]=="REUSED"}),
    );
    let foreign = pair_jobs(s, 2, "split", pair).await.1;
    let (q, code, b) = lookup(s, foreign, 0).await;
    assert_eq!(code, 200);
    assert_eq!(b["decision"], "ABSENT");
    tr.observe(
        "foreign",
        json!({"query":q,"reply":b}),
        json!({"reuse":b["decision"]=="REUSED"}),
    );

    // The first receipt covers its pre-cancel state only. Reattest at the
    // retired coordinates before a new admission after terminal generation 2.
    settle(s, first).await;
    terminal(s, second).await;
    let q = order(s, new, None, None).await;
    send(s, &q, 409, "REJECTED").await;
    settle(s, second).await;
    let third = create(s, new, None).await;
    let gen = coordinates(s, new).await["generation_high_water"]
        .as_i64()
        .unwrap();
    let (_, _, _, active) = balance(s, new).await;
    tr.observe(
        "terminal",
        json!({"retired":[first,second],"created":third,"generation":gen}),
        json!({"admitted":gen==3 && active==1 && third!=second}),
    );

    let (old, new) = pair_jobs(s, 3, "split", pair).await;
    let first = create(s, old, None).await;
    settle(s, first).await;
    let live = create(s, old, Some(first)).await;
    settle(s, first).await;
    settle(s, live).await;
    let q = order(s, new, None, Some(live)).await;
    let result = races::rollback_at(s, live, &q, "activated").await;
    let (_, _, _, active) = balance(s, new).await;
    tr.observe(
        "split",
        json!({"query":q,"reply":result,"retained":live}),
        json!({"active":active}),
    );
    tr.compare();
}

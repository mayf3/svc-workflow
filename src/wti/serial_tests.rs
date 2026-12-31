use super::*;

#[test]
fn profile_is_opt_in_and_exact() {
    let mut cfg = database::fixture();
    assert!(!cfg.serial());
    assert_eq!(cfg.assignees(), &["assignee", "assignee2"]);
    cfg.clients.remove("assignee2");
    assert_eq!(cfg.assignees(), &["assignee"]);
    cfg.fixture = serde_json::from_str("\"SerialFive\"").unwrap();
    assert_eq!(cfg.assignees().len(), 5);
    assert_eq!(cfg.assignees()[4], "assignee5");
    assert!(serde_json::from_str::<Fixture>("\"serialfive\"").is_err());
}

#[test]
fn control_rejects_unknown_fields_missing_bindings_and_expiry() {
    let digest = bytes(b"fixture");
    let pin = json!({"op":"pin","launchId":id(),"operationId":id(),
        "expiresAt":"60001","definitionDigest":digest,"inputDigest":digest,
        "handoffDigest":digest,"bindingDigest":digest});
    let parse = |v: &Value| Approval::parse(v, &digest, 1, 100_000);
    assert!(parse(&pin).is_ok());
    for (key, value) in [
        ("extra", json!(1)),
        ("definitionDigest", json!(bytes(b"other"))),
        ("operationId", json!("")),
        ("launchId", json!(Uuid::nil())),
        ("handoffDigest", json!("missing")),
        ("bindingDigest", Value::Null),
        ("expiresAt", json!("1")),
        ("expiresAt", json!("60002")),
    ] {
        let mut changed = pin.clone();
        changed[key] = value;
        assert!(parse(&changed).is_err());
    }
    assert!(Approval::parse(&pin, &digest, 1, 60_000).is_err());
}

#[test]
fn only_a_bounded_synthetic_return_is_classified_on_the_return_edge() {
    let edges: Vec<_> = (0..11).map(|_| Uuid::new_v4()).collect();
    let classify = |v: &Value, allowed: &[Uuid]| {
        classify::input(
            &serde_json::to_vec(v).unwrap(),
            false,
            false,
            Uuid::new_v4(),
            Uuid::new_v4(),
            allowed,
        )
    };
    let mut body = json!({"transitionDefinitionId":edges[5],"expectedWorkflowStateVersion":5,
        "submissionPayload":{"rootCauseNodeVisitId":id(),"reasonCode":"NEEDS_REVISION","reason":"synthetic review"}});
    assert!(classify(&body, &edges));
    assert!(!classify(&body, &edges[4..6]));
    body["transitionDefinitionId"] = json!(edges[1]);
    assert!(!classify(&body, &edges));
    body["transitionDefinitionId"] = json!(edges[5]);
    body["submissionPayload"]["reason"] = json!("unapproved");
    assert!(!classify(&body, &edges));
    body["submissionPayload"] = json!({"result":"ok"});
    assert!(!classify(&body, &edges));
    body["transitionDefinitionId"] = json!(edges[4]);
    assert!(classify(&body, &edges));
}

#[test]
fn measured_binding_agrees_with_an_independent_control_commitment() {
    let principal = PrincipalId(Uuid::new_v4());
    let packet = b"synthetic";
    let input = b"{}";
    let digest = hash(&json!([
        bytes(packet),
        bytes(input),
        principal,
        "mc_client",
        CREATE,
        "example",
        "application/json"
    ]))
    .unwrap();
    let expected = NativeBinding::isolated_commitment(
        principal,
        "mc_client",
        &bytes(packet),
        &bytes(input),
        &digest,
    )
    .unwrap();
    let observed = |key| {
        NativeBinding::capture(
            principal,
            "mc_client",
            packet,
            input,
            key,
            "application/json",
        )
        .unwrap()
    };
    assert!(observed("example") == expected);
    assert!(observed("other") != expected);
}

#[test]
fn author_review_has_two_clients_five_slots_and_a_native_reviewer_check() -> Result<()> {
    let mut cfg = database::fixture();
    assert_eq!(cfg.task_owners(), cfg.assignees());
    cfg.fixture = Fixture::SerialFive;
    assert_eq!(cfg.task_owners(), &ROLES);
    assert!(cfg.task_metadata("verify").is_none());
    cfg.fixture = serde_json::from_str("\"AuthorReview\"")?;
    assert!(cfg.serial());
    assert_eq!(cfg.assignees(), &["assignee", "assignee2"]);
    assert_eq!(
        cfg.task_owners(),
        &["assignee", "assignee", "assignee", "assignee", "assignee2"]
    );
    assert_eq!(
        cfg.task_metadata(NODES[4]),
        Some(json!({"sod_must_differ_from":"submitter_principal_id"}))
    );
    assert!(NODES[..4]
        .iter()
        .all(|key| cfg.task_metadata(key).is_none()));
    Ok(())
}

#[test]
fn author_review_requires_two_distinct_registered_actors_and_no_extra_grants() -> Result<()> {
    let mut cfg = database::fixture();
    cfg.fixture = Fixture::AuthorReview;
    cfg.parent_pid = unsafe { libc::getppid() };
    cfg.purpose = "workflow-debug".into();
    cfg.recipient = "managed-reader".into();
    cfg.issuer = "auth-service".into();
    // No server or fixed deployment address. Generate three distinct URLs
    // solely to exercise the profile validator.
    let base = 49_152 + rand::random::<u16>() % 16_380;
    let origin = |port| format!("https://{}:{port}", std::net::Ipv4Addr::LOCALHOST);
    cfg.origin = origin(base);
    cfg.directory_origin = origin(base + 1);
    cfg.core_origin = origin(base + 2);
    cfg.jwks_url = format!("{}/.well-known/jwks.json", cfg.origin);
    for role in ["forum", "kick", "admission"] {
        cfg.clients.get_mut(role).unwrap().secret = Some(format!("synthetic-{role}"));
    }
    for purpose in ["HANDOFF", "REQUEST"] {
        cfg.core_keys.insert(
            purpose.into(),
            serde_json::from_value(Signer::new(purpose)?.public())?,
        );
    }
    cfg.validate()?;
    cfg.transport_case = retry::TransportCase::FirstTransition;
    assert!(cfg.validate().is_err());
    cfg.transport_case = retry::TransportCase::Normal;
    let review = cfg.clients.remove("assignee2").unwrap();
    assert!(cfg.validate().is_err());
    cfg.clients.insert("assignee2".into(), review);
    let extra = Client {
        principal_id: Uuid::new_v4(),
        client_id: "mc_extra".into(),
        agent_id: Some("agt_extra".into()),
        secret: None,
    };
    cfg.clients.insert("assignee3".into(), extra);
    assert!(cfg.validate().is_err());
    cfg.clients.remove("assignee3");
    cfg.validate()?;
    let principal = cfg.clients["assignee"].principal_id;
    cfg.clients.get_mut("assignee2").unwrap().principal_id = principal;
    assert!(cfg.validate().is_err());
    Ok(())
}

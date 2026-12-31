use super::{Decision::*, *};

const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BODY: &[u8] = b"{}";
const PACKET: &[u8] = br#"{"kind":"synthetic"}"#;

fn measured(
    actor: u128,
    client: &'static str,
    key: &str,
    content_type: &str,
) -> Option<NativeBinding<'static>> {
    NativeBinding::capture(
        PrincipalId(Uuid::from_u128(actor)),
        client,
        PACKET,
        BODY,
        key,
        content_type,
    )
}

fn approved() -> NativeBinding<'static> {
    measured(4, "client-A", "synthetic-first", "application/json").unwrap()
}

fn at(s: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(s, 0).unwrap()
}

fn pin() -> Pin<'static> {
    Pin {
        approved: approved(),
        target: Target {
            deployment: "local-test",
            tenant: "synthetic",
            environment: "unit",
            domain: DomainId(Uuid::from_u128(1)),
            version_id: DefinitionVersionId(Uuid::from_u128(2)),
            key: "example",
            version: 1,
            digest: Some(DIGEST),
        },
        policy_epoch: 2,
        writer_epoch: 3,
        writer: "example-writer",
        sender: "core",
        recipient: "svc",
        purpose: "example-create",
        intent: "synthetic-first",
        launch: Uuid::from_u128(3),
        input_digest: "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a",
        deadline: at(30),
    }
}

fn handoff() -> VerifiedCreate<'static> {
    VerifiedCreate {
        binding: pin(),
        observed: approved(),
        route: "POST /internal/v1/workflow-instances",
        signed_envelope: PACKET,
        input: BODY,
        valid_from: at(5),
        valid_until: at(25),
    }
}

fn ordinary(policy: Policy<'_>, target: Option<Target<'_>>) -> Decision {
    decide(
        policy,
        target,
        Ingress::Ordinary,
        Authority::NotRequested,
        Reservation::Clear,
        at(10),
    )
}

fn protected(proof: &VerifiedCreate<'_>, slot: Reservation<'_>) -> Decision {
    let p = pin();
    decide(
        Policy::Single(&p),
        Some(p.target),
        Ingress::Verified(proof),
        Authority::Current(&p),
        slot,
        at(10),
    )
}

#[test]
fn authoritative_off_is_transparent_only_for_ordinary_unbound_creates() {
    let p = pin();
    assert_eq!(ordinary(Policy::default(), None), ContinueNativeChecks);
    assert_eq!(ordinary(Policy::Unknown, None), Stop);
    for ingress in [Ingress::Unverified, Ingress::Verified(&handoff())] {
        assert_eq!(
            decide(
                Policy::Off,
                Some(p.target),
                ingress,
                Authority::Current(&p),
                Reservation::Clear,
                at(10)
            ),
            Stop
        );
    }
    for slot in [Reservation::Unknown, Reservation::Occupied(&handoff())] {
        assert_eq!(
            decide(
                Policy::Off,
                None,
                Ingress::Ordinary,
                Authority::NotRequested,
                slot,
                at(10)
            ),
            Stop
        );
    }
}

#[test]
fn ordinary_disjoint_targets_keep_native_checks_but_stripping_proof_cannot_bypass() {
    let p = pin();
    let t = p.target;
    let other = DefinitionVersionId(Uuid::from_u128(22));
    for target in [
        Target {
            version_id: other,
            version: 2,
            digest: None,
            ..t
        },
        Target {
            version_id: other,
            domain: DomainId(Uuid::from_u128(11)),
            ..t
        },
    ] {
        assert_eq!(
            ordinary(Policy::Single(&p), Some(target)),
            ContinueNativeChecks
        );
        assert_eq!(
            decide(
                Policy::Single(&p),
                Some(target),
                Ingress::Unverified,
                Authority::Unknown,
                Reservation::Clear,
                at(10)
            ),
            Stop
        );
    }
    assert_eq!(ordinary(Policy::Single(&p), None), Stop);
    for target in [
        t,
        Target { digest: None, ..t },
        Target {
            digest: Some("drift"),
            ..t
        },
        Target {
            version_id: other,
            ..t
        },
        Target { key: "drift", ..t },
        Target {
            domain: DomainId(Uuid::from_u128(11)),
            ..t
        },
        Target { version: 2, ..t },
        Target {
            tenant: "other",
            ..t
        },
        Target {
            environment: "other",
            ..t
        },
        Target {
            deployment: "other",
            ..t
        },
    ] {
        assert_eq!(ordinary(Policy::Single(&p), Some(target)), Stop);
    }
}

#[test]
fn only_exact_handoff_can_request_a_reservation() {
    let p = pin();
    let proof = handoff();
    assert_eq!(protected(&proof, Reservation::Clear), RequireReservation);
    for binding in [
        Pin {
            writer: "other",
            ..p
        },
        Pin {
            writer_epoch: 4,
            ..p
        },
        Pin {
            policy_epoch: 3,
            ..p
        },
        Pin {
            sender: "other",
            ..p
        },
        Pin {
            recipient: "other",
            ..p
        },
        Pin {
            purpose: "other",
            ..p
        },
        Pin {
            intent: "second",
            ..p
        },
        Pin {
            launch: Uuid::from_u128(42),
            ..p
        },
        Pin {
            deadline: at(31),
            ..p
        },
    ] {
        assert_eq!(
            protected(
                &VerifiedCreate {
                    binding,
                    ..handoff()
                },
                Reservation::Clear
            ),
            Stop
        );
    }
    for invalid in [
        VerifiedCreate {
            signed_envelope: b"",
            ..handoff()
        },
        VerifiedCreate {
            input: b"{ }",
            ..handoff()
        },
        VerifiedCreate {
            route: "POST /other",
            ..handoff()
        },
        VerifiedCreate {
            valid_until: at(10),
            ..handoff()
        },
        VerifiedCreate {
            valid_from: at(11),
            ..handoff()
        },
    ] {
        assert_eq!(protected(&invalid, Reservation::Clear), Stop);
    }
}

#[test]
fn unknown_denied_or_stale_writer_authority_stops_selected_creates() {
    let p = pin();
    let stale = Pin {
        writer_epoch: 1,
        ..p
    };
    for auth in [
        Authority::Unknown,
        Authority::Denied,
        Authority::Current(&stale),
    ] {
        assert_eq!(
            decide(
                Policy::Single(&p),
                Some(p.target),
                Ingress::Verified(&handoff()),
                auth,
                Reservation::Clear,
                at(10)
            ),
            Stop
        );
    }
}

#[test]
fn even_fully_matching_inputs_cannot_enable_invalid_policy() {
    let p = pin();
    let t = p.target;
    for invalid in [
        Pin {
            target: Target { digest: None, ..t },
            ..p
        },
        Pin {
            target: Target {
                digest: Some("x"),
                ..t
            },
            ..p
        },
        Pin {
            target: Target { key: "latest", ..t },
            ..p
        },
        Pin {
            target: Target { key: "a,b", ..t },
            ..p
        },
        Pin {
            target: Target { tenant: "*", ..t },
            ..p
        },
        Pin {
            target: Target { version: 0, ..t },
            ..p
        },
        Pin {
            target: Target {
                domain: DomainId(Uuid::nil()),
                ..t
            },
            ..p
        },
        Pin {
            target: Target {
                version_id: DefinitionVersionId(Uuid::nil()),
                ..t
            },
            ..p
        },
        Pin {
            policy_epoch: 0,
            ..p
        },
        Pin {
            writer_epoch: 0,
            ..p
        },
        Pin {
            launch: Uuid::nil(),
            ..p
        },
        Pin { intent: "", ..p },
        Pin {
            deadline: at(10),
            ..p
        },
    ] {
        let proof = VerifiedCreate {
            binding: invalid,
            ..handoff()
        };
        assert_eq!(
            decide(
                Policy::Single(&invalid),
                Some(invalid.target),
                Ingress::Verified(&proof),
                Authority::Current(&invalid),
                Reservation::Clear,
                at(10)
            ),
            Stop
        );
    }
}

#[test]
fn replay_never_grants_a_second_reservation() {
    let old = handoff();
    assert_eq!(protected(&handoff(), Reservation::Unknown), Stop);
    assert_eq!(
        protected(&handoff(), Reservation::Occupied(&old)),
        ReconcileOnly
    );
    for previous in [
        VerifiedCreate {
            input: b"{ }",
            ..handoff()
        },
        VerifiedCreate {
            signed_envelope: b"other-identity",
            ..handoff()
        },
        VerifiedCreate {
            binding: Pin {
                intent: "second",
                ..pin()
            },
            ..handoff()
        },
    ] {
        assert_eq!(
            protected(&handoff(), Reservation::Occupied(&previous)),
            Conflict
        );
    }
}

#[test]
fn no_loss_of_protection_evidence_can_fall_through_to_native() {
    let p = pin();
    let proof = handoff();
    for authority in [
        Authority::Unknown,
        Authority::Denied,
        Authority::Current(&p),
    ] {
        assert_eq!(
            decide(
                Policy::Off,
                None,
                Ingress::Ordinary,
                authority,
                Reservation::Clear,
                at(10)
            ),
            Stop
        );
    }
    for target in [
        None,
        Some(Target {
            digest: None,
            ..p.target
        }),
        Some(Target {
            domain: DomainId(Uuid::from_u128(11)),
            ..p.target
        }),
        Some(Target {
            version_id: DefinitionVersionId(Uuid::from_u128(12)),
            ..p.target
        }),
    ] {
        assert_eq!(
            decide(
                Policy::Single(&p),
                target,
                Ingress::Verified(&proof),
                Authority::Current(&p),
                Reservation::Clear,
                at(10)
            ),
            Stop
        );
    }
}

#[test]
fn disjoint_catalog_keys_are_native_literals_not_policy_selectors() {
    let p = pin();
    for key in ["年度 调研", "latest", "A,B", "*"] {
        let t = Target {
            domain: DomainId(Uuid::from_u128(11)),
            version_id: DefinitionVersionId(Uuid::from_u128(22)),
            key,
            ..p.target
        };
        assert_eq!(ordinary(Policy::Single(&p), Some(t)), ContinueNativeChecks);
        assert_eq!(
            ordinary(
                Policy::Single(&p),
                Some(Target {
                    domain: p.target.domain,
                    ..t
                })
            ),
            ContinueNativeChecks
        );
        assert_eq!(
            ordinary(
                Policy::Single(&p),
                Some(Target {
                    version_id: p.target.version_id,
                    ..t
                })
            ),
            Stop
        );
        let bad = Pin { target: t, ..p };
        assert_eq!(ordinary(Policy::Single(&bad), Some(p.target)), Stop);
    }
}

#[test]
fn exact_native_commitment_prevents_rebinding_or_false_replay() {
    // Independent synthetic SHA-256 vector over ingress.rs's canonical tuple.
    assert_eq!(
        hex::encode(approved().binding_hash),
        "f5b75967c747cf8b6f4770d3af0d2608f1a9a10e768fb6834442954bb4b43353"
    );
    let original = handoff();
    for observed in [
        measured(5, "client-A", "synthetic-first", "application/json"),
        measured(4, "client-B", "synthetic-first", "application/json"),
        measured(4, "client-A", "synthetic-other", "application/json"),
    ] {
        let proof = VerifiedCreate {
            observed: observed.unwrap(),
            ..handoff()
        };
        assert_eq!(protected(&proof, Reservation::Clear), Stop);
        assert_eq!(
            protected(&proof, Reservation::Occupied(&original)),
            Conflict
        );
    }
    let altered = VerifiedCreate {
        signed_envelope: b"changed",
        ..handoff()
    };
    assert_eq!(protected(&altered, Reservation::Clear), Stop);
}

#[test]
fn invalid_or_absent_native_inputs_cannot_construct_a_commitment() {
    for invalid in [
        measured(0, "client-A", "synthetic-first", "application/json"),
        measured(4, "", "synthetic-first", "application/json"),
        measured(4, "client-A", "", "application/json"),
        measured(4, "client-A", "synthetic first", "application/json"),
        measured(4, "client-A", &"x".repeat(129), "application/json"),
        measured(4, "client-A", "synthetic-first", ""),
        measured(4, "client-A", "synthetic-first", "text/plain"),
        measured(
            4,
            "client-A",
            "synthetic-first",
            "application/json; charset=utf-8",
        ),
    ] {
        assert!(invalid.is_none());
    }
}

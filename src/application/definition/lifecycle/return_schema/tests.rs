use super::*;
use serde_json::json;
use SemanticModelVersion::{Legacy, Minimal, VisitActivation};
use TransitionEffect::{Advance, Return, Terminate};

fn check(schema: Value) -> Assessment {
    assess(VisitActivation, Return, &Some(schema)).unwrap()
}

fn closed() -> Value {
    json!({
        "type":"object", "additionalProperties":false,
        "required":["rootCauseNodeVisitId","reason","reasonCode"],
        "properties":{
            "rootCauseNodeVisitId":{"type":"string","format":"uuid"},
            "reason":{"type":"string","minLength":1,"maxLength":320},
            "reasonCode":{"type":"string"}
        }
    })
}

#[test]
fn scope_is_a_conjunction_and_syntax_precedes_new_rules() {
    for model in [Legacy, Minimal, VisitActivation] {
        for effect in [Advance, Return, Terminate] {
            assert_eq!(
                assess(model, effect, &None).unwrap().classification,
                OutOfScope
            );
            for invalid in [
                json!({"properties":42}),
                json!({"$ref":"https://example.invalid/schema"}),
                json!({"properties":{"a":{"$dynamicRef":"file:///not-a-schema"}}}),
                json!({"type":"object","x-workflow-prerequisite-v1":true}),
            ] {
                let finding = assess(model, effect, &Some(invalid));
                if model == VisitActivation && effect == Return {
                    assert_eq!(finding.unwrap_err().code, "INVALID_SUBMISSION_SCHEMA");
                } else {
                    assert_eq!(finding.unwrap().classification, OutOfScope);
                }
            }
        }
    }
}

#[test]
fn root_language_is_closed_even_if_a_sample_happens_to_validate() {
    let mut schema = closed();
    schema["maxProperties"] = json!(3);
    assert_eq!(check(schema.clone()).classification, Compatible);
    schema["maxProperties"] = json!(2);
    assert_eq!(check(schema.clone()).classification, Incompatible);
    for policy in [
        json!({"mode":"reference-only","maxBytes":1}),
        json!({"mode":"reference-only"}),
        json!({"mode":"other"}),
        json!(null),
        json!(false),
    ] {
        schema["x-control-plane"] = policy;
        assert_eq!(check(schema.clone()).reason, "CONTROL_PLANE");
    }
    let mut ordinary = closed();
    ordinary["properties"]["x-control-plane"] = json!({"type":"string"});
    assert_eq!(check(ordinary).classification, Compatible);

    for unsupported in [
        json!({}),
        json!({"type":["object","string"]}),
        json!({"type":"object","allOf":[{}]}),
        json!({"type":"object","patternProperties":{".*":{}}}),
        json!({"type":"object","additionalProperties":{"type":"string"}}),
        json!({"type":"object","$defs":{"a":{}},"$ref":"#/$defs/a"}),
        json!({"type":"object","$schema":"https://json-schema.org/draft/2020-12/schema"}),
        json!({"type":"object","required":["unknown"]}),
        json!({"type":"object","properties":{"optional":{"type":"boolean"}}}),
    ] {
        assert_eq!(
            check(unsupported.clone()).classification,
            Unproven,
            "{unsupported}"
        );
    }
    assert_eq!(
        check(json!({"type":"integer"})).classification,
        Incompatible
    );
    assert_eq!(
        check(json!({"type":["null","boolean"]})).classification,
        Incompatible
    );
    assert_eq!(check(json!({"type":"object"})).classification, Compatible);
    assert_eq!(
        check(json!({"type":"object","additionalProperties":false})).classification,
        Incompatible
    );
}

#[test]
fn engine_types_and_reasons_do_not_conflate_presence_with_a_nonempty_witness() {
    for key in ["rootCauseNodeVisitId", "reason", "reasonCode"] {
        for kind in [
            json!("null"),
            json!("integer"),
            json!("boolean"),
            json!("number"),
            json!("object"),
            json!("array"),
            json!(["number", "boolean"]),
        ] {
            let mut schema = closed();
            schema["properties"][key] = json!({"type":kind});
            assert_eq!(check(schema).classification, Incompatible, "{key} {kind}");
        }
        for unsupported in [
            json!({"type":["string","boolean"]}),
            json!({"type":"string","pattern":"^x"}),
            json!({"type":"string","const":"00000000-0000-4000-8000-000000000001"}),
            json!({"type":"integer","allOf":[{}]}),
        ] {
            let mut schema = closed();
            schema["properties"][key] = unsupported;
            assert_eq!(check(schema).classification, Unproven);
        }
    }
    for key in ["reason", "reasonCode"] {
        for (bounds, class) in [
            (json!({"type":"string"}), Compatible),
            (json!({"type":"string","minLength":0}), Compatible),
            (json!({"type":"string","maxLength":0}), Incompatible),
            (json!({"type":"string","minLength":320}), Compatible),
            (json!({"type":"string","minLength":321}), Unproven),
            (
                json!({"type":"string","minLength":321,"maxLength":320}),
                Incompatible,
            ),
        ] {
            let mut schema = closed();
            schema["properties"][key] = bounds;
            assert_eq!(check(schema).classification, class);
        }
    }
    // CTR-2 also preserves the original crate-visible runtime entrypoint.
    use crate::store::postgres::workflow_instance_repository::transition_validation::collect_return_contract_errors as runtime_errors;
    let missing = json!({});
    assert_eq!(runtime_errors(&missing).len(), 3);
    assert_eq!(
        runtime_errors(&missing),
        collect_return_contract_errors(&missing)
    );
    for value in [Value::Null, json!(""), json!(false)] {
        let original = json!({"rootCauseNodeVisitId":"00000000-0000-4000-8000-000000000002",
                              "reason":value,"reasonCode":value});
        assert!(runtime_errors(&original).is_empty());
    }
}

#[test]
fn required_union_preserves_business_and_limits_optional_related_submissions() {
    let mut schema = closed();
    schema["properties"]["returnReason"] = json!({"type":"string","minLength":7});
    schema["properties"]["items"] = json!({"type":"array","minItems":2,
        "items":{"type":"string","minLength":3,"maxLength":4}});
    schema["required"]
        .as_array_mut()
        .unwrap()
        .extend([json!("returnReason"), json!("items")]);
    schema["maxProperties"] = json!(5);
    let original = schema.clone();
    let mut payload = witness::build(shape::plan(&schema).unwrap()).unwrap();
    assert_eq!(payload["items"], json!(["xxx", "xxx"]));
    assert_eq!(payload["returnReason"], "xxxxxxx");
    assert_eq!(payload.as_object().unwrap().len(), 5);
    for id in [
        "00000000-0000-4000-8000-000000000001",
        "99999999-aaaa-4fff-bbbb-111111111111",
    ] {
        payload["rootCauseNodeVisitId"] = json!(id);
        assert!(jsonschema::validator_for(&schema)
            .unwrap()
            .is_valid(&payload));
        assert!(collect_return_contract_errors(&payload).is_empty());
    }
    assert_eq!(check(schema.clone()).classification, Compatible);
    assert_eq!(schema, original);
    schema["maxProperties"] = json!(4);
    assert_eq!(check(schema.clone()).classification, Incompatible);
    schema["maxProperties"] = json!(6);
    schema["properties"]["relatedSubmissionIds"] =
        json!({"type":"array","items":{"type":"string"}});
    assert_eq!(check(schema.clone()).classification, Unproven);
    schema["properties"]["relatedSubmissionIds"]["items"]["format"] = json!("uuid");
    assert_eq!(check(schema.clone()).classification, Compatible);
    schema["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("relatedSubmissionIds"));
    assert_eq!(check(schema).classification, Unproven);
}

#[test]
fn contradictions_have_priority_and_only_required_values_must_exist() {
    let mut schema = json!({"type":"object","properties":{
        "a":{"type":"string","minLength":321},
        "z":{"type":"array","items":{"type":"string","minLength":2,"maxLength":1}}
    },"required":["z"]});
    assert_eq!(check(schema.clone()).classification, Compatible);
    schema["properties"]["z"]["minItems"] = json!(1);
    assert_eq!(check(schema.clone()).classification, Incompatible);
    schema["required"] = json!(["a", "z"]);
    assert_eq!(check(schema.clone()).classification, Incompatible);
    schema["properties"]["z"]["items"] = json!({"type":"string"});
    assert_eq!(check(schema.clone()).classification, Unproven);
    schema["properties"]["z"]["maxItems"] = json!(0);
    assert_eq!(check(schema.clone()).classification, Incompatible);
    schema["properties"]["a"] = json!({"type":"string","maxLength":0});
    schema["required"] = json!(["a"]);
    assert_eq!(check(schema).classification, Compatible);
}

#[test]
fn resource_limits_are_checked_before_repetition() {
    for (count, class) in [(1u64, Compatible), (270000, Unproven), (u64::MAX, Unproven)] {
        let schema = json!({"type":"object","properties":{
            "items":{"type":"array","minItems":count,"items":{"type":"string"}}
        },"required":["items"]});
        assert_eq!(check(schema).classification, class, "{count}");
    }
    let name = "名".repeat(350000);
    assert_eq!(
        check(json!({"type":"object","properties":{
        (name.clone()):{"type":"string"}
    },"required":[name]})),
        RESOURCE
    );
}

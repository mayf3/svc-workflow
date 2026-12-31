use super::*;

fn archived(row: &Value, first: bool) -> Result<Value> {
    let mut objects = vec![];
    for stage in ["EVENT", "INSTANCE", "DEFINITION", "CONTEXT"] {
        objects.push(facts::obj(stage, &json!({}), now() + 60_000)?);
    }
    if first {
        objects.push(facts::obj("CUSTODY_BIRTH", row, now() + 60_000)?);
    }
    Ok(json!({"objects":objects}))
}

#[test]
fn custody_is_a_creation_only_exact_native_row() -> Result<()> {
    let root = Uuid::new_v4();
    let row = json!({"workflow_instance_id":root, "remaining":2,
        "human_reset_at":null, "resumed_visit_id":null, "resumed_at":null});
    let event = archived(&row, true)?;
    let later = archived(&row, false)?;
    event_objects(&event, true)?;
    event_objects(&later, false)?;
    verify_birth(&event, root, &row)?;
    assert!(event_objects(&later, true).is_err());
    assert!(event_objects(&event, false).is_err());
    let mut duplicate = event.clone();
    duplicate["objects"][0] = event["objects"][4].clone();
    assert!(event_objects(&duplicate, true).is_err());
    let mut changed = event.clone();
    changed["objects"][4]["sourceVersion"] = json!("2");
    assert!(event_objects(&changed, true).is_err());
    for (key, value) in [
        ("remaining", json!(1)),
        ("remaining", json!("2")),
        ("workflow_instance_id", json!(Uuid::new_v4())),
        ("resumed_visit_id", json!(Uuid::new_v4())),
        ("resumed_at", json!(1)),
        ("human_reset_at", json!(1)),
        ("additional", Value::Null),
    ] {
        let mut altered = row.clone();
        altered[key] = value;
        let tampered = archived(&altered, true)?;
        assert!(verify_birth(&tampered, root, &row).is_err());
        assert!(verify_birth(&tampered, root, &altered).is_err());
    }
    let mut missing = row.clone();
    missing.as_object_mut().unwrap().remove("resumed_at");
    assert!(verify_birth(&archived(&missing, true)?, root, &missing).is_err());
    Ok(())
}

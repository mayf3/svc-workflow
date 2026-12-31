//! Validate a complete per-domain graph. Inactive edges still participate.
use super::*;
use crate::domain::definition::{owner_obligation, prerequisite};
use std::collections::{BTreeMap, BTreeSet};

const REQUIRED: [&str; 4] = [
    "upstreamInstanceId",
    "sourceDefinitionVersionId",
    "acceptanceId",
    "artifactSha256",
];

pub(super) fn project(template: &Value, values: &Value) -> Result<Value> {
    let template = template.as_object().ok_or(Problem::Invalid)?;
    let mut fields = serde_json::Map::new();
    let mut names = BTreeSet::new();
    for (key, source) in template {
        let name = source.as_str().ok_or(Problem::Invalid)?;
        if key.is_empty()
            || key.len() > 128
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || matches!(key.as_str(), "__proto__" | "prototype" | "constructor")
            || !names.insert(name)
            || !(REQUIRED.contains(&name)
                || matches!(
                    name,
                    "upstreamTerminalEventId" | "producerSubmissionId" | "inputDigest"
                ))
        {
            return Err(Problem::Invalid);
        }
        let value = values
            .get(name)
            .filter(|v| v.is_string())
            .ok_or(Problem::Invalid)?;
        fields.insert(key.clone(), value.clone());
    }
    if !REQUIRED.iter().all(|v| names.contains(*v)) {
        return Err(Problem::Invalid);
    }
    Ok(Value::Object(fields))
}

fn acyclic(edges: &[(Uuid, Uuid)]) -> bool {
    let mut degree = BTreeMap::new();
    let mut children = BTreeMap::<_, Vec<_>>::new();
    for &(src, dst) in edges {
        degree.entry(src).or_insert(0usize);
        *degree.entry(dst).or_default() += 1;
        children.entry(src).or_default().push(dst);
    }
    let mut roots: Vec<_> = degree
        .iter()
        .filter_map(|(&k, &n)| (n == 0).then_some(k))
        .collect();
    let mut visited = 0;
    while let Some(src) = roots.pop() {
        visited += 1;
        for dst in children.get(&src).into_iter().flatten() {
            let d = degree.get_mut(dst).expect("all endpoints inserted");
            *d -= 1;
            if *d == 0 {
                roots.push(*dst);
            }
        }
    }
    visited == degree.len()
}

pub(super) async fn check(tx: &mut Tx<'_>, edge: &Subscription) -> Result<()> {
    // publication::domain serializes writers. The full predicate read, inside
    // SERIALIZABLE, also detects a stale snapshot after a waiting insertion.
    let mut edges: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT source_definition_id,target_definition_id FROM workflow_subscriptions
         WHERE domain_id=$1 AND subscription_id<>$2 ORDER BY subscription_id FOR SHARE",
    )
    .bind(edge.domain_id)
    .bind(edge.subscription_id)
    .fetch_all(&mut **tx)
    .await?;
    edges.push((edge.source_definition_id, edge.target_definition_id));
    acyclic(&edges).then_some(()).ok_or(Problem::Invalid)
}

#[derive(sqlx::FromRow)]
pub(super) struct Version {
    pub definition_version_id: Uuid,
    pub workflow_definition_id: Uuid,
    pub digest: String,
    pub schema: Value,
}

fn level_zero(schema: &Value) -> bool {
    schema.get("x-workflow-wake-level").and_then(Value::as_u64) == Some(0)
        && matches!(owner_obligation::role(Some(schema)), Ok(None))
        && !prerequisite::contains_marker(schema)
}

pub(super) async fn endpoints(
    tx: &mut Tx<'_>,
    domain: Uuid,
    source: Uuid,
    target: Uuid,
    template: &Value,
) -> Result<(Version, Version)> {
    let versions: Vec<Version> = sqlx::query_as(
        "SELECT v.definition_version_id,v.workflow_definition_id,
                v.definition_digest AS digest,v.context_schema AS schema
         FROM workflow_definition_versions v JOIN workflow_definitions d USING(workflow_definition_id)
         WHERE d.domain_id=$1 AND v.definition_version_id IN ($2,$3) AND NOT d.archived
           AND v.semantic_model_version=3 AND v.version_status='PUBLISHED'
           AND v.definition_digest IS NOT NULL AND v.context_schema IS NOT NULL
         ORDER BY v.definition_version_id FOR SHARE OF v,d")
        .bind(domain).bind(source).bind(target).fetch_all(&mut **tx).await?;
    let mut it = versions.into_iter();
    let a = it.next().ok_or(Problem::Invalid)?;
    let b = it.next().ok_or(Problem::Invalid)?;
    let (a, b) = if a.definition_version_id == source {
        (a, b)
    } else {
        (b, a)
    };
    if a.workflow_definition_id == b.workflow_definition_id
        || !level_zero(&a.schema)
        || !level_zero(&b.schema)
    {
        return Err(Problem::Invalid);
    }
    let shape = json!({"upstreamInstanceId":Uuid::nil(),"upstreamTerminalEventId":Uuid::nil(),
        "sourceDefinitionVersionId":source,"acceptanceId":Uuid::nil(),
        "producerSubmissionId":Uuid::nil(),"inputDigest":"1".repeat(64),"artifactSha256":"2".repeat(64)});
    let context = project(template, &shape)?;
    let validator = jsonschema::validator_for(&b.schema).map_err(|_| Problem::Invalid)?;
    if !validator.is_valid(&context) {
        return Err(Problem::Invalid);
    }
    Ok((a, b))
}

pub(super) async fn recheck(tx: &mut Tx<'_>, s: &Subscription) -> Result<()> {
    let (a, b) = endpoints(
        tx,
        s.domain_id,
        s.source_definition_version_id,
        s.target_definition_version_id,
        &s.payload_template,
    )
    .await?;
    if a.workflow_definition_id != s.source_definition_id
        || b.workflow_definition_id != s.target_definition_id
        || a.digest != s.source_digest
        || b.digest != s.target_digest
    {
        return Err(Problem::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn dfs(edges: &[(u8, u8)], marks: &mut [u8; 12], src: u8) -> bool {
        let i = src as usize;
        if marks[i] != 0 {
            return marks[i] == 2;
        }
        marks[i] = 1;
        for &(a, b) in edges {
            if a == src && !dfs(edges, marks, b) {
                return false;
            }
        }
        marks[i] = 2;
        true
    }
    proptest! {
        #[test]
        fn kahn_matches_three_colours(edges in prop::collection::vec((0u8..12,0u8..12),0..60)) {
            let mut m=[0;12];
            let truth=(0..12).all(|n|dfs(&edges,&mut m,n));
            let graph:Vec<_>=edges.iter().map(|&(a,b)|(Uuid::from_u128(a.into()),Uuid::from_u128(b.into()))).collect();
            prop_assert_eq!(acyclic(&graph),truth);
        }
        #[test]
        fn opt_in_is_not_inferred(level in 0u32..256) {
            prop_assert_eq!(level_zero(&json!({"x-workflow-wake-level":level})),level==0);
        }
    }

    #[test]
    fn closed_level_and_sources() {
        for value in [json!(0.0), json!(false), json!(null), json!("0"), json!(-1)] {
            assert!(!level_zero(&json!({"x-workflow-wake-level":value})));
        }
        assert!(!level_zero(&json!({})));
        assert!(!level_zero(
            &json!({"x-workflow-wake-level":0,prerequisite::MARKER:true})
        ));
        let mut map = json!({"a":"upstreamInstanceId","b":"acceptanceId","c":"sourceDefinitionVersionId","d":"artifactSha256"});
        assert!(project(&map,&json!({"upstreamInstanceId":"v","acceptanceId":"v","sourceDefinitionVersionId":"v","artifactSha256":"v"})).is_ok());
        for v in [
            json!("upstreamInstanceId"),
            json!("foreign"),
            json!({"x":"y"}),
            json!(false),
        ] {
            map["e"] = v;
            assert!(project(&map,&json!({"upstreamInstanceId":"v","acceptanceId":"v","sourceDefinitionVersionId":"v","artifactSha256":"v","foreign":"v"})).is_err());
        }
    }
}

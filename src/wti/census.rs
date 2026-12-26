//! The private observer derives a wire-sized commitment from the verified
//! native cut, before the transport creates a snapshot ID, cursors or pages.
//! Only the four public commitment fields leave this module.
use super::*;

/// Large events use detached objects. Their event commitment retains every
/// chunk coordinate and digest, with a null data member at each offset.
pub(super) const DETACH_AT: usize = 524_288;

fn digest_event(e: &Value) -> Result<String> {
    let native = encode(e)?;
    if native.len() < DETACH_AT {
        return Ok(bytes(&native));
    }
    let mut event = e.clone();
    for object in event["objects"].as_array_mut().context("UNKNOWN")? {
        for chunk in object["chunkMap"].as_array_mut().context("UNKNOWN")? {
            ensure!(chunk["data"].is_string(), "UNKNOWN");
            chunk["data"] = Value::Null;
        }
    }
    hash(&event)
}

pub(super) fn from_verified(
    catalog: &Value,
    members: &BTreeMap<String, Vec<Value>>,
) -> Result<Vec<Value>> {
    let producers = catalog["producers"].as_array().context("UNKNOWN")?;
    ensure!(
        members.len() == producers.len() && !members.is_empty(),
        "UNKNOWN"
    );
    let mut seen = BTreeSet::new();
    let mut result = Vec::with_capacity(producers.len());
    for producer in producers {
        let stream = text(&producer["streamId"])?;
        ensure!(
            seen.insert(stream) && producer["writerEpoch"] == "1",
            "CONFLICT"
        );
        let events = members.get(stream).context("UNKNOWN")?;
        let mut entries = Vec::with_capacity(events.len());
        for (offset, event) in events.iter().enumerate() {
            let key = json!(["svc", stream, "1", (offset + 1).to_string(), "0"]);
            ensure!(event["eventKey"] == key, "CONFLICT");
            entries.push(json!([key, digest_event(event)?]));
        }
        result.push(json!({
            "streamId":stream, "writerEpoch":"1",
            "count":entries.len().to_string(), "membersDigest":hash(&Value::Array(entries))?
        }));
    }
    Ok(result)
}

pub(super) fn compare(census: &Value, partitions: &[Value]) -> Result<()> {
    let expected = census.as_array().context("UNKNOWN")?;
    ensure!(
        !expected.is_empty() && expected.len() == partitions.len(),
        "UNKNOWN"
    );
    for (row, p) in expected.iter().zip(partitions) {
        for field in ["streamId", "writerEpoch", "count", "membersDigest"] {
            ensure!(
                row.get(field).is_some() && row[field] == p[field],
                "CONFLICT"
            );
        }
    }
    Ok(())
}

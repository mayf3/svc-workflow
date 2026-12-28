//! Recognize the independent fragment before constructing any values.
//! Unknown assertions, including on optional fields, are never discarded.
use super::{witness::Field, Assessment, Incompatible, Unproven, BOUNDS, RESOURCE, UNSUPPORTED};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

type Object = Map<String, Value>;
type Check<T> = Result<T, Assessment>;

const VISIT: &str = "rootCauseNodeVisitId";
const RELATED: &str = "relatedSubmissionIds";
const ENGINE: [&str; 3] = [VISIT, "reasonCode", "reason"];
const STRING: &[&str] = &["type", "minLength", "maxLength"];
const WRONG_TYPE: Assessment = Assessment::new(
    Incompatible,
    "EXCLUDED_TYPE",
    "Allow an object containing a string visit ID and two string reasons.",
);
const MISSING: Assessment = Assessment::new(
    Incompatible,
    "CLOSED_MISSING_KEYS",
    "Declare every engine and business key in the closed object's properties.",
);
const CONTROL: Assessment = Assessment::new(
    Unproven,
    "CONTROL_PLANE",
    "Review the control-plane policy separately. V1 cannot prove it.",
);

fn only(object: &Object, allowed: &[&str]) -> bool {
    object
        .keys()
        .all(|k| matches!(k.as_str(), "title" | "description") || allowed.contains(&k.as_str()))
}

fn excludes(object: &Object, expected: &str) -> bool {
    match object.get("type") {
        Some(Value::String(t)) => t != expected,
        Some(Value::Array(types)) => !types.iter().any(|v| v == expected),
        _ => false,
    }
}

// A schema integer may be spelled 1.0. Never saturate an out-of-range
// number or truncate a fraction. Native exact u64 values are compared as such.
fn number(object: &Object, name: &str, default: u64) -> Check<u64> {
    let Some(value) = object.get(name) else {
        return Ok(default);
    };
    if let Some(n) = value.as_u64() {
        return Ok(n);
    }
    match value.as_f64() {
        Some(n) if (0.0..9_007_199_254_740_992.0).contains(&n) && n.fract() == 0.0 => Ok(n as u64),
        _ => Err(RESOURCE),
    }
}

fn lower(object: &Object, min: &str, max: &str, floor: u64) -> Check<u64> {
    let upper = number(object, max, u64::MAX)?;
    if upper < floor {
        return Err(BOUNDS);
    }
    let needed = number(object, min, 0)?.max(floor);
    if upper < needed {
        Err(BOUNDS)
    } else {
        Ok(needed)
    }
}

fn direct_engine(field: &Object, name: &str) -> Check<()> {
    if field.keys().any(|k| {
        matches!(
            k.as_str(),
            "$schema"
                | "$ref"
                | "$recursiveRef"
                | "$dynamicRef"
                | "allOf"
                | "anyOf"
                | "oneOf"
                | "not"
                | "if"
                | "then"
                | "else"
                | "dependentSchemas"
        )
    }) {
        return Err(UNSUPPORTED);
    }
    if excludes(field, "string") {
        return Err(WRONG_TYPE);
    }
    if name != VISIT {
        lower(field, "minLength", "maxLength", 1)?;
    }
    Ok(())
}

fn length(string: &Object, reason: bool, needed: bool) -> Check<usize> {
    if !only(string, STRING) || string.get("type").and_then(Value::as_str) != Some("string") {
        return Err(UNSUPPORTED);
    }
    if !needed {
        return Ok(0);
    }
    let n = lower(string, "minLength", "maxLength", u64::from(reason))?;
    if n > 320 {
        return Err(RESOURCE);
    }
    Ok(n as usize)
}

fn uuid_string(field: &Object, format_required: bool) -> bool {
    only(field, &["type", "format"])
        && field.get("type").is_some_and(|v| v == "string")
        && match field.get("format") {
            Some(value) => value == "uuid",
            None => !format_required,
        }
}

fn describe(name: &str, value: &Value, needed: bool) -> Check<Option<Field>> {
    let field = value.as_object().ok_or(UNSUPPORTED)?;
    let engine = ENGINE.contains(&name);
    if engine {
        direct_engine(field, name)?;
    }
    let shape = match name {
        VISIT => {
            if !uuid_string(field, false) {
                return Err(UNSUPPORTED);
            }
            Field::Visit
        }
        RELATED => {
            if needed
                || !only(field, &["type", "items"])
                || value["type"] != "array"
                || !value["items"]
                    .as_object()
                    .is_some_and(|m| uuid_string(m, true))
            {
                return Err(UNSUPPORTED);
            }
            return Ok(None);
        }
        _ if !engine && value["type"] == "array" => {
            if !only(field, &["type", "items", "minItems", "maxItems"]) {
                return Err(UNSUPPORTED);
            }
            let items = value["items"].as_object().ok_or(UNSUPPORTED)?;
            let count = if needed {
                lower(field, "minItems", "maxItems", 0)?
            } else {
                0
            };
            // Empty arrays don't require a satisfiable item range.
            let width = length(items, false, count != 0)?;
            Field::Array {
                count: usize::try_from(count).map_err(|_| RESOURCE)?,
                width,
            }
        }
        _ => Field::Text(length(field, engine, needed)?),
    };
    Ok(needed.then_some(shape))
}

pub(super) fn plan(raw: &Value) -> Check<BTreeMap<&str, Field>> {
    let root = raw.as_object().ok_or(UNSUPPORTED)?;
    if root.contains_key("x-control-plane") {
        return Err(CONTROL);
    }
    if !only(
        root,
        &[
            "type",
            "properties",
            "required",
            "additionalProperties",
            "maxProperties",
        ],
    ) || root
        .get("additionalProperties")
        .is_some_and(|v| !v.is_boolean())
    {
        return Err(UNSUPPORTED);
    }
    if excludes(root, "object") {
        return Err(WRONG_TYPE);
    }
    if raw["type"] != "object" {
        return Err(UNSUPPORTED);
    }

    let properties = raw["properties"].as_object();
    let declared = |k: &str| properties.is_some_and(|map| map.contains_key(k));
    let mut keys = BTreeSet::from(ENGINE);
    if let Some(required) = raw["required"].as_array() {
        for key in required {
            keys.insert(key.as_str().ok_or(UNSUPPORTED)?);
        }
    }
    if raw["additionalProperties"] == false && keys.iter().any(|k| !declared(k)) {
        return Err(MISSING);
    }

    // Unknown or oversized fields must not hide a proved conflict elsewhere.
    let mut unknown = None;
    match number(root, "maxProperties", u64::MAX) {
        Ok(max) if max < keys.len() as u64 => {
            return Err(Assessment::new(
                Incompatible,
                "TOO_FEW_PROPERTIES",
                "Allow the union of engine keys and original required keys.",
            ))
        }
        Err(e) => unknown = Some(e),
        _ => {}
    }
    let mut fields = BTreeMap::new();
    for (name, value) in properties.into_iter().flatten() {
        match describe(name, value, keys.contains(name.as_str())) {
            Ok(Some(field)) => {
                fields.insert(name.as_str(), field);
            }
            Ok(None) => {}
            Err(e) if e.classification == Incompatible => return Err(e),
            Err(e) => unknown = Some(e),
        }
    }
    for key in keys {
        if declared(key) {
            continue;
        }
        let field = match key {
            VISIT => Field::Visit,
            "reason" | "reasonCode" => Field::Text(1),
            _ => return Err(UNSUPPORTED),
        };
        fields.insert(key, field);
    }
    if let Some(finding) = unknown {
        return Err(finding);
    }
    Ok(fields)
}

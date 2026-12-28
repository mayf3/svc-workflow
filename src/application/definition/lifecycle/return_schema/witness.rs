//! Budget the entire witness before repeating any value or allocating its arrays.
use super::{Assessment, RESOURCE};
use crate::domain::workflow_instance::submission::SUBMISSION_LIMIT;
use serde_json::Value;
use std::collections::BTreeMap;

const VISIT: &str = "00000000-0000-4000-8000-000000000001";

#[derive(Clone, Copy, Debug)]
pub(super) enum Field {
    Visit,
    Text(usize),
    Array { count: usize, width: usize },
}

// Actual UTF-8 key bytes on the wire, with serde_json compact escaping.
// A NUL key cannot round-trip through the original PostgreSQL jsonb column.
fn quoted_key(key: &str) -> Option<usize> {
    if key.len() > SUBMISSION_LIMIT || key.contains('\0') {
        return None;
    }
    key.bytes().try_fold(2usize, |n, b| {
        n.checked_add(match b {
            b'"' | b'\\' | 8 | b'\t' | b'\n' | 12 | b'\r' => 2,
            0..=31 => 6,
            _ => 1,
        })
    })
}

fn sizes(fields: &BTreeMap<&str, Field>) -> Option<(usize, usize)> {
    // Nonempty object (at least the three engine keys). Charge the opening
    // brace once, and a colon and either comma or closing brace per key.
    let mut json = 1usize;
    // Uncompressed PostgreSQL jsonb: varlena + root header. An object has
    // two 4-byte JEntries per key/value pair. String data has no padding.
    let mut binary = 8usize;
    for (&name, &field) in fields {
        let (wire, stored) = match field {
            Field::Visit => (VISIT.len() + 2, VISIT.len()),
            Field::Text(n) => (n.checked_add(2)?, n),
            Field::Array { count, width } => {
                let wire = if count == 0 {
                    2
                } else {
                    1usize.checked_add(count.checked_mul(width.checked_add(3)?)?)?
                };
                // At most 3 padding bytes, 4-byte container header and
                // one JEntry per string. Do not depend on TOAST compression.
                let stored = 7usize.checked_add(count.checked_mul(width.checked_add(4)?)?)?;
                (wire, stored)
            }
        };
        json = json
            .checked_add(quoted_key(name)?)?
            .checked_add(2)?
            .checked_add(wire)?;
        binary = binary
            .checked_add(8)?
            .checked_add(name.len())?
            .checked_add(stored)?;
        if json > SUBMISSION_LIMIT || binary > SUBMISSION_LIMIT {
            return None;
        }
    }
    Some((json, binary))
}

pub(super) fn build(fields: BTreeMap<&str, Field>) -> Result<Value, Assessment> {
    sizes(&fields).ok_or(RESOURCE)?;
    Ok(Value::Object(
        fields
            .into_iter()
            .map(|(name, field)| {
                let value = match field {
                    Field::Visit => Value::String(VISIT.to_owned()),
                    Field::Text(n) => Value::String("x".repeat(n)),
                    Field::Array { count, width } => {
                        Value::Array(vec![Value::String("x".repeat(width)); count])
                    }
                };
                (name.to_owned(), value)
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn plan(key: &str, count: usize, width: usize) -> BTreeMap<&str, Field> {
        BTreeMap::from([
            ("rootCauseNodeVisitId", Field::Visit),
            ("reasonCode", Field::Text(1)),
            ("reason", Field::Text(1)),
            (key, Field::Array { count, width }),
        ])
    }

    #[test]
    fn two_budgets_and_checked_arithmetic_are_independent() {
        assert_eq!(sizes(&plan("items", 1, 0)), Some((106, 130)));
        assert_eq!(sizes(&plan("items", 262112, 0)), Some((786439, 1048574)));
        for n in [262113, 270000, usize::MAX] {
            assert_eq!(build(plan("items", n, 0)), Err(RESOURCE));
        }
        assert_eq!(build(plan("items", usize::MAX, 1)), Err(RESOURCE));
        // A key escaped as six wire bytes can overflow JSON first.
        let key = "\u{0001}".repeat(180000);
        assert_eq!(build(plan(&key, 0, 0)), Err(RESOURCE));
        assert_eq!(build(plan("nul\0", 1, 0)), Err(RESOURCE));
    }

    proptest! {
        #[test]
        fn budget_matches_real_serializer(
            name in "[^\\x00]{0,64}", count in 0usize..50, width in 0usize..321,
        ) {
            let key = format!("extra反证\\\n\"{name}");
            let entries = plan(&key, count, width);
            let (wire, _) = sizes(&entries).unwrap();
            let value = build(entries).unwrap();
            prop_assert_eq!(serde_json::to_vec(&value).unwrap().len(), wire);
        }
    }
}

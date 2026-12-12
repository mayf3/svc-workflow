//! A timing comparison, not an alternate authority for a real Case.
#[path = "m5_assistance/fixture_path.rs"]
mod fixture_path;

use serde_json::{json, Value};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Instant};
use svc_workflow::t7_oracle::{check_escalate, T7OracleConfig, T7Verdict};
use uuid::Uuid;

fn executable(path: &Path, bytes: &[u8]) {
    let mut file = fs::File::create_new(path).unwrap();
    std::io::Write::write_all(&mut file, bytes).unwrap();
    file.set_permissions(fs::Permissions::from_mode(0o700))
        .unwrap();
    file.sync_all().unwrap();
}

async fn sample(path: &Path, node: &str) -> Value {
    let config = T7OracleConfig {
        bin: path.to_str().unwrap().to_owned(),
        timeout_ms: 500,
        k_max: 5,
    };
    let started = Instant::now();
    let verdict = check_escalate(&config, node, 1).await;
    let micros = started.elapsed().as_micros() as u64;
    let result = match verdict {
        T7Verdict::Allow { effect } if effect == "external" && node == "external" => "allow",
        T7Verdict::Locked {
            effect,
            rounds: 1,
            k_max: 5,
        } if effect == "pureInternal" && node == "task" => "locked",
        T7Verdict::Unavailable(ref why) if why == "oracle timed out after 500ms" => "timeout",
        other => panic!("unexpected verdict on {node}: {other:?}"),
    };
    json!({"us":micros,"result":result})
}

#[tokio::test(flavor = "current_thread")]
async fn same_oracle_bytes_fixed_fresh_and_delayed() {
    let fixed = fixture_path::checked();
    let parent = std::env::temp_dir().join(format!("m5-t7-sample-{}", Uuid::new_v4()));
    fs::create_dir(&parent).unwrap();
    let mut pairs = Vec::new();
    for i in 0..24 {
        let folder = parent.join(i.to_string());
        fs::create_dir(&folder).unwrap();
        let fresh = folder.join("t7");
        executable(&fresh, include_bytes!("m5_assistance/t7_fixture.sh"));
        let node = if i % 4 < 2 { "external" } else { "task" };
        let (fixed_time, first, repeat) = if i % 2 == 0 {
            let earlier = sample(&fixed, node).await;
            (
                earlier,
                sample(&fresh, node).await,
                sample(&fresh, node).await,
            )
        } else {
            let first = sample(&fresh, node).await;
            let repeat = sample(&fresh, node).await;
            (sample(&fixed, node).await, first, repeat)
        };
        assert_ne!(fixed_time["result"], "timeout", "fixed fixture failed {i}");
        pairs.push(json!({"node":node,"fixed":fixed_time,"first":first,"repeat":repeat}));
    }

    // An unavailable reply and the subprocess finishing are distinct.
    // This delayed double only writes inside the private, self-owned directory.
    let slow = parent.join("delayed");
    executable(
        &slow,
        br#"#!/bin/sh
dir=$(dirname "$0")
printf entered > "$dir/began"
/bin/sleep 1
printf completed > "$dir/ended"
exit 3
"#,
    );
    let delayed = sample(&slow, "task").await;
    assert_eq!(delayed["result"], "timeout");
    let at_return = parent.join("ended").exists();
    for _ in 0..100 {
        if parent.join("ended").is_file() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(fs::read(parent.join("began")).unwrap(), b"entered");
    let finished = parent.join("ended").is_file();
    println!(
        "OBSERVE {}",
        json!({
            "phase":"paired-oracle", "pairs":pairs, "timeout_ms":500, "delayed":delayed,
            "completed_at_return":at_return,"completed_later":finished && !at_return,
            "observed_completion":finished,
        })
    );
    fs::remove_dir_all(parent).unwrap();
}

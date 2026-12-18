//! CTR-OF-003/004 protected offline M5 escalation-source import job.
//!
//! This entrypoint is only for an independently authorized evidence-writing
//! job. It accepts no arguments, HTTP, tool, arbitrary file path or SQL input.
//! The closed approval is read from inherited descriptor 3 and the original
//! from stdin, each bounded to 64 KiB. The protected job policy and dedicated
//! database credential are required from the environment; there is no
//! unconditional default configuration.

use std::io::Read;

use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

use svc_workflow::domain::workflow_instance::escalation_import::{
    parse_approval_bytes, parse_original, ImportJobPolicy, ParsedApproval, PublishInput,
    RevokeInput, MAX_IMPORT_INPUT_BYTES,
};
use svc_workflow::store::postgres::decision_handoff::escalation_import::{
    publish_escalation_source, revoke_escalation_source,
};

const JOB_DATABASE_ENV: &str = "WORKFLOW_M5_IMPORT_JOB_DATABASE";
const JOB_ROLE_ENV: &str = "WORKFLOW_M5_IMPORT_JOB_ROLE";
const JOB_DOMAIN_ENV: &str = "WORKFLOW_M5_IMPORT_JOB_DOMAIN_ID";
const JOB_INSTANCE_ENV: &str = "WORKFLOW_M5_IMPORT_JOB_WORKFLOW_INSTANCE_ID";
const JOB_VERIFIER_ENV: &str = "WORKFLOW_M5_IMPORT_JOB_VERIFIER_ID";
const JOB_PURPOSE_ENV: &str = "WORKFLOW_M5_IMPORT_JOB_PURPOSE";
const JOB_DATABASE_URL_ENV: &str = "WORKFLOW_M5_IMPORT_DATABASE_URL";

fn required_exact_env(name: &str) -> Result<String, String> {
    let value = std::env::var(name).map_err(|_| format!("missing required job setting {name}"))?;
    if value.is_empty() || value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("{name} must be a non-empty exact value"));
    }
    Ok(value)
}

fn required_uuid_env(name: &str) -> Result<Uuid, String> {
    let raw = required_exact_env(name)?;
    let parsed = Uuid::parse_str(&raw).map_err(|_| format!("{name} must be a UUID"))?;
    if parsed.is_nil() || raw != parsed.to_string() {
        return Err(format!("{name} must be a canonical non-zero UUID"));
    }
    Ok(parsed)
}

fn job_policy_from_env() -> Result<ImportJobPolicy, String> {
    let policy = ImportJobPolicy {
        database: required_exact_env(JOB_DATABASE_ENV)?,
        role: required_exact_env(JOB_ROLE_ENV)?,
        domain_id: required_uuid_env(JOB_DOMAIN_ENV)?,
        workflow_instance_id: required_uuid_env(JOB_INSTANCE_ENV)?,
        verifier_id: required_uuid_env(JOB_VERIFIER_ENV)?,
        purpose: required_exact_env(JOB_PURPOSE_ENV)?,
    };
    policy.validate().map_err(|error| error.to_string())?;
    Ok(policy)
}

fn read_bounded<R: Read>(reader: R, label: &str) -> Result<Vec<u8>, String> {
    let mut limited = reader.take((MAX_IMPORT_INPUT_BYTES as u64) + 1);
    let mut buffer = Vec::new();
    limited
        .read_to_end(&mut buffer)
        .map_err(|_| format!("cannot read {label}"))?;
    if buffer.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(format!("{label} exceeds 65536 bytes"));
    }
    Ok(buffer)
}

#[cfg(unix)]
fn read_protected_approval() -> Result<Vec<u8>, String> {
    use std::fs::File;
    use std::os::fd::FromRawFd;

    let mut file = unsafe { File::from_raw_fd(3) };
    read_bounded(&mut file, "protected approval descriptor 3")
}

#[cfg(not(unix))]
fn read_protected_approval() -> Result<Vec<u8>, String> {
    Err("protected descriptor 3 is unavailable on this platform".into())
}

fn read_original_stdin() -> Result<Vec<u8>, String> {
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    read_bounded(&mut lock, "original stdin")
}

async fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        return Err(
            "arguments are not accepted; the approval comes only from descriptor 3 and the original from stdin"
                .into(),
        );
    }
    let policy = job_policy_from_env()?;
    let approval_bytes = read_protected_approval()?;
    let original_bytes = read_original_stdin()?;
    let approval = parse_approval_bytes(&approval_bytes).map_err(|error| error.to_string())?;
    let database_url = std::env::var(JOB_DATABASE_URL_ENV)
        .map_err(|_| format!("missing required job setting {JOB_DATABASE_URL_ENV}"))?;
    if database_url.trim().is_empty() {
        return Err(format!("{JOB_DATABASE_URL_ENV} must not be empty"));
    }
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(&database_url)
        .await
        .map_err(|_| "cannot connect the protected import database".to_string())?;
    let receipt = match approval {
        ParsedApproval::Publish(approval) => {
            let original = parse_original(&approval, &original_bytes)
                .map_err(|error| error.to_string())?;
            let input = PublishInput { approval, original };
            publish_escalation_source(&pool, &policy, &input)
                .await
                .map_err(|error| error.to_string())?
        }
        ParsedApproval::Revoke(approval) => {
            if !original_bytes.is_empty() {
                return Err("REVOKE requires empty stdin".into());
            }
            let input = RevokeInput { approval };
            revoke_escalation_source(&pool, &policy, &input)
                .await
                .map_err(|error| error.to_string())?
        }
    };
    println!(
        "{}",
        serde_json::to_string(&receipt).map_err(|_| "cannot encode import receipt".to_string())?
    );
    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(message) = run().await {
        eprintln!("m5-import-escalation-source: {message}");
        std::process::exit(3);
    }
}

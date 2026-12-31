//! PostgreSQL storage layer.

pub mod admin_recovery_repository;
pub mod admission_gate;
pub mod decision_handoff;
pub mod definition_repository;
pub mod domain_role_repository;
pub mod human_inbox;
pub mod identity_successor;
pub(crate) mod import_receipt_validation;
pub mod legacy_import_repository;
pub mod migrations;
pub mod outbox;
pub mod owner_followup;
pub mod pool;
pub(crate) mod timer_projection;
pub mod timers;
pub mod provisioning_repository;
pub(crate) mod publication;
pub mod repository_rows;
pub mod responsibility_chain;
mod custody;
pub mod responsibility_worker;
pub mod workflow_instance_repository;
pub(crate) mod write_path_enabled;

/// Default database name used in development / CI.
#[allow(dead_code)]
pub const DEFAULT_DB_NAME: &str = "svc_workflow";

//! PostgreSQL storage layer.

pub mod admin_recovery_repository;
pub mod admission_gate;
pub mod definition_repository;
pub mod domain_role_repository;
pub mod identity_successor;
pub(crate) mod import_receipt_validation;
pub mod legacy_import_repository;
pub mod migrations;
pub mod outbox;
pub mod outbox_notify;
pub mod pool;
pub mod provisioning_repository;
pub mod repository_rows;
pub mod responsibility_chain;
pub mod responsibility_repository;
pub mod workflow_instance_repository;

/// Default database name used in development / CI.
#[allow(dead_code)]
pub const DEFAULT_DB_NAME: &str = "svc_workflow";

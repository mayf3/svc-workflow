//! PostgreSQL workflow instance repository.
//!
//! Implements atomic creation of workflow instances with full
//! idempotency, authorization, and consistency guarantees.

pub mod activation_facts;
pub mod archive_transaction;
pub mod assistance_transaction;
pub mod cancel_transaction;
pub mod combined_helpers;
pub mod combined_receipt;
pub mod combined_transaction;
pub mod command_receipt;
pub mod create_transaction;
pub mod current_task_input;
pub mod definition_lookup;
pub mod dependency_cascade;
pub(crate) mod delivery;
pub(crate) mod delivery_read;
pub mod execution_escalation;
pub(crate) mod execution_receipt;
pub mod execution_unrunnable;
pub(crate) mod native_repair;
pub(crate) mod query_authorized_actions;
pub mod query_detail;
pub mod query_dispatch_intents;
pub mod query_domain_instances;
pub mod query_global_instances;
pub mod query_owner_assistance_resume_evidence;
pub mod query_rows;
pub mod query_visibility;
pub mod query_worklists;
pub mod repair_transaction;
pub(crate) mod sealed_wake;
pub mod revise_transaction;
pub mod revise_validation;
pub mod row_types;
pub(crate) mod human_work_items;
pub use human_work_items::run_installed_job as run_work_item_grant_job;
mod transition_checks;
pub mod transition_helpers;
pub mod transition_receipt;
pub mod transition_rows;
pub mod transition_transaction;
pub mod transition_validation;
pub mod validation_helpers;
pub mod wake_transaction;

pub mod prerequisite;
pub mod query_ready_intents;

pub mod owner_obligation;

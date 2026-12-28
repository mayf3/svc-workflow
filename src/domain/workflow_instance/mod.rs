//! Workflow Instance domain.
//!
//! This module contains the command types, error types, and event
//! definitions for workflow instance creation and lifecycle.

pub mod assistance;
pub mod combined_errors;
pub mod commands;
pub mod dependency_dag;
pub mod errors;
pub mod escalation_import;
pub mod events;
pub mod import;
pub mod recovery;
pub(crate) mod submission;

pub mod governance_child;
pub mod owner_followup;

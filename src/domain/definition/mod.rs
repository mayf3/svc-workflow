//! Workflow Definition domain.
//!
//! This module contains the domain model, graph validation engine,
//! digest computation, and error types for workflow definitions
//! and their version lifecycle.

pub mod acceptance_binding;
pub mod control_plane;
pub(crate) mod delivery;
pub mod digest;
pub mod error;
pub mod graph;
pub mod graph_helpers;
pub mod model;
pub mod prerequisite;

#[cfg(test)]
mod digest_tests;

#[cfg(test)]
mod graph_tests;

pub(crate) mod owner_authoring;
pub mod owner_obligation;

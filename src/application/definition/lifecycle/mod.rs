//! Definition lifecycle use cases.
//!
//! Modules:
//! - `publish`: PublishVersion workflow
//! - `status_changes`: DeprecateVersion / RevokeVersion
//! - `reads`: definition/version query operations
//! - `validation`: ValidateDraftVersion, schema validation, fixed principal checks

mod publish;
mod reads;
pub mod return_schema;
mod status_changes;
mod validation;

pub use status_changes::SOURCE_IDENTITY_UNRESOLVED;

pub(crate) use validation::validate_graph_schemas;

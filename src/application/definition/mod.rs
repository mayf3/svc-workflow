//! Definition application service: use cases for workflow definition
//! and immutable version publishing lifecycle.

pub mod commands;
mod draft_graph;
mod lifecycle;
pub mod queries;
pub mod repository;
mod service;

pub use lifecycle::return_schema;
pub use lifecycle::SOURCE_IDENTITY_UNRESOLVED;
pub use repository::DefinitionRepository;
pub use service::DefinitionService;

pub(crate) use lifecycle::validate_graph_schemas;

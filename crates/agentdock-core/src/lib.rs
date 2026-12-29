//! Shared domain types, adapter contract, paths, and skill metadata parsing.
//!
//! This crate intentionally has no Tauri, React, or concrete-adapter dependency.

pub mod adapter;
pub mod error;
pub mod models;
pub mod paths;
pub mod plan;
pub mod plan_store;
pub mod redaction;
pub mod skill;

pub use error::{AgentDockError, Result};

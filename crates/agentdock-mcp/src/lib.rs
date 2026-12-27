//! MCP configuration import, unified-model conversion, transaction plans, and
//! read-only connection diagnostics using the official `rmcp` SDK.

pub mod service;
pub mod test_client;
pub mod types;

pub use service::McpService;
pub use types::*;

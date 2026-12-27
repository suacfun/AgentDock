//! Agent adapters for Codex, Claude Code, and Cursor.
//!
//! All paths are documented with primary sources in `docs/adapters/`.

pub mod claude;
pub mod cli;
pub mod codex;
pub mod common;
pub mod cursor;
pub mod env;
pub mod registry;

pub use claude::ClaudeAdapter;
pub use codex::CodexAdapter;
pub use cursor::CursorAdapter;
pub use env::{AdapterEnvironment, AdapterOverrides};
pub use registry::AgentRegistry;

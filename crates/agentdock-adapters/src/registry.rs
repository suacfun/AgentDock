use std::collections::BTreeMap;
use std::sync::Arc;

use agentdock_core::models::CustomAgentPaths;
use agentdock_core::{AgentDockError, Result};

use crate::claude::ClaudeAdapter;
use crate::codex::CodexAdapter;
use crate::cursor::CursorAdapter;
use crate::env::{AdapterEnvironment, AdapterOverrides};
use crate::gemini::GeminiAdapter;
use crate::opencode::OpenCodeAdapter;

/// Ordered list of supported adapters. Order is stable for UI and CLI output.
pub struct AgentRegistry {
    env: AdapterEnvironment,
    adapters: Vec<Arc<dyn agentdock_core::adapter::AgentAdapter>>,
}

impl AgentRegistry {
    pub fn new(env: AdapterEnvironment, custom_paths: &BTreeMap<String, CustomAgentPaths>) -> Self {
        let overrides = |id: &str| AdapterOverrides::from_settings(custom_paths.get(id));
        let adapters: Vec<Arc<dyn agentdock_core::adapter::AgentAdapter>> = vec![
            Arc::new(CodexAdapter::new(env.clone(), overrides("codex"))),
            Arc::new(ClaudeAdapter::new(env.clone(), overrides("claude-code"))),
            Arc::new(CursorAdapter::new(env.clone(), overrides("cursor"))),
            Arc::new(GeminiAdapter::new(env.clone(), overrides("gemini-cli"))),
            Arc::new(OpenCodeAdapter::new(env.clone(), overrides("opencode"))),
        ];
        Self { env, adapters }
    }

    pub fn environment(&self) -> &AdapterEnvironment {
        &self.env
    }

    pub fn adapters(&self) -> &[Arc<dyn agentdock_core::adapter::AgentAdapter>] {
        &self.adapters
    }

    pub fn ids(&self) -> Vec<&'static str> {
        self.adapters
            .iter()
            .map(|adapter| adapter_static_id(adapter.as_ref()))
            .collect()
    }

    pub fn get(&self, id: &str) -> Result<Arc<dyn agentdock_core::adapter::AgentAdapter>> {
        self.adapters
            .iter()
            .find(|adapter| adapter.id() == id)
            .cloned()
            .ok_or_else(|| AgentDockError::NotFound(format!("unsupported agent adapter: {id}")))
    }
}

fn adapter_static_id(adapter: &dyn agentdock_core::adapter::AgentAdapter) -> &'static str {
    match adapter.id() {
        "codex" => "codex",
        "claude-code" => "claude-code",
        "cursor" => "cursor",
        "gemini-cli" => "gemini-cli",
        "opencode" => "opencode",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_contains_supported_adapters() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let registry = AgentRegistry::new(AdapterEnvironment::with_home(tmp.path()), &BTreeMap::new());
        assert_eq!(
            registry.ids(),
            vec!["codex", "claude-code", "cursor", "gemini-cli", "opencode"]
        );
        assert!(registry.get("missing").is_err());
    }
}

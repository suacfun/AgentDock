//! Format-aware config parsing and minimal edits.
//!
//! JSONC updates use the CST API from `jsonc-parser`, preserving comments and
//! formatting outside the edited property. TOML updates use `toml_edit`.
//! Neither function writes the file; callers build an `OperationPlan` first.

use std::path::Path;

use agentdock_core::models::ConfigFormat;
use agentdock_core::{AgentDockError, Result};
use jsonc_parser::cst::{CstInputValue, CstRootNode};
use jsonc_parser::{ParseOptions, parse_to_serde_value};
use serde_json::{Map, Value};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value as TomlValue};

pub fn config_format_for_path(path: &Path) -> ConfigFormat {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("toml") => ConfigFormat::Toml,
        Some("yaml") | Some("yml") => ConfigFormat::Yaml,
        Some("jsonc") => ConfigFormat::Jsonc,
        _ => ConfigFormat::Json,
    }
}

/// Read and parse JSON/JSONC into a normal `serde_json::Value`.
pub fn parse_jsonc(text: &str, path: &Path) -> Result<Value> {
    parse_to_serde_value::<Value>(text, &ParseOptions::default())
        .map_err(|error| AgentDockError::parse(path, error))
}

/// Read and parse TOML into a normal JSON value. This is used for read-only
/// inspection; edits go through `toml_upsert_table`/`toml_remove_table`.
pub fn parse_toml(text: &str, path: &Path) -> Result<Value> {
    toml_edit::de::from_str::<Value>(text).map_err(|error| AgentDockError::parse(path, error))
}

pub fn read_config_text(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| AgentDockError::io_path("read configuration", path, e))
}

/// Set a property at a JSONC path, creating missing intermediate objects.
/// Existing comments and unrelated properties remain in the CST.
pub fn jsonc_set(text: &str, path: &[&str], value: Value) -> Result<String> {
    let root = CstRootNode::parse(text, &ParseOptions::default())
        .map_err(|error| AgentDockError::parse(Path::new("<jsonc>"), error))?;
    let input = json_to_cst_input(&value)?;
    if path.is_empty() {
        root.set_value(input);
        return Ok(root.to_string());
    }
    let mut object = root.object_value_or_set();
    for (index, key) in path.iter().enumerate() {
        if index + 1 == path.len() {
            match object.get(key) {
                Some(prop) => prop.set_value(input),
                None => {
                    object.append(key, input);
                }
            }
            return Ok(root.to_string());
        }
        object = match object.get(key) {
            Some(prop) => prop.object_value_or_set(),
            None => object
                .append(key, CstInputValue::Object(Vec::new()))
                .object_value_or_set(),
        };
    }
    Ok(root.to_string())
}

/// Remove a property at a JSONC path. Missing paths are a no-op so callers
/// can plan idempotent removals. Empty parent objects created elsewhere are not
/// automatically pruned.
pub fn jsonc_remove(text: &str, path: &[&str]) -> Result<String> {
    if path.is_empty() {
        return Err(AgentDockError::InvalidInput(
            "cannot remove the JSON document root".into(),
        ));
    }
    let root = CstRootNode::parse(text, &ParseOptions::default())
        .map_err(|error| AgentDockError::parse(Path::new("<jsonc>"), error))?;
    let mut object = match root.object_value() {
        Some(object) => object,
        None => return Ok(text.to_string()),
    };
    for key in &path[..path.len() - 1] {
        object = match object.get(key).and_then(|prop| prop.object_value()) {
            Some(next) => next,
            None => return Ok(text.to_string()),
        };
    }
    if let Some(prop) = object.get(path[path.len() - 1]) {
        prop.remove();
    }
    Ok(root.to_string())
}

fn json_to_cst_input(value: &Value) -> Result<CstInputValue> {
    match value {
        Value::Null => Ok(CstInputValue::Null),
        Value::Bool(v) => Ok(CstInputValue::Bool(*v)),
        Value::Number(v) => Ok(CstInputValue::Number(v.to_string())),
        Value::String(v) => Ok(CstInputValue::String(v.clone())),
        Value::Array(values) => values
            .iter()
            .map(json_to_cst_input)
            .collect::<Result<Vec<_>>>()
            .map(CstInputValue::Array),
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| Ok((key.clone(), json_to_cst_input(value)?)))
            .collect::<Result<Vec<_>>>()
            .map(CstInputValue::Object),
    }
}

/// Replace or create a TOML table at `path`. Other document content (including
/// comments outside the replaced table) is preserved by `toml_edit`.
pub fn toml_upsert_table(text: &str, path: &[&str], env: &Map<String, Value>) -> Result<String> {
    if path.is_empty() {
        return Err(AgentDockError::InvalidInput(
            "TOML table path must not be empty".into(),
        ));
    }
    let mut document = parse_document(text)?;
    let mut table = Table::new();
    for (key, value) in env {
        table.insert(key, Item::Value(json_to_toml_value(value)?));
    }
    upsert_table_recursive(document.as_table_mut(), path, table)?;
    Ok(document.to_string())
}

fn parse_document(text: &str) -> Result<DocumentMut> {
    text.parse::<DocumentMut>()
        .map_err(|error| AgentDockError::parse(Path::new("<toml>"), error))
}

fn upsert_table_recursive(parent: &mut Table, path: &[&str], new_table: Table) -> Result<()> {
    let (key, rest) = path
        .split_first()
        .ok_or_else(|| AgentDockError::InvalidInput("empty TOML table path".into()))?;
    if rest.is_empty() {
        parent.insert(key, Item::Table(new_table));
        return Ok(());
    }
    let entry = parent.entry(key).or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    let table = entry
        .as_table_mut()
        .ok_or_else(|| AgentDockError::Conflict(format!("TOML key '{key}' exists but is not a table")))?;
    upsert_table_recursive(table, rest, new_table)
}

/// Remove a TOML table if it exists. Missing paths are a no-op.
pub fn toml_remove_table(text: &str, path: &[&str]) -> Result<String> {
    if path.is_empty() {
        return Err(AgentDockError::InvalidInput(
            "TOML table path must not be empty".into(),
        ));
    }
    let mut document = parse_document(text)?;
    remove_table_recursive(document.as_table_mut(), path)?;
    Ok(document.to_string())
}

fn remove_table_recursive(parent: &mut Table, path: &[&str]) -> Result<()> {
    let (key, rest) = path
        .split_first()
        .ok_or_else(|| AgentDockError::InvalidInput("empty TOML table path".into()))?;
    if rest.is_empty() {
        parent.remove(key);
        return Ok(());
    }
    if let Some(item) = parent.get_mut(key) {
        let table = item
            .as_table_mut()
            .ok_or_else(|| AgentDockError::Conflict(format!("TOML key '{key}' exists but is not a table")))?;
        remove_table_recursive(table, rest)?;
    }
    Ok(())
}

fn json_to_toml_value(value: &Value) -> Result<TomlValue> {
    match value {
        Value::Null => Err(AgentDockError::InvalidInput(
            "TOML has no null value; remove the null field before writing".into(),
        )),
        Value::Bool(v) => Ok(TomlValue::from(*v)),
        Value::Number(v) => {
            if let Some(integer) = v.as_i64() {
                Ok(TomlValue::from(integer))
            } else if let Some(float) = v.as_f64() {
                Ok(TomlValue::from(float))
            } else {
                Err(AgentDockError::InvalidInput(format!(
                    "unsupported TOML number: {v}"
                )))
            }
        }
        Value::String(v) => Ok(TomlValue::from(v.as_str())),
        Value::Array(values) => {
            let mut array = Array::new();
            for value in values {
                array.push(json_to_toml_value(value)?);
            }
            Ok(TomlValue::Array(array))
        }
        Value::Object(map) => {
            let mut inline = InlineTable::new();
            for (key, value) in map {
                inline.insert(key, json_to_toml_value(value)?);
            }
            Ok(TomlValue::InlineTable(inline))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn jsonc_set_preserves_comments_and_unrelated_fields() {
        let source = r#"{
  // keep this comment
  "model": "gpt-test",
  "mcpServers": {
    "old": { "command": "old" } // old comment
  },
  "unknown": true
}"#;
        let output = jsonc_set(
            source,
            &["mcpServers", "new"],
            json!({"command": "npx", "args": ["-y", "server"]}),
        )
        .expect("set");
        assert!(output.contains("// keep this comment"));
        assert!(output.contains("\"model\": \"gpt-test\""));
        assert!(output.contains("\"unknown\": true"));
        assert!(output.contains("\"new\""));
        let parsed = parse_jsonc(&output, Path::new("config.json")).expect("parse");
        assert_eq!(parsed["mcpServers"]["new"]["command"], "npx");
    }

    #[test]
    fn jsonc_remove_keeps_other_entries() {
        let source = r#"{
  "mcpServers": {
    "a": { "command": "a" },
    "b": { "command": "b" }
  },
  "other": 1
}"#;
        let output = jsonc_remove(source, &["mcpServers", "a"]).expect("remove");
        let parsed = parse_jsonc(&output, Path::new("config.json")).expect("parse");
        assert!(parsed["mcpServers"].get("a").is_none());
        assert_eq!(parsed["mcpServers"]["b"]["command"], "b");
        assert_eq!(parsed["other"], 1);
    }

    #[test]
    fn toml_upsert_preserves_comments_and_other_servers() {
        let source = "# top comment\nmodel = \"test\"\n\n[mcp_servers.old]\ncommand = \"old\"\n\n# keep me\n[features]\nfoo = true\n";
        let mut entry = Map::new();
        entry.insert("command".into(), json!("npx"));
        entry.insert("args".into(), json!(["-y", "server"]));
        let output = toml_upsert_table(source, &["mcp_servers", "new"], &entry).expect("upsert");
        assert!(output.contains("# top comment"));
        assert!(output.contains("# keep me"));
        assert!(output.contains("[mcp_servers.old]"));
        assert!(output.contains("[mcp_servers.new]"));
        let parsed = parse_toml(&output, Path::new("config.toml")).expect("parse");
        assert_eq!(parsed["mcp_servers"]["new"]["command"], "npx");
        assert_eq!(parsed["features"]["foo"], true);
    }

    #[test]
    fn toml_remove_table_works() {
        let source = "[mcp_servers.a]\ncommand = \"a\"\n\n[mcp_servers.b]\ncommand = \"b\"\n";
        let output = toml_remove_table(source, &["mcp_servers", "a"]).expect("remove");
        let parsed = parse_toml(&output, Path::new("config.toml")).expect("parse");
        assert!(parsed["mcp_servers"].get("a").is_none());
        assert_eq!(parsed["mcp_servers"]["b"]["command"], "b");
    }

    #[test]
    fn null_is_rejected_for_toml() {
        let source = "";
        let mut entry = Map::new();
        entry.insert("command".into(), Value::Null);
        assert!(toml_upsert_table(source, &["mcp_servers", "x"], &entry).is_err());
    }
}

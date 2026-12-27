use std::time::Duration;

use agentdock_core::{AgentDockError, Result};
use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::Value;

const SEARCH_URL: &str = "https://api.github.com/search/repositories";
const PER_PAGE: u32 = 12;
const MAX_PAGE: u32 = 83;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubRepository {
    pub id: u64,
    pub name: String,
    pub full_name: String,
    pub html_url: String,
    pub description: Option<String>,
    pub stars: u64,
    pub forks: u64,
    pub language: Option<String>,
    pub updated_at: Option<String>,
    pub default_branch: Option<String>,
    pub license: Option<String>,
    pub topics: Vec<String>,
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubSearchResponse {
    pub query: String,
    pub page: u32,
    pub per_page: u32,
    pub total_count: u64,
    pub incomplete_results: bool,
    pub items: Vec<GithubRepository>,
}

fn github_client() -> Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("AgentDock/0.1")
        .build()
        .map_err(|error| AgentDockError::Network(format!("create GitHub search client: {error}")))
}

fn optional_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned)
}

fn repo_from_value(value: &Value) -> Option<GithubRepository> {
    let object = value.as_object()?;
    let id = object.get("id")?.as_u64()?;
    let name = object.get("name")?.as_str()?.to_string();
    let full_name = object.get("full_name")?.as_str()?.to_string();
    let html_url = object.get("html_url")?.as_str()?.to_string();
    let license = object
        .get("license")
        .and_then(Value::as_object)
        .and_then(|license| {
            optional_string(license.get("spdx_id"))
                .filter(|value| value != "NOASSERTION")
                .or_else(|| optional_string(license.get("name")))
        });
    let topics = object
        .get("topics")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some(GithubRepository {
        id,
        name,
        full_name,
        html_url,
        description: optional_string(object.get("description")),
        stars: object
            .get("stargazers_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        forks: object.get("forks_count").and_then(Value::as_u64).unwrap_or(0),
        language: optional_string(object.get("language")),
        updated_at: optional_string(object.get("updated_at")),
        default_branch: optional_string(object.get("default_branch")),
        license,
        topics,
        archived: object.get("archived").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn error_message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .filter(|message| !message.trim().is_empty())
        .unwrap_or_else(|| "GitHub returned an error response".into())
}

/// Search public GitHub repositories by keyword. Results are metadata only;
/// AgentDock still inspects the selected repository for SKILL.md before any
/// install plan is created.
pub fn search_github_repositories(query: &str, sort: &str, page: u32) -> Result<GithubSearchResponse> {
    let query = query.trim();
    if query.is_empty() {
        return Err(AgentDockError::InvalidInput(
            "GitHub search query is empty".into(),
        ));
    }
    if query.chars().count() > 256 {
        return Err(AgentDockError::InvalidInput(
            "GitHub search query is longer than 256 characters".into(),
        ));
    }
    let page = page.clamp(1, MAX_PAGE);
    let sort = match sort {
        "stars" => Some("stars"),
        "updated" => Some("updated"),
        "best" | "" => None,
        other => {
            return Err(AgentDockError::InvalidInput(format!(
                "unsupported GitHub search sort '{other}'; use best, stars, or updated"
            )));
        }
    };

    let mut params: Vec<(&str, String)> = vec![
        ("q", query.to_string()),
        ("per_page", PER_PAGE.to_string()),
        ("page", page.to_string()),
    ];
    if let Some(sort) = sort {
        params.push(("sort", sort.to_string()));
        params.push(("order", "desc".into()));
    }

    let mut url = url::Url::parse(SEARCH_URL)
        .map_err(|error| AgentDockError::Network(format!("invalid GitHub search URL: {error}")))?;
    {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in &params {
            pairs.append_pair(key, value);
        }
    }
    let client = github_client()?;
    let mut request = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Ok(token) = std::env::var("GITHUB_TOKEN") {
        let token = token.trim();
        if !token.is_empty() {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
    }
    let response = request
        .send()
        .map_err(|error| AgentDockError::Network(format!("GitHub search request failed: {error}")))?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().unwrap_or_default();
        return Err(AgentDockError::Network(format!(
            "GitHub search failed (HTTP {}): {}",
            status.as_u16(),
            error_message(&body)
        )));
    }
    let value: Value = response
        .json()
        .map_err(|error| AgentDockError::Network(format!("parse GitHub search response: {error}")))?;
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(repo_from_value).collect())
        .unwrap_or_default();
    Ok(GithubSearchResponse {
        query: query.to_string(),
        page,
        per_page: PER_PAGE,
        total_count: value.get("total_count").and_then(Value::as_u64).unwrap_or(0),
        incomplete_results: value
            .get("incomplete_results")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        items,
    })
}

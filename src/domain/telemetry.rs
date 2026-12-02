//! Hook telemetry normalization, secret redaction, and deduplication.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HookEventType {
    PostToolUse,
    SubagentStop,
    TaskCompleted,
    SessionStart,
    SessionEnd,
}

impl HookEventType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PostToolUse => "PostToolUse",
            Self::SubagentStop => "SubagentStop",
            Self::TaskCompleted => "TaskCompleted",
            Self::SessionStart => "SessionStart",
            Self::SessionEnd => "SessionEnd",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "PostToolUse" => Some(Self::PostToolUse),
            "SubagentStop" => Some(Self::SubagentStop),
            "TaskCompleted" => Some(Self::TaskCompleted),
            "SessionStart" => Some(Self::SessionStart),
            "SessionEnd" => Some(Self::SessionEnd),
            _ => None,
        }
    }
}

/// Recursively redacts sensitive keys and truncates oversized strings (> 2048 bytes).
pub fn redact_json_args(value: &Value, redact_keys: &[String]) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if redact_keys
                    .iter()
                    .any(|rk| lower.contains(&rk.to_ascii_lowercase()))
                {
                    out.insert(k.clone(), Value::String("[REDACTED]".to_string()));
                } else {
                    out.insert(k.clone(), redact_json_args(v, redact_keys));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|v| redact_json_args(v, redact_keys))
                .collect(),
        ),
        Value::String(s) => {
            let lower = s.to_ascii_lowercase();
            if lower.starts_with("bearer ") || lower.starts_with("sk-") {
                Value::String("[REDACTED]".to_string())
            } else if s.len() > 2048 {
                let prefix: String = s.chars().take(512).collect();
                Value::String(format!("{prefix}...[truncated {} bytes]", s.len()))
            } else {
                Value::String(s.clone())
            }
        }
        other => other.clone(),
    }
}

/// Computes deterministic SHA-256 deduplication key for an evidence event.
pub fn compute_dedup_key(
    agent_id: &str,
    event_type: &str,
    tool_name: Option<&str>,
    observed_at: &str,
    canonical_args: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(agent_id.as_bytes());
    hasher.update(b"|");
    hasher.update(event_type.as_bytes());
    hasher.update(b"|");
    hasher.update(tool_name.unwrap_or("").as_bytes());
    hasher.update(b"|");
    hasher.update(observed_at.as_bytes());
    hasher.update(b"|");
    hasher.update(canonical_args.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn redacts_sensitive_keys_and_bearer_values() {
        let input = json!({
            "file_path": "src/main.rs",
            "api_key": "secret123",
            "nested": { "Authorization": "Bearer abc.def" }
        });
        let keys = vec!["api_key".to_string(), "authorization".to_string()];
        let out = redact_json_args(&input, &keys);
        assert_eq!(out["file_path"], "src/main.rs");
        assert_eq!(out["api_key"], "[REDACTED]");
        assert_eq!(out["nested"]["Authorization"], "[REDACTED]");
    }
}

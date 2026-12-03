//! Messaging domain types and deterministic `plain` / `@mention` / `#inject` parser.

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::domain::DomainError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingType {
    Plain,
    Mention,
}

impl RoutingType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Mention => "mention",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Normal,
    High,
    Override,
}

impl Priority {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::High => "high",
            Self::Override => "override",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "normal" => Some(Self::Normal),
            "high" => Some(Self::High),
            "override" => Some(Self::Override),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    Pending,
    Delivered,
    GatedApproval,
    Acked,
    Rejected,
}

impl DeliveryState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Delivered => "delivered",
            Self::GatedApproval => "gated_approval",
            Self::Acked => "acked",
            Self::Rejected => "rejected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedComposerInput {
    Inject {
        target_agent: String,
        text: String,
    },
    Message {
        routing_type: RoutingType,
        receivers: Vec<String>,
        body: String,
    },
}

fn inject_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^#([A-Za-z0-9][A-Za-z0-9_-]{0,31})(?:\s+([\s\S]*))?$").unwrap())
}

fn mention_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?:^|[\s(\["])@([A-Za-z0-9][A-Za-z0-9_-]{0,31})(?:$|[\s,.:;\)\]])"#).unwrap()
    })
}

/// Parses human composer input into `#inject`, `@mention`, or `plain`.
pub fn parse_composer_input<F>(
    raw_text: &str,
    has_attachments: bool,
    agent_exists: F,
) -> Result<ParsedComposerInput, DomainError>
where
    F: Fn(&str) -> bool,
{
    let trimmed = raw_text.trim();

    if trimmed.starts_with('#') {
        let caps = inject_regex().captures(trimmed).ok_or_else(|| {
            DomainError::InvalidInput("Invalid '#' terminal injection syntax".to_string())
        })?;
        let handle = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
        if !agent_exists(handle) {
            return Err(DomainError::InvalidInput(format!(
                "Unknown agent '#{handle}'"
            )));
        }
        let remainder = caps.get(2).map(|m| m.as_str().trim()).unwrap_or_default();
        if remainder.is_empty() {
            return Err(DomainError::InvalidInput(
                "Terminal injection text cannot be empty".to_string(),
            ));
        }
        return Ok(ParsedComposerInput::Inject {
            target_agent: handle.to_string(),
            text: remainder.to_string(),
        });
    }

    let body = if trimmed.is_empty() {
        if has_attachments {
            "[Attachment]".to_string()
        } else {
            return Err(DomainError::InvalidInput(
                "Message body cannot be empty".to_string(),
            ));
        }
    } else {
        raw_text.to_string()
    };

    let mut seen = HashSet::new();
    let mut receivers = Vec::new();
    for caps in mention_regex().captures_iter(&body) {
        let handle = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
        if !agent_exists(handle) {
            return Err(DomainError::InvalidInput(format!(
                "Unknown agent '@{handle}'"
            )));
        }
        if seen.insert(handle.to_string()) {
            receivers.push(handle.to_string());
        }
    }

    if receivers.is_empty() {
        Ok(ParsedComposerInput::Message {
            routing_type: RoutingType::Plain,
            receivers: vec!["*".to_string()],
            body,
        })
    } else {
        Ok(ParsedComposerInput::Message {
            routing_type: RoutingType::Mention,
            receivers,
            body,
        })
    }
}

/// Validates and normalizes MCP `receivers` argument.
pub fn normalize_mcp_receivers<F>(
    raw_receivers: &[String],
    agent_exists: F,
) -> Result<(RoutingType, Vec<String>), DomainError>
where
    F: Fn(&str) -> bool,
{
    if raw_receivers.is_empty() {
        return Ok((RoutingType::Plain, vec!["*".to_string()]));
    }

    let has_wildcard = raw_receivers.iter().any(|r| r.trim() == "*");
    if has_wildcard {
        if raw_receivers.len() > 1 {
            return Err(DomainError::InvalidInput(
                "Cannot mix wildcard '*' with targeted recipients".to_string(),
            ));
        }
        return Ok((RoutingType::Plain, vec!["*".to_string()]));
    }

    let mut seen = HashSet::new();
    let mut normalized = Vec::new();
    for r in raw_receivers {
        let handle = r.trim().strip_prefix('@').unwrap_or(r.trim());
        if handle.is_empty() || !agent_exists(handle) {
            return Err(DomainError::InvalidInput(format!(
                "Unknown agent '@{handle}'"
            )));
        }
        if seen.insert(handle.to_string()) {
            normalized.push(handle.to_string());
        }
    }

    Ok((RoutingType::Mention, normalized))
}

/// Derives a concise abstract from body text when omitted by the web composer.
pub fn derive_abstract(body: &str) -> String {
    let first_line = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("[Attachment]");

    let mut out = String::new();
    for (idx, ch) in first_line.chars().enumerate() {
        if idx >= 117 {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exists(h: &str) -> bool {
        matches!(h, "coder-1" | "reviewer")
    }

    #[test]
    fn parses_plain_and_ignores_emails() {
        let parsed = parse_composer_input("check user@example.com for details", false, exists)
            .expect("plain parse");
        assert!(matches!(
            parsed,
            ParsedComposerInput::Message {
                routing_type: RoutingType::Plain,
                ..
            }
        ));
    }

    #[test]
    fn parses_mentions_and_rejects_unknown_handles() {
        let parsed = parse_composer_input("please @coder-1 review", false, exists).unwrap();
        assert_eq!(
            parsed,
            ParsedComposerInput::Message {
                routing_type: RoutingType::Mention,
                receivers: vec!["coder-1".to_string()],
                body: "please @coder-1 review".to_string(),
            }
        );
        assert!(parse_composer_input("@ghost hi", false, exists).is_err());
    }

    #[test]
    fn parses_inject_prefix_and_rejects_mixed_mcp_receivers() {
        let inj = parse_composer_input("#coder-1 fix var", false, exists).unwrap();
        assert_eq!(
            inj,
            ParsedComposerInput::Inject {
                target_agent: "coder-1".to_string(),
                text: "fix var".to_string(),
            }
        );
        assert!(
            normalize_mcp_receivers(&["*".to_string(), "@coder-1".to_string()], exists).is_err()
        );
    }
}

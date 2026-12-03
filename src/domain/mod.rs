//! Shared domain types and validated state transitions.

#![allow(dead_code)]

pub mod agents;
pub mod approvals;
pub mod messaging;
pub mod telemetry;
pub mod ticketing;

/// Domain-level validation and state-machine errors.
#[derive(Debug, thiserror::Error)]
pub enum DomainError {
    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("invalid state transition from `{from}` to `{to}`: {reason}")]
    InvalidTransition {
        from: String,
        to: String,
        reason: String,
    },

    #[error("forbidden: {0}")]
    Forbidden(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("conflict: {0}")]
    Conflict(String),
}

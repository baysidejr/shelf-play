//! Theme documents: typed models and the validation shared by Studio, MCP and the installer.

mod catalog;
#[rustfmt::skip]
mod generated;
mod validate;

use serde_json::Value;

pub use generated::*;
pub use validate::{Code, Issue, Severity, validate};

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("the document is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the document has {} issue(s)", .0.len())]
    Invalid(Vec<Issue>),
}

impl Theme {
    /// Parses a draft. Warnings are allowed here but block an export.
    pub fn parse(json: &str) -> Result<Self, ThemeError> {
        let value: Value = serde_json::from_str(json)?;
        let issues = validate(&value);
        if issues.iter().any(|issue| issue.severity == Severity::Error) {
            return Err(ThemeError::Invalid(issues));
        }
        Ok(serde_json::from_value(value)?)
    }
}

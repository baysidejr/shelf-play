use serde::{Deserialize, Serialize};
use theme_model::{Code, Issue, Severity};

const MAX_PROBLEMS: usize = 256;

/// One thing to fix in a document, as authoring clients see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// JSON Pointer to the offending value.
    pub path: String,
    pub message: String,
    pub severity: Severity,
    pub repair: String,
}

impl Problem {
    pub fn error(path: impl Into<String>, message: impl Into<String>, repair: &str) -> Self {
        Self {
            path: path.into(),
            message: message.into().chars().take(2048).collect(),
            severity: Severity::Error,
            repair: repair.into(),
        }
    }
}

impl From<history_model::Issue> for Problem {
    fn from(issue: history_model::Issue) -> Self {
        Self::error(issue.path, issue.message, issue.repair)
    }
}

impl From<Issue> for Problem {
    fn from(issue: Issue) -> Self {
        let (message, repair) = match issue.code {
            Code::BadReference => (
                "This ID does not exist here.",
                "Use an ID that exists on the same screen, or add the missing item first.",
            ),
            Code::DuplicateId => ("This ID is already in use.", "Choose a different ID."),
            Code::FocusUnreachable => (
                "The remote cannot reach this control.",
                "Point another control's nav at it.",
            ),
            Code::InvalidValue => (
                "This value has the wrong type or is out of range.",
                "Check the property's type and limits in the theme schema.",
            ),
            Code::MissingProperty => ("A required property is missing.", "Add the property."),
            Code::OutOfBounds => (
                "This control extends past the canvas.",
                "Keep it within 1920 by 1080.",
            ),
            Code::UnknownAction => (
                "This action does not exist.",
                "Choose an action from the catalog.",
            ),
            Code::UnknownBinding => (
                "This binding does not exist.",
                "Choose a binding from the catalog.",
            ),
            Code::UnknownComponent => (
                "This kind of control does not exist.",
                "Choose a component from the catalog.",
            ),
            Code::UnknownProperty => ("This property does not exist.", "Remove the property."),
            Code::UnsupportedProperty => (
                "This kind of control does not support the property.",
                "Remove the property or change the kind.",
            ),
        };
        Self {
            path: issue.path,
            message: format!("{}: {message}", issue.code.name()),
            severity: issue.severity,
            repair: repair.into(),
        }
    }
}

/// A refused request. Nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{code}: {message}")]
pub struct StudioError {
    pub code: String,
    pub message: String,
    /// True only when sending the same request again might work.
    pub retryable: bool,
    pub issues: Vec<Problem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_revision: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_ids: Option<Vec<String>>,
}

impl StudioError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into().chars().take(1024).collect(),
            retryable: false,
            issues: Vec::new(),
            current_revision: None,
            changed_ids: None,
        }
    }

    pub fn invalid_document(mut issues: Vec<Problem>) -> Self {
        issues.truncate(MAX_PROBLEMS);
        Self {
            issues,
            ..Self::new(
                "INVALID_DOCUMENT",
                "The batch was refused. Nothing changed.",
            )
        }
    }
}

impl From<sqlx::Error> for StudioError {
    fn from(error: sqlx::Error) -> Self {
        // The detail can hold a path, so it goes to the service's own log only.
        eprintln!("studio-core: storage failed: {error}");
        Self {
            retryable: true,
            ..Self::new(
                "STORAGE_FAILED",
                "The project store could not finish the request. Retry with the same operation ID.",
            )
        }
    }
}

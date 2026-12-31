//! How a command tells the pages that it failed.

use ntfy_shuo_core::accounts::AccountError;
use ntfy_shuo_core::actions::ActionError;
use ntfy_shuo_core::attachments::AttachmentError;
use ntfy_shuo_core::client::ClientError;
use ntfy_shuo_core::engine::ConnectionProblem;
use ntfy_shuo_core::store::StoreError;
use serde::Serialize;

/// A failure as the pages get it: `kind` picks the text to show, in the user's language, and
/// `detail` is the failure in the program's own words, for the curious.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandError {
    pub kind: &'static str,
    pub detail: String,
}

pub type CommandResult<T> = Result<T, CommandError>;

impl CommandError {
    pub fn new(kind: &'static str, detail: impl ToString) -> Self {
        Self {
            kind,
            detail: detail.to_string(),
        }
    }

    pub fn not_found() -> Self {
        Self::new("notFound", "there is no such entry")
    }
}

impl From<ClientError> for CommandError {
    fn from(error: ClientError) -> Self {
        let kind = match ConnectionProblem::of(&error) {
            ConnectionProblem::Unreachable => "unreachable",
            ConnectionProblem::Certificate => "certificate",
            ConnectionProblem::Unauthorized => "unauthorized",
            ConnectionProblem::Forbidden => "forbidden",
            ConnectionProblem::RateLimited => "rateLimited",
            ConnectionProblem::ServerError => "serverError",
            ConnectionProblem::NotNtfy => "notNtfy",
            ConnectionProblem::Storage => "storage",
        };
        Self::new(kind, error)
    }
}

impl From<StoreError> for CommandError {
    fn from(error: StoreError) -> Self {
        let kind = match error {
            StoreError::Duplicate => "duplicate",
            StoreError::NotFound => "notFound",
            StoreError::InvalidTopic => "invalidTopic",
            StoreError::TooNew => "tooNew",
            StoreError::Sqlite(_) | StoreError::Damaged(_) => "storage",
        };
        Self::new(kind, error)
    }
}

impl From<AccountError> for CommandError {
    fn from(error: AccountError) -> Self {
        let kind = match error {
            AccountError::Client(error) => return error.into(),
            AccountError::Store(error) => return error.into(),
            AccountError::InvalidAddress(_) => "invalidAddress",
            AccountError::AlreadyAdded => "alreadyAdded",
            AccountError::NotFound => "notFound",
            AccountError::TokensUnsupported => "tokensUnsupported",
            AccountError::Secrets(_) => "secrets",
        };
        Self::new(kind, error)
    }
}

impl From<AttachmentError> for CommandError {
    fn from(error: AttachmentError) -> Self {
        let kind = match error {
            AttachmentError::Missing => "notFound",
            AttachmentError::InvalidAddress => "invalidAddress",
            AttachmentError::Expired => "expired",
            AttachmentError::TooLarge(_) => "tooLarge",
            AttachmentError::NotAnImage => "notAnImage",
            AttachmentError::Refused(_) => "refused",
            AttachmentError::Unreachable(_) => "unreachable",
            AttachmentError::Storage(_) => "storage",
        };
        Self::new(kind, error)
    }
}

impl From<ActionError> for CommandError {
    fn from(error: ActionError) -> Self {
        let kind = match error {
            ActionError::InvalidAddress => "invalidAddress",
            ActionError::InvalidMethod(_) => "invalidRequest",
            ActionError::Refused(_) => "refused",
            ActionError::Timeout => "timeout",
            ActionError::Unreachable(_) => "unreachable",
        };
        Self::new(kind, error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_named_for_the_pages() {
        let refused: CommandError = AccountError::Client(ClientError::Unauthorized).into();
        assert_eq!(refused.kind, "unauthorized");
        let twice: CommandError = AccountError::Store(StoreError::Duplicate).into();
        assert_eq!(twice.kind, "duplicate");
        let gone: CommandError = AttachmentError::Expired.into();
        assert_eq!(
            serde_json::to_value(&gone).unwrap(),
            serde_json::json!({
                "kind": "expired",
                "detail": "the server no longer has the attachment"
            })
        );
    }
}

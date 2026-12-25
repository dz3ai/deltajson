//! Error type for strict stream completion.

/// Error returned by [`crate::Parser::finish`] when the stream is not a
/// single, complete, strictly valid JSON document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishError {
    /// The stream ended while a value was still open (unclosed string,
    /// bracket, or an incomplete literal/number).
    UnexpectedEnd,
    /// Content followed the completed top-level value that is not valid
    /// JSON whitespace.
    TrailingCharacters(String),
    /// A second top-level value appeared after the first completed one.
    /// [`crate::Parser::snapshot`] still returns the first value.
    MultipleTopLevel,
    /// Nesting exceeded the configured depth limit; content beyond the
    /// limit was consumed and discarded.
    DepthLimitExceeded,
    /// A structural syntax error (not a mere truncation) occurred while
    /// streaming. The parser froze at the last valid state; snapshot
    /// returns that frozen reconstruction.
    InvalidSyntax(String),
}

impl std::fmt::Display for FinishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FinishError::UnexpectedEnd => {
                write!(f, "stream ended before a complete value")
            }
            FinishError::TrailingCharacters(what) => {
                write!(f, "invalid content after the top-level value: {what}")
            }
            FinishError::MultipleTopLevel => {
                write!(f, "a second top-level document followed the first")
            }
            FinishError::DepthLimitExceeded => {
                write!(f, "nesting exceeded the depth limit")
            }
            FinishError::InvalidSyntax(what) => {
                write!(f, "structural syntax error while streaming: {what}")
            }
        }
    }
}

impl std::error::Error for FinishError {}

#[cfg(test)]
mod display_tests {
    use super::FinishError;

    #[test]
    fn display_is_human_readable() {
        assert_eq!(
            FinishError::UnexpectedEnd.to_string(),
            "stream ended before a complete value"
        );
        assert!(FinishError::TrailingCharacters("xx".to_string())
            .to_string()
            .contains("invalid content after the top-level value"));
        assert_eq!(
            FinishError::MultipleTopLevel.to_string(),
            "a second top-level document followed the first"
        );
        assert_eq!(
            FinishError::DepthLimitExceeded.to_string(),
            "nesting exceeded the depth limit"
        );
        assert!(FinishError::InvalidSyntax("x".to_string())
            .to_string()
            .starts_with("structural syntax error"));
    }
}

#[cfg(test)]
mod tests {
    use super::FinishError;

    #[test]
    fn variants_are_constructible_and_comparable() {
        let variants = [
            FinishError::TrailingCharacters("x".to_string()),
            FinishError::UnexpectedEnd,
            FinishError::MultipleTopLevel,
            FinishError::DepthLimitExceeded,
            FinishError::InvalidSyntax("x".to_string()),
        ];
        assert_eq!(
            variants[0],
            FinishError::TrailingCharacters("x".to_string())
        );
        assert_ne!(
            variants[0],
            FinishError::TrailingCharacters("y".to_string())
        );
        assert_eq!(variants[1], FinishError::UnexpectedEnd);
        assert_eq!(variants[2], FinishError::MultipleTopLevel);
        assert_eq!(variants[3], FinishError::DepthLimitExceeded);
        assert_eq!(variants[4], FinishError::InvalidSyntax("x".to_string()));
        let _ = format!("{:?}", variants);
    }
}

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

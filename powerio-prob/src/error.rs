//! Failures the problem instance builders raise.
//!
//! [`Error`] carries what this crate constructs and wraps the crates beneath
//! it, so `?` moves a failure across the boundary without restating it. A
//! caller that only wants the coarse split reads [`Error::category`], which is
//! the same taxonomy every powerio surface uses.

use powerio_core::DiagnosticInfo;
use thiserror::Error as ThisError;

use crate::diagnostics::codes;

/// A problem instance failure.
#[derive(Debug, ThisError)]
#[non_exhaustive]
pub enum Error {
    /// A failure from the balanced model, its readers, or its writers.
    #[error(transparent)]
    Transmission(#[from] powerio_tx::Error),

    /// A registered PowerIO core diagnostic raised by a typed calculation
    /// contract, retaining its original code, category, and message.
    #[error(transparent)]
    Core(#[from] powerio_core::Error),

    /// An underlying I/O failure reading or writing a file.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl Error {
    /// The registry entry for this error. The match is exhaustive over the
    /// variant set, so a new variant must be coded here before it compiles.
    #[must_use]
    pub fn code(&self) -> &'static DiagnosticInfo {
        match self {
            Error::Transmission(inner) => inner.code(),
            Error::Core(inner) => inner
                .info()
                .unwrap_or(&codes::BUILD_CONTINGENCY_FAILURE_MESSAGE_INVALID),
            Error::Io(_) => &codes::READ_INSTANCE_IO_FAILED,
        }
    }

    /// Classify this error, using the hub's taxonomy.
    ///
    /// The match is exhaustive over the variant set, so a new variant must be
    /// classified here before it compiles.
    #[must_use]
    pub fn category(&self) -> powerio_tx::ErrorCategory {
        use powerio_tx::ErrorCategory as C;
        match self {
            Error::Transmission(inner) => inner.category(),
            Error::Core(inner) => inner.category(),
            Error::Io(_) => C::Io,
        }
    }
}

/// The result type every fallible entry point in this crate returns.
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;
    use powerio_tx::ErrorCategory::Parse;

    // Every error is a diagnostic that ended the operation, so the code's
    // published category and `category()` are one fact.
    #[test]
    fn every_error_code_publishes_the_category_the_variant_reports() {
        let every: Vec<Error> = vec![
            powerio_tx::Error::MissingField("gen").into(),
            powerio_core::Error::new(
                &codes::BUILD_CONTINGENCY_ID_INVALID,
                "invalid contingency identity",
            )
            .into(),
            std::io::Error::from(std::io::ErrorKind::NotFound).into(),
        ];
        for error in &every {
            assert_eq!(
                error.code().category,
                Some(error.category()),
                "{}",
                error.code().code
            );
        }
    }

    #[test]
    fn a_core_diagnostic_keeps_its_registered_code_and_category() {
        let error: Error = powerio_core::Error::new(
            &codes::BUILD_CONTINGENCY_ID_INVALID,
            "invalid contingency identity",
        )
        .into();
        assert_eq!(error.code().code, "BUILD.CONTINGENCY.ID_INVALID");
        assert_eq!(error.category(), powerio_tx::ErrorCategory::Data);
        assert!(error.to_string().contains("invalid contingency identity"));
    }

    #[test]
    fn a_wrapped_hub_error_keeps_its_own_category_and_message() {
        let wrapped: Error = powerio_tx::Error::MissingField("gen").into();
        assert_eq!(wrapped.category(), Parse);
        assert_eq!(
            wrapped.to_string(),
            powerio_tx::Error::MissingField("gen").to_string()
        );
    }
}

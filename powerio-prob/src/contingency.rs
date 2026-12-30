//! Shared identity and failure data for DC contingency inputs and results.

use serde::{Deserialize, Deserializer, Serialize};

use crate::diagnostics::codes;

pub(crate) fn contingency_error(
    info: &'static powerio_core::DiagnosticInfo,
    message: impl Into<String>,
) -> crate::Error {
    powerio_core::Error::new(info, message).into()
}

/// Machine-readable reason a contingency produced no DC power-flow solution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum DcContingencyFailureKind {
    /// The requested action is malformed or incompatible with its component.
    InvalidAction,
    /// An outage references no equipment in the base calculation.
    UnknownEquipment,
    /// An outage identity resolves to more than one equipment row.
    AmbiguousEquipment,
    /// The requested equipment is already out of service.
    EquipmentNotInService,
    /// A valid outage could not be converted into a calculation input.
    PreparationFailure,
    /// The outage leaves an energized island without a reference.
    Islanding,
    /// The selected numerical backend failed without returning a solution.
    SolverFailure,
    /// A backend returned a missing, truncated, or shape-inconsistent measurement payload.
    IncompleteMeasurements,
    /// The selected backend does not support this case or model feature.
    Unsupported,
}

/// A structured no-solution outcome for one contingency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DcContingencyFailure {
    kind: DcContingencyFailureKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostic_code: Option<String>,
    message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredDcContingencyFailure {
    kind: DcContingencyFailureKind,
    #[serde(default)]
    diagnostic_code: Option<String>,
    message: String,
}

impl<'de> Deserialize<'de> for DcContingencyFailure {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = StoredDcContingencyFailure::deserialize(deserializer)?;
        let mut failure =
            Self::new(stored.kind, stored.message).map_err(serde::de::Error::custom)?;
        if let Some(code) = stored.diagnostic_code {
            failure = failure
                .with_diagnostic_code(code)
                .map_err(serde::de::Error::custom)?;
        }
        Ok(failure)
    }
}

impl DcContingencyFailure {
    /// Create a failure outcome with a stable category and explanatory text.
    pub fn new(
        kind: DcContingencyFailureKind,
        message: impl Into<String>,
    ) -> Result<Self, crate::Error> {
        let message = message.into();
        if message.trim().is_empty() || message.contains('\0') || message.len() > 4096 {
            return Err(contingency_error(
                &codes::BUILD_CONTINGENCY_FAILURE_MESSAGE_INVALID,
                "contingency failure text must be nonempty, contain no NUL, and fit within 4096 UTF-8 bytes",
            ));
        }
        Ok(Self {
            kind,
            diagnostic_code: None,
            message,
        })
    }

    /// Attach a PowerIO diagnostic code for machine-readable downstream
    /// classification. The code's syntax is validated; registry membership is
    /// not required because downstream consumers may extend the registry.
    pub fn with_diagnostic_code(
        mut self,
        code: impl Into<String>,
    ) -> Result<Self, crate::Error> {
        let code = powerio_core::DiagnosticCode::new(code)?;
        self.diagnostic_code = Some(code.as_str().to_owned());
        Ok(self)
    }

    /// The originating diagnostic code, when the producer supplied one.
    #[must_use]
    pub fn diagnostic_code(&self) -> Option<&str> {
        self.diagnostic_code.as_deref()
    }

    /// Construct an internal failure while bounding backend-provided text.
    pub(crate) fn from_preparation(
        kind: DcContingencyFailureKind,
        diagnostic_code: Option<&str>,
        message: impl Into<String>,
    ) -> Self {
        let message = message.into();
        let mut bounded = String::with_capacity(message.len().min(4096));
        for character in message.chars() {
            if character == '\0' {
                continue;
            }
            if bounded.len() + character.len_utf8() > 4096 {
                break;
            }
            bounded.push(character);
        }
        let message = if bounded.trim().is_empty() {
            "contingency preparation failed".to_owned()
        } else {
            bounded
        };
        Self {
            kind,
            diagnostic_code: diagnostic_code.map(str::to_owned),
            message,
        }
    }

    /// The stable machine-readable failure category.
    #[must_use]
    pub const fn kind(&self) -> DcContingencyFailureKind {
        self.kind
    }

    /// Explanatory backend or preparation message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

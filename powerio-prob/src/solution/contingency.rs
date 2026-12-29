//! Portable outcomes for DC contingency studies.
//!
//! The report records one outcome for every requested case. Independent solver
//! results may arrive in any order; the report restores the original request
//! order and verifies each solution's calculation-input identity.

use std::{collections::BTreeMap, sync::Arc};

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    diagnostics::codes,
    instance::{ContingencyId, DcContingencyInstance},
    solution::DcPfSolution,
};

fn contingency_error(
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

    /// Attach a registered PowerIO diagnostic code for machine-readable
    /// downstream classification.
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

/// Outcome of one requested contingency.
///
/// A returned solution is retained even when its termination is not
/// converged. Consumers inspect the solution's Termination value to distinguish
/// convergence, iteration limits, infeasibility, and other solver states.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DcContingencyOutcome {
    /// The backend returned a typed solution for this case's exact input.
    Solution(DcPfSolution),
    /// No typed solution was available for this case.
    Failed(DcContingencyFailure),
}

/// One outcome associated with a stable contingency identity.
#[derive(Clone, Debug)]
pub struct DcContingencyResult {
    contingency_id: ContingencyId,
    outcome: DcContingencyOutcome,
}

impl DcContingencyResult {
    /// Associate an outcome with one stable case identity.
    #[must_use]
    pub fn new(contingency_id: ContingencyId, outcome: DcContingencyOutcome) -> Self {
        Self {
            contingency_id,
            outcome,
        }
    }

    /// Stable identity of the requested case.
    #[must_use]
    pub fn contingency_id(&self) -> &ContingencyId {
        &self.contingency_id
    }

    /// The solver or preparation outcome.
    #[must_use]
    pub fn outcome(&self) -> &DcContingencyOutcome {
        &self.outcome
    }
}

/// Complete report for one DC contingency input.
///
/// Construction requires exactly one outcome for every requested case. A
/// solution must share the exact prepared instance held by that case. A case
/// whose preparation failed can only be represented by that original failure.
#[derive(Clone, Debug)]
pub struct DcContingencyReport {
    instance: Arc<DcContingencyInstance>,
    base_outcome: Option<DcContingencyOutcome>,
    results: Vec<DcContingencyResult>,
    result_indices: BTreeMap<ContingencyId, usize>,
}

impl DcContingencyReport {
    /// Assemble a complete report.
    ///
    /// Result arrival order is irrelevant; stored results follow the original
    /// request order. Missing, duplicate, unknown, or mismatched results are
    /// rejected rather than silently paired by position or display label.
    ///
    /// # Errors
    /// A result is missing, duplicated, unknown, or carries a solution tied to
    /// a different calculation input.
    pub fn new(
        instance: Arc<DcContingencyInstance>,
        results: Vec<DcContingencyResult>,
    ) -> Result<Self, crate::Error> {
        if results.len() != instance.cases().len() {
            return Err(contingency_error(
                &codes::BUILD_CONTINGENCY_RESULT_COVERAGE,
                format!(
                    "report has {} outcomes for {} requested contingencies",
                    results.len(),
                    instance.cases().len()
                ),
            ));
        }

        let mut by_id = BTreeMap::new();
        for result in results {
            let case = instance.case(result.contingency_id()).ok_or_else(|| {
                contingency_error(
                    &codes::BUILD_CONTINGENCY_RESULT_ID_UNKNOWN,
                    format!(
                        "report contains unknown contingency identity '{}'",
                        result.contingency_id()
                    ),
                )
            })?;

            if by_id.contains_key(result.contingency_id()) {
                return Err(contingency_error(
                    &codes::BUILD_CONTINGENCY_RESULT_ID_DUPLICATE,
                    format!(
                        "report contains more than one outcome for contingency '{}'",
                        result.contingency_id()
                    ),
                ));
            }

            match (case.shared_instance(), case.preparation_failure(), result.outcome()) {
                (Some(expected), _, DcContingencyOutcome::Solution(solution)) => {
                    if !Arc::ptr_eq(&solution.shared_instance(), &expected) {
                        return Err(contingency_error(
                            &codes::BUILD_CONTINGENCY_RESULT_INSTANCE_MISMATCH,
                            format!(
                                "solution for contingency '{}' is attached to a different calculation input",
                                result.contingency_id()
                            ),
                        ));
                    }
                }
                (Some(_), _, DcContingencyOutcome::Failed(_)) => {}
                (None, Some(expected), DcContingencyOutcome::Failed(actual))
                    if actual == expected => {}
                (None, _, _) => {
                    return Err(contingency_error(
                        &codes::BUILD_CONTINGENCY_RESULT_INSTANCE_MISMATCH,
                        format!(
                            "contingency '{}' has no prepared calculation input and must retain its preparation failure",
                            result.contingency_id()
                        ),
                    ));
                }
            }

            by_id.insert(result.contingency_id().clone(), result);
        }

        let mut ordered = Vec::with_capacity(instance.cases().len());
        for case in instance.cases() {
            let result = by_id.remove(case.id()).ok_or_else(|| {
                contingency_error(
                    &codes::BUILD_CONTINGENCY_RESULT_COVERAGE,
                    format!(
                        "report is missing an outcome for contingency '{}'",
                        case.id()
                    ),
                )
            })?;
            ordered.push(result);
        }

        let result_indices = ordered
            .iter()
            .enumerate()
            .map(|(index, result)| (result.contingency_id().clone(), index))
            .collect();

        Ok(Self {
            instance,
            base_outcome: None,
            results: ordered,
            result_indices,
        })
    }

    /// Attach the optional base-case outcome after verifying that any solution
    /// is tied to the exact base calculation instance.
    ///
    /// Consumers that do not solve the base case may leave it absent; a
    /// nonconverged typed solution retains its original termination state.
    ///
    /// # Errors
    /// A solution was constructed against a different base calculation input.
    pub fn with_base_outcome(
        mut self,
        outcome: DcContingencyOutcome,
    ) -> Result<Self, crate::Error> {
        if self.base_outcome.is_some() {
            return Err(contingency_error(
                &codes::BUILD_CONTINGENCY_BASE_OUTCOME_DUPLICATE,
                "the report already contains a base-case outcome",
            ));
        }
        if let DcContingencyOutcome::Solution(solution) = &outcome {
            if !Arc::ptr_eq(
                &solution.shared_instance(),
                &self.instance.shared_base_instance(),
            ) {
                return Err(contingency_error(
                    &codes::BUILD_CONTINGENCY_RESULT_INSTANCE_MISMATCH,
                    "the base-case solution is attached to a different DC calculation input",
                ));
            }
        }
        self.base_outcome = Some(outcome);
        Ok(self)
    }

    /// The optional base-case outcome, if that calculation was run.
    #[must_use]
    pub fn base_outcome(&self) -> Option<&DcContingencyOutcome> {
        self.base_outcome.as_ref()
    }

    /// The exact input study this report covers.
    #[must_use]
    pub fn instance(&self) -> &DcContingencyInstance {
        &self.instance
    }

    /// Shared owner of the input study.
    #[must_use]
    pub fn shared_instance(&self) -> Arc<DcContingencyInstance> {
        Arc::clone(&self.instance)
    }

    /// Results in the original requested case order.
    #[must_use]
    pub fn results(&self) -> &[DcContingencyResult] {
        &self.results
    }

    /// Find one result by stable contingency identity.
    #[must_use]
    pub fn result(&self, id: &ContingencyId) -> Option<&DcContingencyResult> {
        self.result_indices
            .get(id)
            .and_then(|&index| self.results.get(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        instance::{
            ContingencyId, DcContingencyAction, DcContingencyDefinition,
            DcContingencyInstance, DcPfInstance,
        },
        solution::Termination,
    };
    use powerio_core::ComponentId;
    use powerio_tx::{BalancedNetwork, Branch, Bus, BusId, BusType, Generator};

    fn sample_study() -> DcContingencyInstance {
        let mut network = BalancedNetwork::new("dc-report", 100.0);
        network.buses_mut().extend([
            Bus::new(BusId(1), BusType::Ref, 230.0),
            Bus::new(BusId(2), BusType::Pq, 230.0),
        ]);
        network
            .branches_mut()
            .push(Branch::new(BusId(1), BusId(2), 0.01, 0.1));
        let mut generator = Generator::new(BusId(2));
        generator.pg = 50.0;
        network.generators_mut().push(generator);
        let base = DcPfInstance::from_network(network).unwrap();
        let branch = ComponentId::new(
            "branch",
            base.network().branches()[0].uid.as_deref().unwrap(),
        )
        .unwrap();
        let generator = ComponentId::new(
            "generator",
            base.network().generators()[0].uid.as_deref().unwrap(),
        )
        .unwrap();
        DcContingencyInstance::new(
            base,
            vec![
                DcContingencyDefinition::new(
                    ContingencyId::new("case-a").unwrap(),
                    vec![DcContingencyAction::OpenBranch { branch }],
                ),
                DcContingencyDefinition::new(
                    ContingencyId::new("case-b").unwrap(),
                    vec![DcContingencyAction::OpenGenerator { generator }],
                ),
            ],
        )
        .unwrap()
    }

    fn solution_for(
        case: &crate::instance::DcContingencyCase,
        termination: Termination,
    ) -> DcPfSolution {
        let instance = case.shared_instance().unwrap();
        let bus_count = instance.network().buses().len();
        let branch_count = instance.network().branches().len();
        DcPfSolution::new(
            instance,
            termination,
            vec![0.0; bus_count],
            vec![0.0; bus_count],
            vec![0.0; branch_count],
            vec![0.0; branch_count],
            vec![],
        )
        .unwrap()
    }

    fn solver_failure() -> DcContingencyOutcome {
        DcContingencyOutcome::Failed(
            DcContingencyFailure::new(
                DcContingencyFailureKind::SolverFailure,
                "solver returned no typed solution",
            )
            .unwrap(),
        )
    }

    #[test]
    fn structured_failure_round_trips_and_rejects_unbounded_text() {
        let failure = DcContingencyFailure::new(
            DcContingencyFailureKind::Islanding,
            "the outage creates an island without a reference bus",
        )
        .unwrap();
        let text = serde_json::to_string(&failure).unwrap();
        let decoded: DcContingencyFailure = serde_json::from_str(&text).unwrap();
        assert_eq!(decoded, failure);

        let coded = failure
            .clone()
            .with_diagnostic_code("VALIDATE.UPDATE.COMPONENT_UNKNOWN")
            .unwrap();
        let coded_json = serde_json::to_string(&coded).unwrap();
        let coded_round_trip: DcContingencyFailure =
            serde_json::from_str(&coded_json).unwrap();
        assert_eq!(
            coded_round_trip.diagnostic_code(),
            Some("VALIDATE.UPDATE.COMPONENT_UNKNOWN")
        );

        assert!(
            serde_json::from_str::<DcContingencyFailure>(
                r#"{"kind":"solver_failure","message":""}"#
            )
            .is_err()
        );
        let excessive = format!(
            r#"{{"kind":"solver_failure","message":"{}"}}"#,
            "x".repeat(4097)
        );
        assert!(serde_json::from_str::<DcContingencyFailure>(&excessive).is_err());
        assert!(
            serde_json::from_str::<DcContingencyFailure>(
                r#"{"kind":"solver_failure","message":"failure","extra":1}"#
            )
            .is_err()
        );
    }

    #[test]
    fn reversed_delivery_is_restored_to_request_order_and_sibling_failure_is_preserved() {
        let study = Arc::new(sample_study());
        let first = study.cases()[0].id().clone();
        let second = study.cases()[1].id().clone();
        let solution = solution_for(&study.cases()[0], Termination::Converged);

        let report = DcContingencyReport::new(
            Arc::clone(&study),
            vec![
                DcContingencyResult::new(second.clone(), solver_failure()),
                DcContingencyResult::new(
                    first.clone(),
                    DcContingencyOutcome::Solution(solution),
                ),
            ],
        )
        .unwrap();

        assert_eq!(report.results()[0].contingency_id(), &first);
        assert_eq!(report.results()[1].contingency_id(), &second);
        assert_eq!(report.result(&first).unwrap().contingency_id(), &first);
        assert_eq!(report.result(&second).unwrap().contingency_id(), &second);
        assert!(matches!(
            report.results()[0].outcome(),
            DcContingencyOutcome::Solution(_)
        ));
        assert!(matches!(
            report.results()[1].outcome(),
            DcContingencyOutcome::Failed(_)
        ));
    }

    #[test]
    fn base_case_outcome_is_separate_and_must_match_the_exact_base_instance() {
        let study = Arc::new(sample_study());
        let results = study
            .cases()
            .iter()
            .map(|case| DcContingencyResult::new(case.id().clone(), solver_failure()))
            .collect();
        let report = DcContingencyReport::new(Arc::clone(&study), results).unwrap();

        let base = study.shared_base_instance();
        let bus_count = base.network().buses().len();
        let branch_count = base.network().branches().len();
        let base_solution = DcPfSolution::new(
            Arc::clone(&base),
            Termination::Converged,
            vec![0.0; bus_count],
            vec![0.0; bus_count],
            vec![0.0; branch_count],
            vec![0.0; branch_count],
            vec![],
        )
        .unwrap();
        let report = report
            .with_base_outcome(DcContingencyOutcome::Solution(base_solution))
            .unwrap();
        assert!(matches!(
            report.base_outcome(),
            Some(DcContingencyOutcome::Solution(_))
        ));
        let duplicate = report
            .clone()
            .with_base_outcome(DcContingencyOutcome::Failed(
                DcContingencyFailure::new(
                    DcContingencyFailureKind::SolverFailure,
                    "duplicate base result",
                )
                .unwrap(),
            ))
            .unwrap_err();
        assert_eq!(
            duplicate.code().code,
            "BUILD.CONTINGENCY.BASE_OUTCOME_DUPLICATE"
        );

        let other = sample_study();
        let other_base = other.shared_base_instance();
        let foreign = DcPfSolution::new(
            Arc::clone(&other_base),
            Termination::Converged,
            vec![0.0; other_base.network().buses().len()],
            vec![0.0; other_base.network().buses().len()],
            vec![0.0; other_base.network().branches().len()],
            vec![0.0; other_base.network().branches().len()],
            vec![],
        )
        .unwrap();
        assert!(
            report
                .clone()
                .with_base_outcome(DcContingencyOutcome::Solution(foreign))
                .is_err()
        );
    }

    #[test]
    fn nonconverged_typed_solutions_are_retained_without_becoming_failures() {
        let study = Arc::new(sample_study());
        let results = study
            .cases()
            .iter()
            .map(|case| {
                DcContingencyResult::new(
                    case.id().clone(),
                    DcContingencyOutcome::Solution(solution_for(
                        case,
                        Termination::IterationLimit,
                    )),
                )
            })
            .collect();
        let report = DcContingencyReport::new(Arc::clone(&study), results).unwrap();
        let DcContingencyOutcome::Solution(solution) = report.results()[0].outcome() else {
            panic!("expected a retained typed solution");
        };
        assert_eq!(solution.termination(), &Termination::IterationLimit);
    }

    #[test]
    fn preparation_failures_are_required_and_cannot_be_replaced_by_solutions() {
        let base = {
            let mut network = BalancedNetwork::new("dc-preparation-failure", 100.0);
            network.buses_mut().extend([
                Bus::new(BusId(1), BusType::Ref, 230.0),
                Bus::new(BusId(2), BusType::Pq, 230.0),
            ]);
            network
                .branches_mut()
                .push(Branch::new(BusId(1), BusId(2), 0.01, 0.1));
            DcPfInstance::from_network(network).unwrap()
        };
        let definition = DcContingencyDefinition::new(
            ContingencyId::new("unresolved").unwrap(),
            vec![DcContingencyAction::OpenBranch {
                branch: ComponentId::new("branch", "absent").unwrap(),
            }],
        );
        let study = Arc::new(DcContingencyInstance::new(base, vec![definition]).unwrap());
        let preparation_failure = study.cases()[0].preparation_failure().unwrap().clone();
        let result = DcContingencyResult::new(
            study.cases()[0].id().clone(),
            DcContingencyOutcome::Failed(preparation_failure),
        );
        let report = DcContingencyReport::new(Arc::clone(&study), vec![result]).unwrap();
        assert!(matches!(
            report.results()[0].outcome(),
            DcContingencyOutcome::Failed(_)
        ));

        let foreign_solution = {
            let other = sample_study();
            solution_for(&other.cases()[0], Termination::Converged)
        };
        let foreign_result = DcContingencyResult::new(
            study.cases()[0].id().clone(),
            DcContingencyOutcome::Solution(foreign_solution),
        );
        assert!(DcContingencyReport::new(Arc::clone(&study), vec![foreign_result]).is_err());
    }

    #[test]
    fn missing_duplicate_unknown_and_wrong_instance_results_are_rejected() {
        let study = Arc::new(sample_study());
        let first = study.cases()[0].id().clone();
        let second = study.cases()[1].id().clone();

        let missing = DcContingencyReport::new(
            Arc::clone(&study),
            vec![DcContingencyResult::new(first.clone(), solver_failure())],
        )
        .unwrap_err();
        assert_eq!(missing.code().code, "BUILD.CONTINGENCY.RESULT_COVERAGE");
        assert_eq!(missing.category(), powerio_tx::ErrorCategory::Data);
        assert!(
            DcContingencyReport::new(
                Arc::clone(&study),
                vec![
                    DcContingencyResult::new(first.clone(), solver_failure()),
                    DcContingencyResult::new(first.clone(), solver_failure()),
                ],
            )
            .is_err()
        );
        assert!(
            DcContingencyReport::new(
                Arc::clone(&study),
                vec![
                    DcContingencyResult::new(
                        ContingencyId::new("unknown").unwrap(),
                        solver_failure(),
                    ),
                    DcContingencyResult::new(second.clone(), solver_failure()),
                ],
            )
            .is_err()
        );

        let other_study = Arc::new(sample_study());
        let wrong_solution = solution_for(&other_study.cases()[0], Termination::Converged);
        assert!(
            DcContingencyReport::new(
                Arc::clone(&study),
                vec![
                    DcContingencyResult::new(
                        first,
                        DcContingencyOutcome::Solution(wrong_solution),
                    ),
                    DcContingencyResult::new(second, solver_failure()),
                ],
            )
            .is_err()
        );
    }
}

//! Portable outcomes for DC contingency studies.
//!
//! The report records one outcome for every requested case. Independent solver
//! results may arrive in any order; the report restores the original request
//! order and verifies each solution's calculation-input identity.

use std::{collections::BTreeMap, sync::Arc};

use crate::operating::{BalancedOperatingPointFlag, BalancedOperatingPointQuantity, OperatingPoint};
use powerio_tx::BalancedNetwork;
use serde::Serialize;

use crate::{
    contingency::{DcContingencyFailure, contingency_error},
    diagnostics::codes,
    instance::{ContingencyId, DcContingencyAction, DcContingencyInstance},
    solution::DcPfSolution,
};

/// Outcome of one requested contingency.
///
/// A returned solution is retained even when its termination is not
/// converged. Consumers inspect the solution's Termination value to distinguish
/// convergence, iteration limits, infeasibility, and other solver states.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DcContingencyOutcome {
    /// The backend returned a typed solution for this case's exact input.
    Solution(Box<DcPfSolution>),
    /// No typed solution was available for this case.
    Failed(DcContingencyFailure),
}

/// One outcome associated with a stable contingency identity.
#[derive(Clone, Debug)]
pub struct DcContingencyResult {
    contingency_id: ContingencyId,
    request_position: Option<usize>,
    label: Option<String>,
    actions: Vec<DcContingencyAction>,
    outcome: DcContingencyOutcome,
}

impl DcContingencyResult {
    /// Associate an outcome with one stable case identity.
    ///
    /// The report fills the source label and explicit actions from the matching
    /// requested case when it validates and orders this result.
    #[must_use]
    pub fn new(contingency_id: ContingencyId, outcome: DcContingencyOutcome) -> Self {
        Self {
            contingency_id,
            request_position: None,
            label: None,
            actions: Vec::new(),
            outcome,
        }
    }

    /// Stable identity of the requested case.
    #[must_use]
    pub fn contingency_id(&self) -> &ContingencyId {
        &self.contingency_id
    }

    /// Original zero-based position in the requested contingency list.
    ///
    /// This is absent before the result has been assembled into a report.
    #[must_use]
    pub fn request_position(&self) -> Option<usize> {
        self.request_position
    }

    /// Optional source/display label. Labels may repeat across cases.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Original outage actions, addressed by persistent component identity.
    #[must_use]
    pub fn actions(&self) -> &[DcContingencyAction] {
        &self.actions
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
/// solution must share the exact prepared instance held by that case. The
/// report copies stable case metadata and outcomes, but does not retain the
/// study or failed cases' prepared inputs. Successful solutions own their
/// exact calculation inputs through their existing shared instance handles.
#[derive(Clone, Debug)]
pub struct DcContingencyReport {
    base_outcome: Option<DcContingencyOutcome>,
    results: Vec<DcContingencyResult>,
    result_indices: BTreeMap<ContingencyId, usize>,
}

impl DcContingencyReport {
    /// Assemble a complete report without a base-case outcome.
    ///
    /// Result arrival order is irrelevant; stored results follow the original
    /// request order. Missing, duplicate, unknown, or mismatched results are
    /// rejected rather than silently paired by position or display label.
    ///
    /// After construction, inputs are retained only by successful typed
    /// solutions. Prepared inputs for failed cases are released with the
    /// consumed study once the caller has dropped any other references.
    ///
    /// # Errors
    /// A result is missing, duplicated, unknown, or carries a solution tied to
    /// a different calculation input.
    pub fn new(
        instance: Arc<DcContingencyInstance>,
        results: Vec<DcContingencyResult>,
    ) -> Result<Self, crate::Error> {
        let report = Self::assemble(&instance, results, None)?;
        drop(instance);
        Ok(report)
    }

    /// Assemble a complete report with a separate base-case outcome.
    ///
    /// A base solution must share the exact base calculation input. The report
    /// does not retain a second reference to that input; a successful solution
    /// itself keeps the input alive.
    ///
    /// # Errors
    /// The report coverage is invalid, a case solution is mismatched, or the
    /// base solution was constructed against a different calculation input.
    pub fn new_with_base_outcome(
        instance: Arc<DcContingencyInstance>,
        results: Vec<DcContingencyResult>,
        base_outcome: DcContingencyOutcome,
    ) -> Result<Self, crate::Error> {
        let report = Self::assemble(&instance, results, Some(base_outcome))?;
        drop(instance);
        Ok(report)
    }

    fn assemble(
        instance: &DcContingencyInstance,
        results: Vec<DcContingencyResult>,
        base_outcome: Option<DcContingencyOutcome>,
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
        for mut result in results {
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

            match (
                case.shared_instance(),
                case.preparation_failure(),
                result.outcome(),
            ) {
                (Some(expected), _, DcContingencyOutcome::Solution(solution)) => {
                    let actual = solution.shared_instance();
                    if !dc_pf_instance_matches(&expected, actual.as_ref()) {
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

            result.label = case.label().map(str::to_owned);
            result.actions = case.actions().to_vec();
            by_id.insert(result.contingency_id().clone(), result);
        }

        let mut ordered = Vec::with_capacity(instance.cases().len());
        for (position, case) in instance.cases().iter().enumerate() {
            let mut result = by_id.remove(case.id()).ok_or_else(|| {
                contingency_error(
                    &codes::BUILD_CONTINGENCY_RESULT_COVERAGE,
                    format!(
                        "report is missing an outcome for contingency '{}'",
                        case.id()
                    ),
                )
            })?;
            result.request_position = Some(position);
            ordered.push(result);
        }

        if let Some(DcContingencyOutcome::Solution(solution)) = &base_outcome {
            let actual = solution.shared_instance();
            let expected = instance.shared_base_instance();
            if !dc_pf_instance_matches(&expected, actual.as_ref()) {
                return Err(contingency_error(
                    &codes::BUILD_CONTINGENCY_RESULT_INSTANCE_MISMATCH,
                    "the base-case solution is attached to a different DC calculation input",
                ));
            }
        }

        let result_indices = ordered
            .iter()
            .enumerate()
            .map(|(index, result)| (result.contingency_id().clone(), index))
            .collect();

        Ok(Self {
            base_outcome,
            results: ordered,
            result_indices,
        })
    }

    /// The optional base-case outcome, if that calculation was run.
    #[must_use]
    pub fn base_outcome(&self) -> Option<&DcContingencyOutcome> {
        self.base_outcome.as_ref()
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


/// Compare the complete DC calculation input by value rather than process-local
/// pointer identity. This also accepts a solution whose input was reconstructed
/// from the existing PowerIO IR in another process.
fn dc_pf_instance_matches(expected: &DcPfInstance, actual: &DcPfInstance) -> bool {
    if !serialized_values_match(expected.network(), actual.network())
        || expected.specifications() != actual.specifications()
        || expected.branch_susceptance_formula() != actual.branch_susceptance_formula()
        || expected.hvdc_treatment() != actual.hvdc_treatment()
    {
        return false;
    }

    match (expected.initial_point(), actual.initial_point()) {
        (None, None) => true,
        (Some(expected), Some(actual)) => operating_points_match(expected, actual),
        _ => false,
    }
}

fn serialized_values_match<T: Serialize>(expected: &T, actual: &T) -> bool {
    match (
        serde_json::to_value(expected),
        serde_json::to_value(actual),
    ) {
        (Ok(expected), Ok(actual)) => expected == actual,
        _ => false,
    }
}

fn operating_points_match(
    expected: &OperatingPoint<BalancedNetwork>,
    actual: &OperatingPoint<BalancedNetwork>,
) -> bool {
    if !serialized_values_match(expected.network(), actual.network()) {
        return false;
    }

    let numeric_quantities = [
        BalancedOperatingPointQuantity::BusVoltageMagnitude,
        BalancedOperatingPointQuantity::BusVoltageAngle,
        BalancedOperatingPointQuantity::BusActiveInjection,
        BalancedOperatingPointQuantity::BusReactiveInjection,
        BalancedOperatingPointQuantity::GeneratorActivePower,
        BalancedOperatingPointQuantity::GeneratorReactivePower,
        BalancedOperatingPointQuantity::GeneratorVoltageSetpoint,
        BalancedOperatingPointQuantity::LoadActivePower,
        BalancedOperatingPointQuantity::LoadReactivePower,
        BalancedOperatingPointQuantity::BranchTapRatio,
        BalancedOperatingPointQuantity::BranchPhaseShift,
    ];
    for quantity in numeric_quantities {
        let expected_values = expected.values(quantity).map(|values| {
            values
                .map(|(identity, value)| (identity.to_owned(), value.to_bits()))
                .collect::<Vec<_>>()
        });
        let actual_values = actual.values(quantity).map(|values| {
            values
                .map(|(identity, value)| (identity.to_owned(), value.to_bits()))
                .collect::<Vec<_>>()
        });
        if expected_values != actual_values {
            return false;
        }
    }

    let flag_quantities = [
        BalancedOperatingPointFlag::GeneratorInService,
        BalancedOperatingPointFlag::BranchInService,
        BalancedOperatingPointFlag::SwitchClosed,
    ];
    for quantity in flag_quantities {
        let expected_values = expected.flags(quantity).map(|values| {
            values
                .map(|(identity, value)| (identity.to_owned(), value))
                .collect::<Vec<_>>()
        });
        let actual_values = actual.flags(quantity).map(|values| {
            values
                .map(|(identity, value)| (identity.to_owned(), value))
                .collect::<Vec<_>>()
        });
        if expected_values != actual_values {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        contingency::DcContingencyFailureKind,
        instance::{
            ContingencyId, DcContingencyAction, DcContingencyDefinition, DcContingencyInstance,
            DcPfInstance,
        },
        solution::Termination,
    };
    use powerio_core::ComponentId;
    use powerio_tx::{BalancedNetwork, Branch, Bus, BusId, BusType, Generator};

    fn sample_study() -> DcContingencyInstance {
        sample_study_with_generator(50.0)
    }

    fn sample_study_with_generator(generator_mw: f64) -> DcContingencyInstance {
        let mut network = BalancedNetwork::new("dc-report", 100.0);
        network.buses_mut().extend([
            Bus::new(BusId(1), BusType::Ref, 230.0),
            Bus::new(BusId(2), BusType::Pq, 230.0),
        ]);
        network
            .branches_mut()
            .push(Branch::new(BusId(1), BusId(2), 0.01, 0.1));
        let mut generator = Generator::new(BusId(2));
        generator.pg = generator_mw;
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
                )
                .with_label("same source label"),
                DcContingencyDefinition::new(
                    ContingencyId::new("case-b").unwrap(),
                    vec![DcContingencyAction::OpenGenerator { generator }],
                )
                .with_label("same source label"),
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
        let coded_round_trip: DcContingencyFailure = serde_json::from_str(&coded_json).unwrap();
        assert_eq!(
            coded_round_trip.diagnostic_code(),
            Some("VALIDATE.UPDATE.COMPONENT_UNKNOWN")
        );

        let incomplete = DcContingencyFailure::new(
            DcContingencyFailureKind::IncompleteMeasurements,
            "backend omitted one or more branch terminal measurements",
        )
        .unwrap();
        let incomplete_json = serde_json::to_string(&incomplete).unwrap();
        let incomplete_round_trip: DcContingencyFailure =
            serde_json::from_str(&incomplete_json).unwrap();
        assert_eq!(incomplete_round_trip, incomplete);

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
                    DcContingencyOutcome::Solution(Box::new(solution)),
                ),
            ],
        )
        .unwrap();

        assert_eq!(report.results()[0].contingency_id(), &first);
        assert_eq!(report.results()[1].contingency_id(), &second);
        assert_eq!(report.result(&first).unwrap().contingency_id(), &first);
        assert_eq!(report.result(&second).unwrap().contingency_id(), &second);
        assert_eq!(report.results()[0].request_position(), Some(0));
        assert_eq!(report.results()[1].request_position(), Some(1));
        assert_eq!(report.results()[0].label(), Some("same source label"));
        assert_eq!(report.results()[1].label(), Some("same source label"));
        assert_eq!(report.results()[0].actions().len(), 1);
        assert_eq!(report.results()[1].actions().len(), 1);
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
    fn reconstructed_equivalent_inputs_are_accepted_without_arc_identity() {
        let study = Arc::new(sample_study());
        let prepared = study.cases()[0].instance().unwrap().clone();
        let reconstructed = Arc::new(prepared);
        let original = study.cases()[0].shared_instance().unwrap();
        assert!(!Arc::ptr_eq(&reconstructed, &original));

        let solution = DcPfSolution::new(
            reconstructed,
            Termination::Converged,
            vec![0.0; original.network().buses().len()],
            vec![0.0; original.network().buses().len()],
            vec![0.0; original.network().branches().len()],
            vec![0.0; original.network().branches().len()],
            vec![],
        )
        .unwrap();
        let report = DcContingencyReport::new(
            Arc::clone(&study),
            vec![
                DcContingencyResult::new(
                    study.cases()[0].id().clone(),
                    DcContingencyOutcome::Solution(Box::new(solution)),
                ),
                DcContingencyResult::new(study.cases()[1].id().clone(), solver_failure()),
            ],
        )
        .unwrap();

        assert!(matches!(
            report.results()[0].outcome(),
            DcContingencyOutcome::Solution(_)
        ));
    }

    #[test]
    fn report_releases_failed_case_inputs_after_their_last_use() {
        let study = Arc::new(sample_study());
        let successful_input = study.cases()[0].shared_instance().unwrap();
        let failed_input = study.cases()[1].shared_instance().unwrap();
        let successful_weak = Arc::downgrade(&successful_input);
        let failed_weak = Arc::downgrade(&failed_input);

        let successful_solution = DcPfSolution::new(
            Arc::clone(&successful_input),
            Termination::Converged,
            vec![0.0; successful_input.network().buses().len()],
            vec![0.0; successful_input.network().buses().len()],
            vec![0.0; successful_input.network().branches().len()],
            vec![0.0; successful_input.network().branches().len()],
            vec![],
        )
        .unwrap();
        drop(successful_input);
        drop(failed_input);

        let results = vec![
            DcContingencyResult::new(
                study.cases()[0].id().clone(),
                DcContingencyOutcome::Solution(Box::new(successful_solution)),
            ),
            DcContingencyResult::new(study.cases()[1].id().clone(), solver_failure()),
        ];
        let report = DcContingencyReport::new(Arc::clone(&study), results).unwrap();
        drop(study);

        // The successful solution still owns its exact input. The failed case
        // has no result-side owner, so its prepared input is released.
        assert!(successful_weak.upgrade().is_some());
        assert!(failed_weak.upgrade().is_none());
        assert_eq!(report.results()[1].label(), Some("same source label"));
        assert_eq!(report.results()[1].actions().len(), 1);

        drop(report);
        assert!(successful_weak.upgrade().is_none());
    }

    #[test]
    fn base_case_outcome_is_separate_and_must_match_the_exact_base_instance() {
        let study = Arc::new(sample_study());
        let make_results = || {
            study
                .cases()
                .iter()
                .map(|case| DcContingencyResult::new(case.id().clone(), solver_failure()))
                .collect::<Vec<_>>()
        };

        let base = study.shared_base_instance();
        let base_solution = DcPfSolution::new(
            Arc::clone(&base),
            Termination::Converged,
            vec![0.0; base.network().buses().len()],
            vec![0.0; base.network().buses().len()],
            vec![0.0; base.network().branches().len()],
            vec![0.0; base.network().branches().len()],
            vec![],
        )
        .unwrap();
        let report = DcContingencyReport::new_with_base_outcome(
            Arc::clone(&study),
            make_results(),
            DcContingencyOutcome::Solution(Box::new(base_solution)),
        )
        .unwrap();
        assert!(matches!(
            report.base_outcome(),
            Some(DcContingencyOutcome::Solution(_))
        ));

        let other = sample_study_with_generator(75.0);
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
            DcContingencyReport::new_with_base_outcome(
                Arc::clone(&study),
                make_results(),
                DcContingencyOutcome::Solution(Box::new(foreign)),
            )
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
                    DcContingencyOutcome::Solution(Box::new(solution_for(
                        case,
                        Termination::IterationLimit,
                    ))),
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
            DcContingencyOutcome::Solution(Box::new(foreign_solution)),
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

        let other_study = Arc::new(sample_study_with_generator(75.0));
        let wrong_solution = solution_for(&other_study.cases()[0], Termination::Converged);
        assert!(
            DcContingencyReport::new(
                Arc::clone(&study),
                vec![
                    DcContingencyResult::new(
                        first,
                        DcContingencyOutcome::Solution(Box::new(wrong_solution)),
                    ),
                    DcContingencyResult::new(second, solver_failure()),
                ],
            )
            .is_err()
        );
    }
}

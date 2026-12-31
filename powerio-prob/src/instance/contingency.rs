//! Portable input definitions for DC contingency studies.
//!
//! This module owns the calculation data and stable relationship between a
//! base DC power-flow instance and its independently prepared outage cases.
//! Solver execution, scheduling, retries, and dataset policy remain downstream.

use std::{collections::BTreeMap, fmt, sync::Arc};

use powerio_core::ComponentId;
use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    contingency::{DcContingencyFailure, DcContingencyFailureKind, contingency_error},
    diagnostics::codes,
    instance::DcPfInstance,
    update::{CalculationUpdate, OperatingPointUpdate, apply_updates},
};

/// Maximum UTF-8 byte length of a stable contingency identity.
pub const MAX_CONTINGENCY_ID_BYTES: usize = 128;

/// Stable identity of one requested contingency.
///
/// The optional display label is deliberately not an identity key: source
/// contingency files may contain duplicate names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct ContingencyId(String);

impl<'de> Deserialize<'de> for ContingencyId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

impl ContingencyId {
    /// Construct a stable contingency identity.
    ///
    /// The value must be nonempty, trimmed, printable, and at most 128 UTF-8
    /// bytes.
    pub fn new(value: impl Into<String>) -> Result<Self, crate::Error> {
        let value = value.into();
        if value.is_empty()
            || value.trim() != value
            || value.len() > MAX_CONTINGENCY_ID_BYTES
            || value.chars().any(char::is_control)
        {
            return Err(contingency_error(
                &codes::BUILD_CONTINGENCY_ID_INVALID,
                format!(
                    "contingency identity must be printable, trimmed, nonempty, and at most {MAX_CONTINGENCY_ID_BYTES} UTF-8 bytes"
                ),
            ));
        }
        Ok(Self(value))
    }

    /// The exact stable identity supplied by the consumer.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContingencyId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// An explicit outage applied to a DC power-flow base calculation.
///
/// Component references use type-qualified persistent PowerIO identities,
/// never row numbers or display names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case", tag = "action", deny_unknown_fields)]
#[non_exhaustive]
pub enum DcContingencyAction {
    /// Open an in-service branch-table element, such as a line or two-winding transformer.
    OpenBranch {
        /// Type-qualified persistent branch identity.
        branch: ComponentId,
    },
    /// Take an in-service generator out of service.
    OpenGenerator {
        /// Type-qualified persistent generator identity.
        generator: ComponentId,
    },
}

/// Consumer-supplied definition of one contingency.
///
/// An empty action list is valid for an explicit N-0/base-case row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DcContingencyDefinition {
    id: ContingencyId,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    actions: Vec<DcContingencyAction>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredDcContingencyDefinition {
    id: ContingencyId,
    #[serde(default)]
    label: Option<String>,
    actions: Vec<DcContingencyAction>,
}

impl<'de> Deserialize<'de> for DcContingencyDefinition {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = StoredDcContingencyDefinition::deserialize(deserializer)?;
        validate_label(stored.label.as_deref()).map_err(serde::de::Error::custom)?;
        Ok(Self {
            id: stored.id,
            label: stored.label,
            actions: stored.actions,
        })
    }
}

impl DcContingencyDefinition {
    /// Define one contingency with a stable identity and explicit actions.
    #[must_use]
    pub fn new(id: ContingencyId, actions: Vec<DcContingencyAction>) -> Self {
        Self {
            id,
            label: None,
            actions,
        }
    }

    /// Attach a source/display label. Labels are not required to be unique.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The stable identity of this case.
    #[must_use]
    pub fn id(&self) -> &ContingencyId {
        &self.id
    }

    /// Optional source/display name.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Outage actions in the order supplied by the consumer.
    #[must_use]
    pub fn actions(&self) -> &[DcContingencyAction] {
        &self.actions
    }
}

/// One validated contingency and the exact DC calculation input it produces.
///
/// A case whose source action cannot be prepared remains in the study with a
/// typed preparation failure; it is not silently dropped.
#[derive(Clone, Debug)]
pub struct DcContingencyCase {
    definition: DcContingencyDefinition,
    prepared_instance: Option<Arc<DcPfInstance>>,
    preparation_failure: Option<DcContingencyFailure>,
}

impl DcContingencyCase {
    /// Stable case identity.
    #[must_use]
    pub fn id(&self) -> &ContingencyId {
        self.definition.id()
    }

    /// Optional source/display label.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.definition.label()
    }

    /// Explicit outage actions used to derive this calculation.
    #[must_use]
    pub fn actions(&self) -> &[DcContingencyAction] {
        self.definition.actions()
    }

    /// Whether this case has a prepared calculation input.
    #[must_use]
    pub fn is_prepared(&self) -> bool {
        self.prepared_instance.is_some()
    }

    /// The exact DC power-flow input, or None when preparation failed.
    #[must_use]
    pub fn instance(&self) -> Option<&DcPfInstance> {
        self.prepared_instance.as_deref()
    }

    /// Shared owner for constructing a solution tied to this exact input.
    #[must_use]
    pub fn shared_instance(&self) -> Option<Arc<DcPfInstance>> {
        self.prepared_instance.as_ref().map(Arc::clone)
    }

    /// Structured preparation failure, if this case could not be prepared.
    #[must_use]
    pub fn preparation_failure(&self) -> Option<&DcContingencyFailure> {
        self.preparation_failure.as_ref()
    }
}

/// Typed input to a DC contingency study.
///
/// Each outage is prepared from a fresh clone of the same immutable base
/// calculation. The requested cases and their original order are preserved,
/// including cases whose input cannot be prepared.
#[derive(Clone, Debug)]
pub struct DcContingencyInstance {
    base_instance: Arc<DcPfInstance>,
    cases: Vec<DcContingencyCase>,
    case_indices: BTreeMap<ContingencyId, usize>,
}

impl DcContingencyInstance {
    /// Build a contingency study from one exact base calculation and uniquely
    /// identified outage definitions.
    ///
    /// Invalid case identities, duplicate IDs, and invalid labels reject the
    /// study. An individual unresolved, ambiguous, or unsupported outage is
    /// retained as a case-level preparation failure so sibling cases remain
    /// usable.
    ///
    /// # Errors
    /// The case list is empty, an ID is duplicated or malformed, or a label is
    /// outside its documented bounds.
    pub fn new(
        base_instance: DcPfInstance,
        definitions: Vec<DcContingencyDefinition>,
    ) -> Result<Self, crate::Error> {
        if definitions.is_empty() {
            return Err(contingency_error(
                &codes::BUILD_CONTINGENCY_CASES_EMPTY,
                "a DC contingency study must contain at least one identified case",
            ));
        }

        let base_instance = Arc::new(base_instance);
        let mut case_indices = BTreeMap::new();
        let mut cases = Vec::with_capacity(definitions.len());

        for definition in definitions {
            if case_indices.contains_key(definition.id()) {
                return Err(contingency_error(
                    &codes::BUILD_CONTINGENCY_ID_DUPLICATE,
                    format!("contingency identity '{}' is repeated", definition.id()),
                ));
            }
            validate_label(definition.label())?;

            let prepared = prepare_case(&base_instance, &definition);
            let (prepared_instance, preparation_failure) = match prepared {
                Ok(instance) => (Some(Arc::new(instance)), None),
                Err(failure) => (None, Some(failure)),
            };

            let case_index = cases.len();
            case_indices.insert(definition.id().clone(), case_index);
            cases.push(DcContingencyCase {
                definition,
                prepared_instance,
                preparation_failure,
            });
        }

        Ok(Self {
            base_instance,
            cases,
            case_indices,
        })
    }

    /// The exact base DC power-flow calculation.
    #[must_use]
    pub fn base_instance(&self) -> &DcPfInstance {
        &self.base_instance
    }

    /// Shared owner of the base calculation.
    #[must_use]
    pub fn shared_base_instance(&self) -> Arc<DcPfInstance> {
        Arc::clone(&self.base_instance)
    }

    /// Cases in the consumer's original request order.
    #[must_use]
    pub fn cases(&self) -> &[DcContingencyCase] {
        &self.cases
    }

    /// Find one case by stable identity.
    #[must_use]
    pub fn case(&self, id: &ContingencyId) -> Option<&DcContingencyCase> {
        self.case_indices
            .get(id)
            .and_then(|&index| self.cases.get(index))
    }
}

fn validate_label(label: Option<&str>) -> Result<(), crate::Error> {
    if let Some(label) = label
        && (label.trim().is_empty() || label.len() > 512 || label.contains('\0'))
    {
        return Err(contingency_error(
            &codes::BUILD_CONTINGENCY_LABEL_INVALID,
            "a contingency label must be nonempty, contain no NUL, and fit within 512 UTF-8 bytes",
        ));
    }
    Ok(())
}

fn prepare_case(
    base: &DcPfInstance,
    definition: &DcContingencyDefinition,
) -> Result<DcPfInstance, DcContingencyFailure> {
    let updates = definition
        .actions()
        .iter()
        .map(|action| action_update(base.network(), action))
        .collect::<Result<Vec<_>, _>>()?;

    let mut prepared = base.clone();
    apply_updates(&mut prepared, &updates).map_err(|error| failure_from_error(&error))?;
    Ok(prepared)
}

fn preparation_failure(
    kind: DcContingencyFailureKind,
    diagnostic_code: Option<&str>,
    message: impl Into<String>,
) -> DcContingencyFailure {
    DcContingencyFailure::from_preparation(kind, diagnostic_code, message)
}

fn action_update(
    network: &powerio_tx::BalancedNetwork,
    action: &DcContingencyAction,
) -> Result<CalculationUpdate, DcContingencyFailure> {
    let update = match action {
        DcContingencyAction::OpenBranch { branch } => {
            if branch.component_type() != "branch" {
                return Err(preparation_failure(
                    DcContingencyFailureKind::InvalidAction,
                    Some("VALIDATE.UPDATE.COMPONENT_TYPE"),
                    format!("branch outage received component identity '{branch}'"),
                ));
            }
            let mut matches = network
                .branches()
                .iter()
                .filter(|row| row.uid.as_deref() == Some(branch.local_id()));
            let Some(row) = matches.next() else {
                return Err(preparation_failure(
                    DcContingencyFailureKind::UnknownEquipment,
                    Some("VALIDATE.UPDATE.COMPONENT_UNKNOWN"),
                    format!("no branch has persistent identity '{branch}'"),
                ));
            };
            if matches.next().is_some() {
                return Err(preparation_failure(
                    DcContingencyFailureKind::AmbiguousEquipment,
                    Some("VALIDATE.UPDATE.COMPONENT_AMBIGUOUS"),
                    format!("branch identity '{branch}' resolves to more than one row"),
                ));
            }
            if !row.in_service {
                return Err(preparation_failure(
                    DcContingencyFailureKind::EquipmentNotInService,
                    Some("BUILD.CONTINGENCY.COMPONENT_NOT_IN_SERVICE"),
                    format!("branch '{branch}' is already out of service"),
                ));
            }
            OperatingPointUpdate::BranchInService {
                branch: branch.clone(),
                in_service: false,
            }
        }
        DcContingencyAction::OpenGenerator { generator } => {
            if generator.component_type() != "generator" {
                return Err(preparation_failure(
                    DcContingencyFailureKind::InvalidAction,
                    Some("VALIDATE.UPDATE.COMPONENT_TYPE"),
                    format!("generator outage received component identity '{generator}'"),
                ));
            }
            let mut matches = network
                .generators()
                .iter()
                .filter(|row| row.uid.as_deref() == Some(generator.local_id()));
            let Some(row) = matches.next() else {
                return Err(preparation_failure(
                    DcContingencyFailureKind::UnknownEquipment,
                    Some("VALIDATE.UPDATE.COMPONENT_UNKNOWN"),
                    format!("no generator has persistent identity '{generator}'"),
                ));
            };
            if matches.next().is_some() {
                return Err(preparation_failure(
                    DcContingencyFailureKind::AmbiguousEquipment,
                    Some("VALIDATE.UPDATE.COMPONENT_AMBIGUOUS"),
                    format!("generator identity '{generator}' resolves to more than one row"),
                ));
            }
            if !row.in_service {
                return Err(preparation_failure(
                    DcContingencyFailureKind::EquipmentNotInService,
                    Some("BUILD.CONTINGENCY.COMPONENT_NOT_IN_SERVICE"),
                    format!("generator '{generator}' is already out of service"),
                ));
            }
            OperatingPointUpdate::GeneratorInService {
                generator: generator.clone(),
                in_service: false,
            }
        }
    };
    Ok(CalculationUpdate::OperatingPoint(update))
}

fn failure_from_error(error: &powerio_core::Error) -> DcContingencyFailure {
    let diagnostic_code = error.info().map(|info| info.code);
    let code = diagnostic_code.unwrap_or("");
    let kind = match code {
        "VALIDATE.UPDATE.COMPONENT_UNKNOWN" => DcContingencyFailureKind::UnknownEquipment,
        "VALIDATE.UPDATE.COMPONENT_AMBIGUOUS" => DcContingencyFailureKind::AmbiguousEquipment,
        "VALIDATE.UPDATE.COMPONENT_TYPE" | "VALIDATE.UPDATE.DUPLICATE_FIELD" => {
            DcContingencyFailureKind::InvalidAction
        }
        _ => DcContingencyFailureKind::PreparationFailure,
    };
    preparation_failure(kind, diagnostic_code, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{operating::BalancedOperatingPointBuilder, DcBusSpecification};
    use powerio_tx::{
        BalancedNetwork, Branch, BranchSusceptanceFormula, Bus, BusId, BusType, Generator,
        HvdcTreatment,
    };

    fn base_instance() -> DcPfInstance {
        let mut network = BalancedNetwork::new("dc-contingency", 100.0);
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
        let initial_point = BalancedOperatingPointBuilder::for_point(network.clone())
            .bus_voltage_angles(vec![0.0, 0.125])
            .build_point()
            .unwrap();
        DcPfInstance::from_network_with_hvdc(network, HvdcTreatment::Ignore)
            .unwrap()
            .with_branch_susceptance_formula(
                BranchSusceptanceFormula::SeriesSusceptanceNoPhaseShift,
            )
            .with_initial_point(initial_point)
    }

    fn branch_id(instance: &DcPfInstance, row: usize) -> ComponentId {
        ComponentId::new(
            "branch",
            instance.network().branches()[row].uid.as_deref().unwrap(),
        )
        .unwrap()
    }

    fn generator_id(instance: &DcPfInstance) -> ComponentId {
        ComponentId::new(
            "generator",
            instance.network().generators()[0].uid.as_deref().unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn cases_are_independent_and_duplicate_labels_do_not_collapse_identity() {
        let base = base_instance();
        let first = DcContingencyDefinition::new(
            ContingencyId::new("case-001").unwrap(),
            vec![DcContingencyAction::OpenBranch {
                branch: branch_id(&base, 0),
            }],
        )
        .with_label("same source name");
        let second = DcContingencyDefinition::new(
            ContingencyId::new("case-002").unwrap(),
            vec![DcContingencyAction::OpenGenerator {
                generator: generator_id(&base),
            }],
        )
        .with_label("same source name");

        let study = DcContingencyInstance::new(base.clone(), vec![first, second]).unwrap();

        assert!(base.network().branches()[0].in_service);
        assert!(base.network().generators()[0].in_service);
        assert!(!study.cases()[0].instance().unwrap().network().branches()[0].in_service);
        assert!(study.cases()[0].instance().unwrap().network().generators()[0].in_service);
        assert!(study.cases()[1].instance().unwrap().network().branches()[0].in_service);
        assert!(!study.cases()[1].instance().unwrap().network().generators()[0].in_service);
        assert_eq!(
            base.specifications()[1],
            DcBusSpecification::NetActivePower { p_mw: 50.0 }
        );
        assert_eq!(
            study.cases()[1].instance().unwrap().specifications()[1],
            DcBusSpecification::NetActivePower { p_mw: 0.0 }
        );
        assert_eq!(study.cases()[0].label(), study.cases()[1].label());
        assert_ne!(study.cases()[0].id(), study.cases()[1].id());

        // Updating each case must preserve the calculation semantics inherited
        // from the exact base input, not rebuild them from network defaults.
        for case in study.cases() {
            let prepared = case.instance().unwrap();
            assert_eq!(
                prepared.branch_susceptance_formula(),
                base.branch_susceptance_formula()
            );
            assert_eq!(prepared.hvdc_treatment(), base.hvdc_treatment());
            assert_eq!(
                prepared
                    .initial_point()
                    .unwrap()
                    .bus_voltage_angle(BusId(2)),
                Some(0.125)
            );
        }
    }

    #[test]
    fn multi_element_n_k_case_is_applied_atomically_from_the_same_base() {
        let mut network = BalancedNetwork::new("dc-n-k", 100.0);
        network.buses_mut().extend([
            Bus::new(BusId(1), BusType::Ref, 230.0),
            Bus::new(BusId(2), BusType::Pq, 230.0),
            Bus::new(BusId(3), BusType::Pq, 230.0),
        ]);
        network.branches_mut().extend([
            Branch::new(BusId(1), BusId(2), 0.01, 0.1),
            Branch::new(BusId(1), BusId(3), 0.02, 0.2),
        ]);
        let mut generator = Generator::new(BusId(1));
        generator.pg = 75.0;
        network.generators_mut().push(generator);
        let base = DcPfInstance::from_network(network).unwrap();
        let branch_a = branch_id(&base, 0);
        let branch_b = branch_id(&base, 1);
        let single = DcContingencyDefinition::new(
            ContingencyId::new("n-1-a").unwrap(),
            vec![DcContingencyAction::OpenBranch {
                branch: branch_a.clone(),
            }],
        );
        let multiple = DcContingencyDefinition::new(
            ContingencyId::new("n-2-a-b").unwrap(),
            vec![
                DcContingencyAction::OpenBranch { branch: branch_a },
                DcContingencyAction::OpenBranch { branch: branch_b },
            ],
        );

        let study = DcContingencyInstance::new(base.clone(), vec![single, multiple]).unwrap();
        let single_id = ContingencyId::new("n-1-a").unwrap();
        let multiple_id = ContingencyId::new("n-2-a-b").unwrap();

        assert!(
            base.network()
                .branches()
                .iter()
                .all(|branch| branch.in_service)
        );
        assert!(
            !study
                .case(&single_id)
                .unwrap()
                .instance()
                .unwrap()
                .network()
                .branches()[0]
                .in_service
        );
        assert!(
            study
                .case(&single_id)
                .unwrap()
                .instance()
                .unwrap()
                .network()
                .branches()[1]
                .in_service
        );
        assert!(
            study
                .case(&multiple_id)
                .unwrap()
                .instance()
                .unwrap()
                .network()
                .branches()
                .iter()
                .all(|branch| !branch.in_service)
        );
        assert_eq!(study.case(&single_id).unwrap().id(), &single_id);
        assert_eq!(study.case(&multiple_id).unwrap().id(), &multiple_id);
    }

    #[test]
    fn a_partially_invalid_multi_action_case_is_atomic_and_does_not_damage_siblings() {
        let base = base_instance();
        let branch = branch_id(&base, 0);
        let valid_sibling = DcContingencyDefinition::new(
            ContingencyId::new("valid-sibling").unwrap(),
            vec![DcContingencyAction::OpenGenerator {
                generator: generator_id(&base),
            }],
        );
        let invalid_batch = DcContingencyDefinition::new(
            ContingencyId::new("invalid-batch").unwrap(),
            vec![
                DcContingencyAction::OpenBranch {
                    branch: branch.clone(),
                },
                DcContingencyAction::OpenBranch { branch },
            ],
        );

        let study =
            DcContingencyInstance::new(base.clone(), vec![valid_sibling, invalid_batch]).unwrap();

        assert!(study.cases()[0].is_prepared());
        assert!(!study.cases()[1].is_prepared());
        assert_eq!(
            study.cases()[1].preparation_failure().unwrap().kind(),
            DcContingencyFailureKind::InvalidAction
        );
        assert_eq!(
            study.cases()[1]
                .preparation_failure()
                .unwrap()
                .diagnostic_code(),
            Some("VALIDATE.UPDATE.DUPLICATE_FIELD")
        );
        assert!(base.network().branches()[0].in_service);
        assert!(base.network().generators()[0].in_service);
        assert!(!study.cases()[0].instance().unwrap().network().generators()[0].in_service);
        assert!(study.cases()[0].instance().unwrap().network().branches()[0].in_service);
    }

    #[test]
    fn unresolved_outage_is_retained_without_discarding_prepared_siblings() {
        let base = base_instance();
        let valid = DcContingencyDefinition::new(
            ContingencyId::new("valid").unwrap(),
            vec![DcContingencyAction::OpenBranch {
                branch: branch_id(&base, 0),
            }],
        );
        let unresolved = DcContingencyDefinition::new(
            ContingencyId::new("unresolved").unwrap(),
            vec![DcContingencyAction::OpenBranch {
                branch: ComponentId::new("branch", "missing").unwrap(),
            }],
        );
        let study = DcContingencyInstance::new(base, vec![valid, unresolved]).unwrap();

        assert!(study.cases()[0].is_prepared());
        assert!(!study.cases()[1].is_prepared());
        assert_eq!(
            study.cases()[1].preparation_failure().unwrap().kind(),
            DcContingencyFailureKind::UnknownEquipment
        );
        assert_eq!(
            study.cases()[1]
                .preparation_failure()
                .unwrap()
                .diagnostic_code(),
            Some("VALIDATE.UPDATE.COMPONENT_UNKNOWN")
        );
    }

    #[test]
    fn invalid_global_ids_and_case_definitions_are_rejected() {
        let base = base_instance();
        let id = ContingencyId::new("duplicate").unwrap();
        let first = DcContingencyDefinition::new(id.clone(), vec![]);
        let second = DcContingencyDefinition::new(id, vec![]);
        let empty = DcContingencyInstance::new(base.clone(), vec![]).unwrap_err();
        assert_eq!(empty.code().code, "BUILD.CONTINGENCY.CASES_EMPTY");
        let duplicate = DcContingencyInstance::new(base.clone(), vec![first, second]).unwrap_err();
        assert_eq!(duplicate.code().code, "BUILD.CONTINGENCY.ID_DUPLICATE");
        assert_eq!(duplicate.category(), powerio_tx::ErrorCategory::Data);

        let invalid_type = DcContingencyDefinition::new(
            ContingencyId::new("wrong-type").unwrap(),
            vec![DcContingencyAction::OpenBranch {
                branch: generator_id(&base),
            }],
        );
        let study = DcContingencyInstance::new(base.clone(), vec![invalid_type]).unwrap();
        assert_eq!(
            study.cases()[0].preparation_failure().unwrap().kind(),
            DcContingencyFailureKind::InvalidAction
        );

        let mut network = base.network().clone();
        network.branches_mut()[0].in_service = false;
        let open_base = DcPfInstance::from_network(network).unwrap();
        let already_open = DcContingencyDefinition::new(
            ContingencyId::new("already-open").unwrap(),
            vec![DcContingencyAction::OpenBranch {
                branch: branch_id(&open_base, 0),
            }],
        );
        let study = DcContingencyInstance::new(open_base, vec![already_open]).unwrap();
        assert_eq!(
            study.cases()[0].preparation_failure().unwrap().kind(),
            DcContingencyFailureKind::EquipmentNotInService
        );
    }

    #[test]
    fn stable_ids_and_outage_definitions_round_trip_as_validated_json() {
        let base = base_instance();
        let definition = DcContingencyDefinition::new(
            ContingencyId::new("case-42").unwrap(),
            vec![DcContingencyAction::OpenBranch {
                branch: branch_id(&base, 0),
            }],
        )
        .with_label("same display label");
        let text = serde_json::to_string(&definition).unwrap();
        let decoded: DcContingencyDefinition = serde_json::from_str(&text).unwrap();
        assert_eq!(decoded, definition);

        let invalid_id = r#"{"id":" leading","actions":[]}"#;
        assert!(serde_json::from_str::<DcContingencyDefinition>(invalid_id).is_err());
        let invalid_label = r#"{"id":"case-1","label":" ","actions":[]}"#;
        assert!(serde_json::from_str::<DcContingencyDefinition>(invalid_label).is_err());
        let unknown_field = r#"{"id":"case-1","actions":[],"unexpected":true}"#;
        assert!(serde_json::from_str::<DcContingencyDefinition>(unknown_field).is_err());
    }

    #[test]
    fn contingency_ids_and_labels_are_bounded() {
        assert!(ContingencyId::new("").is_err());
        assert!(ContingencyId::new(" leading").is_err());
        assert!(ContingencyId::new("trailing ").is_err());
        assert!(ContingencyId::new("bad\nline").is_err());
        assert!(ContingencyId::new("x".repeat(MAX_CONTINGENCY_ID_BYTES + 1)).is_err());
        let definition = DcContingencyDefinition::new(ContingencyId::new("valid").unwrap(), vec![])
            .with_label(" ");
        assert!(DcContingencyInstance::new(base_instance(), vec![definition]).is_err());
    }
}

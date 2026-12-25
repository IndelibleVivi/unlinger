use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::path::Path;
use unlinger_core::{
    BrowserCompatibility, BrowserCompatibilityDecision, BrowserProduct, CleanupPlan,
    EvidenceFamily, EvidenceItem, GateLedger, IncidentReport, IncidentRevalidator, IncidentState,
    ProcessGraph, ProcessRecord, ProcessRole, ProcessRoleCount, ProcessTarget, Revalidation,
    RevalidationPhase, RevalidationStatus, RootSummary, RuntimeArtifactCandidate, Snapshot,
    SnapshotCoverage, fingerprint_parts, fingerprint_process_identity,
};

const STANDARD_PROFILE_MARKERS: &[&str] = &[
    "/library/application support/google/chrome",
    "/library/application support/chromium",
    "/library/application support/microsoft edge",
];

const HEADLESS_MARKERS: &[&str] = &["--headless", "--headless=new", "--headless=old"];
const TRANSPORT_MARKERS: &[&str] = &["--remote-debugging-pipe", "--remote-debugging-port"];
const MINIMUM_CANDIDATE_AGE_MICROS: u64 = 60 * 1_000_000;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RevalidationDiagnostic {
    pub incident_id: String,
    pub phase: RevalidationDiagnosticPhase,
    pub snapshot_observed_at_unix_millis: u64,
    pub coverage: SnapshotCoverage,
    pub cause: RevalidationIncompleteCause,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RevalidationDiagnosticPhase {
    BeforeSignal,
    RevivalCheck,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RevalidationIncompleteCause {
    Coverage {
        unreadable: bool,
        listed_count_mismatch: bool,
        snapshot_count_mismatch: bool,
    },
    MissingSignaturePack {
        signature_pack: String,
        signature_version: String,
    },
    RelatedProcess {
        pid: u32,
        identity_fingerprint: String,
        associations: Vec<RevalidationAssociation>,
        missing_fields: Vec<RevalidationMissingField>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RevalidationAssociation {
    FrozenTarget,
    TargetProcessGroup,
    TargetExecutable,
    Controller,
    BrowserRoot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RevalidationMissingField {
    ExecutablePath,
    Arguments,
    ExecutableFileIdentity,
    MappedExecutableDevice,
    MappedExecutableInode,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SignaturePack {
    pub schema_version: u32,
    pub id: String,
    pub version: String,
    pub supported_versions: String,
    #[serde(default)]
    pub task_controller_version: Option<String>,
    #[serde(default)]
    pub session_owner_controller_version: Option<String>,
    pub controller_markers: Vec<String>,
    pub framework_markers: Vec<String>,
    pub ephemeral_profile_markers: Vec<String>,
    pub browser_executable_markers: Vec<String>,
    pub recorder_executable_basenames: Vec<String>,
    pub graceful_strategy: GracefulStrategy,
    pub version_policy: VersionPolicy,
    pub artifact_policy: ArtifactPolicy,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum GracefulStrategy {
    OsTermOnly,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum VersionPolicy {
    Observational,
    ExactAllowlist {
        bundle_id: String,
        versions: Vec<String>,
    },
    BoundedRange {
        bundle_id: String,
        minimum_inclusive: String,
        maximum_inclusive: String,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ArtifactPolicy {
    pub devtools_active_port: bool,
}

impl SignaturePack {
    fn validate(&self) -> Result<(), RuleError> {
        if self.schema_version != 2 {
            return Err(RuleError::InvalidPack(format!(
                "{} has unsupported schema {}",
                self.id, self.schema_version
            )));
        }
        if self.id.trim().is_empty()
            || self.version.trim().is_empty()
            || self.supported_versions.trim().is_empty()
            || self.controller_markers.is_empty()
            || self.framework_markers.is_empty()
            || self.ephemeral_profile_markers.is_empty()
            || self.browser_executable_markers.is_empty()
            || self.recorder_executable_basenames.is_empty()
        {
            return Err(RuleError::InvalidPack(format!(
                "{} is missing a required field or marker family",
                self.id
            )));
        }
        for controller_version in [
            self.task_controller_version.as_deref(),
            self.session_owner_controller_version.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !valid_controller_version_spec(controller_version) {
                return Err(RuleError::InvalidPack(format!(
                    "{} contains an invalid controller version spec",
                    self.id
                )));
            }
        }
        for marker in self
            .controller_markers
            .iter()
            .chain(&self.framework_markers)
            .chain(&self.ephemeral_profile_markers)
            .chain(&self.browser_executable_markers)
        {
            if marker.trim().len() < 4 {
                return Err(RuleError::InvalidPack(format!(
                    "{} contains an unsafe short marker",
                    self.id
                )));
            }
        }
        let mut recorder_names = BTreeSet::new();
        for basename in &self.recorder_executable_basenames {
            let normalized = basename.trim().to_ascii_lowercase();
            if normalized.is_empty()
                || normalized != basename.as_str()
                || normalized.contains('/')
                || normalized.contains('\\')
                || !recorder_names.insert(normalized)
            {
                return Err(RuleError::InvalidPack(format!(
                    "{} contains an invalid or duplicate recorder basename",
                    self.id
                )));
            }
        }
        self.version_policy.validate(&self.id)?;
        Ok(())
    }
}

impl VersionPolicy {
    fn validate(&self, pack_id: &str) -> Result<(), RuleError> {
        match self {
            Self::Observational => Ok(()),
            Self::ExactAllowlist {
                bundle_id,
                versions,
            } => {
                validate_bundle_id(pack_id, bundle_id)?;
                if versions.is_empty() {
                    return Err(RuleError::InvalidPack(format!(
                        "{pack_id} exact version allowlist is empty"
                    )));
                }
                let mut unique = BTreeSet::new();
                for version in versions {
                    parse_dotted_version(version).ok_or_else(|| {
                        RuleError::InvalidPack(format!(
                            "{pack_id} contains an invalid exact version"
                        ))
                    })?;
                    if !unique.insert(version) {
                        return Err(RuleError::InvalidPack(format!(
                            "{pack_id} contains a duplicate exact version"
                        )));
                    }
                }
                Ok(())
            }
            Self::BoundedRange {
                bundle_id,
                minimum_inclusive,
                maximum_inclusive,
            } => {
                validate_bundle_id(pack_id, bundle_id)?;
                let minimum = parse_dotted_version(minimum_inclusive).ok_or_else(|| {
                    RuleError::InvalidPack(format!("{pack_id} contains an invalid minimum version"))
                })?;
                let maximum = parse_dotted_version(maximum_inclusive).ok_or_else(|| {
                    RuleError::InvalidPack(format!("{pack_id} contains an invalid maximum version"))
                })?;
                if minimum > maximum {
                    return Err(RuleError::InvalidPack(format!(
                        "{pack_id} version range is reversed"
                    )));
                }
                Ok(())
            }
        }
    }
}

fn validate_bundle_id(pack_id: &str, bundle_id: &str) -> Result<(), RuleError> {
    if bundle_id.is_empty()
        || bundle_id.len() > 192
        || bundle_id.trim() != bundle_id
        || !bundle_id.contains('.')
    {
        return Err(RuleError::InvalidPack(format!(
            "{pack_id} contains an invalid bundle id"
        )));
    }
    Ok(())
}

fn parse_dotted_version(value: &str) -> Option<Vec<u64>> {
    if value.is_empty() || value.len() > 64 {
        return None;
    }
    let components = value.split('.').collect::<Vec<_>>();
    if components.is_empty() || components.len() > 8 {
        return None;
    }
    let mut parsed = components
        .into_iter()
        .map(|component| {
            (!component.is_empty() && component.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| component.parse::<u64>().ok())
                .flatten()
        })
        .collect::<Option<Vec<_>>>()?;
    while parsed.len() > 1 && parsed.last() == Some(&0) {
        parsed.pop();
    }
    Some(parsed)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BrowserVersionGate {
    ExactSupported,
    RangeSupported,
    Observational,
    MissingFacts,
    MixedFacts,
    UnsupportedProduct,
    UnsupportedVersion,
}

impl BrowserVersionGate {
    fn supported(self) -> bool {
        matches!(self, Self::ExactSupported | Self::RangeSupported)
    }
}

fn evaluate_browser_versions(
    browser_roots: &[&ProcessRecord],
    policy: &VersionPolicy,
) -> BrowserVersionGate {
    let facts = browser_roots
        .iter()
        .filter_map(|process| process.runtime.app_bundle.as_ref())
        .collect::<Vec<_>>();
    if facts.len() != browser_roots.len() {
        return BrowserVersionGate::MissingFacts;
    }
    let unique = facts
        .iter()
        .map(|fact| (fact.bundle_id.as_str(), fact.short_version.as_str()))
        .collect::<BTreeSet<_>>();
    if unique.len() != 1 {
        return BrowserVersionGate::MixedFacts;
    }
    let fact = facts[0];
    match policy {
        VersionPolicy::Observational => BrowserVersionGate::Observational,
        VersionPolicy::ExactAllowlist {
            bundle_id,
            versions,
        } => {
            if fact.bundle_id != *bundle_id {
                BrowserVersionGate::UnsupportedProduct
            } else if versions.contains(&fact.short_version) {
                BrowserVersionGate::ExactSupported
            } else {
                BrowserVersionGate::UnsupportedVersion
            }
        }
        VersionPolicy::BoundedRange {
            bundle_id,
            minimum_inclusive,
            maximum_inclusive,
        } => {
            if fact.bundle_id != *bundle_id {
                return BrowserVersionGate::UnsupportedProduct;
            }
            let Some(version) = parse_dotted_version(&fact.short_version) else {
                return BrowserVersionGate::UnsupportedVersion;
            };
            let Some(minimum) = parse_dotted_version(minimum_inclusive) else {
                return BrowserVersionGate::UnsupportedVersion;
            };
            let Some(maximum) = parse_dotted_version(maximum_inclusive) else {
                return BrowserVersionGate::UnsupportedVersion;
            };
            if minimum <= version && version <= maximum {
                BrowserVersionGate::RangeSupported
            } else {
                BrowserVersionGate::UnsupportedVersion
            }
        }
    }
}

fn browser_product(bundle_id: &str) -> BrowserProduct {
    match bundle_id.to_ascii_lowercase().as_str() {
        "com.google.chrome.for.testing" => BrowserProduct::ChromeForTesting,
        "org.chromium.chromium" => BrowserProduct::Chromium,
        "com.google.chrome" => BrowserProduct::GoogleChrome,
        _ => BrowserProduct::Other,
    }
}

fn browser_compatibility(
    browser_roots: &[&ProcessRecord],
    version_gate: Option<BrowserVersionGate>,
    unverified_controller_reason: Option<&'static str>,
    control_path_incomplete: bool,
) -> BrowserCompatibility {
    let facts = browser_roots
        .iter()
        .filter_map(|process| process.runtime.app_bundle.as_ref())
        .collect::<Vec<_>>();
    let bundle_ids = facts
        .iter()
        .map(|fact| fact.bundle_id.as_str())
        .collect::<BTreeSet<_>>();
    let versions = facts
        .iter()
        .map(|fact| fact.short_version.as_str())
        .collect::<BTreeSet<_>>();
    let product = if facts.len() == browser_roots.len() && bundle_ids.len() == 1 {
        browser_product(facts[0].bundle_id.as_str())
    } else {
        BrowserProduct::Unknown
    };
    let observed_version = (facts.len() == browser_roots.len() && versions.len() == 1)
        .then(|| facts[0].short_version.clone());

    let (decision, reason_id) = match version_gate {
        Some(BrowserVersionGate::MixedFacts) => (
            BrowserCompatibilityDecision::Protected,
            Some("protection.browser_version_mixed"),
        ),
        Some(BrowserVersionGate::UnsupportedProduct) => (
            BrowserCompatibilityDecision::Protected,
            Some("protection.browser_product_unsupported"),
        ),
        Some(BrowserVersionGate::UnsupportedVersion) => (
            BrowserCompatibilityDecision::Protected,
            Some("protection.browser_version_unsupported"),
        ),
        Some(BrowserVersionGate::MissingFacts) => (
            BrowserCompatibilityDecision::Unknown,
            Some("protection.browser_version_missing"),
        ),
        Some(BrowserVersionGate::Observational) => (
            BrowserCompatibilityDecision::ObserveOnly,
            Some("protection.version_observational_only"),
        ),
        Some(BrowserVersionGate::ExactSupported | BrowserVersionGate::RangeSupported)
            if unverified_controller_reason.is_some() =>
        {
            (
                BrowserCompatibilityDecision::Protected,
                unverified_controller_reason,
            )
        }
        Some(BrowserVersionGate::ExactSupported | BrowserVersionGate::RangeSupported)
            if control_path_incomplete =>
        {
            (
                BrowserCompatibilityDecision::Protected,
                Some("protection.debug_peer_visibility_incomplete"),
            )
        }
        Some(BrowserVersionGate::ExactSupported | BrowserVersionGate::RangeSupported) => {
            (BrowserCompatibilityDecision::Automatic, None)
        }
        None => (
            BrowserCompatibilityDecision::Unknown,
            Some("ambiguity.browser_root_missing"),
        ),
    };
    BrowserCompatibility {
        product,
        observed_version,
        decision,
        reason_id: reason_id.map(str::to_owned),
    }
}

fn policy_bundle_id(policy: &VersionPolicy) -> Option<&str> {
    match policy {
        VersionPolicy::Observational => None,
        VersionPolicy::ExactAllowlist { bundle_id, .. }
        | VersionPolicy::BoundedRange { bundle_id, .. } => Some(bundle_id),
    }
}

/// A recognized Playwright CLI controller that is not using an opaque
/// `unlinger-<id>` task/session-owner selector.
fn ordinary_cli_session(controller: &ProcessRecord) -> bool {
    controller
        .runtime
        .playwright_cli
        .as_ref()
        .is_some_and(|cli| unlinger_core::task_id_from_session(&cli.session_name).is_none())
}

fn parse_strict_semver_triple(value: &str) -> Option<(u64, u64, u64)> {
    let mut parts = value.split('.');
    let (Some(major), Some(minor), Some(patch), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let parse = |part: &str| {
        (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse::<u64>().ok())
            .flatten()
    };
    Some((parse(major)?, parse(minor)?, parse(patch)?))
}

fn valid_controller_version_spec(spec: &str) -> bool {
    let spec = spec.trim();
    if spec.is_empty() {
        return false;
    }
    if let Some((min_str, max_str)) = spec.split_once("..=") {
        if max_str.contains("..=") {
            return false;
        }
        let (Some(min), Some(max)) = (
            parse_strict_semver_triple(min_str),
            parse_strict_semver_triple(max_str),
        ) else {
            return false;
        };
        return min <= max;
    }
    true
}

fn controller_version_matches(policy_spec: &str, observed: &str) -> bool {
    if let Some((min_str, max_str)) = policy_spec.split_once("..=") {
        let (Some(min), Some(max)) = (
            parse_strict_semver_triple(min_str),
            parse_strict_semver_triple(max_str),
        ) else {
            return false;
        };
        let core = match observed.split_once('-') {
            Some((prefix, prerelease)) => {
                if prerelease.is_empty()
                    || !prerelease
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.')
                {
                    return false;
                }
                prefix
            }
            None => observed,
        };
        let Some(parsed) = parse_strict_semver_triple(core) else {
            return false;
        };
        return min <= parsed && parsed <= max;
    }
    policy_spec == observed
}

fn ordinary_controller_version_supported(pack: &SignaturePack, controller: &ProcessRecord) -> bool {
    controller
        .runtime
        .playwright_cli
        .as_ref()
        .is_some_and(|cli| {
            pack.session_owner_controller_version
                .as_deref()
                .is_some_and(|spec| controller_version_matches(spec, &cli.version))
        })
}

/// The typed reason a `has_controller` session cannot be trusted for
/// automatic action, or `None` when an exact binding covers this controller.
fn unverified_controller_reason(
    has_controller: bool,
    has_task_binding: bool,
    has_session_owner: bool,
    controller: &ProcessRecord,
    pack: &SignaturePack,
) -> Option<&'static str> {
    if !has_controller || has_task_binding || has_session_owner {
        return None;
    }
    Some(
        if ordinary_cli_session(controller)
            && ordinary_controller_version_supported(pack, controller)
        {
            "protection.ordinary_session_owner_unverified"
        } else {
            "protection.controller_version_unverified"
        },
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CandidateAgeGate {
    Eligible,
    TooYoung,
    Unknown,
}

fn candidate_age_gate(
    observed_at_unix_millis: u64,
    started_at_unix_micros: u64,
) -> CandidateAgeGate {
    if started_at_unix_micros == 0 {
        return CandidateAgeGate::Unknown;
    }
    let Some(observed_at_unix_micros) = observed_at_unix_millis.checked_mul(1_000) else {
        return CandidateAgeGate::Unknown;
    };
    let Some(age) = observed_at_unix_micros.checked_sub(started_at_unix_micros) else {
        return CandidateAgeGate::Unknown;
    };
    if age < MINIMUM_CANDIDATE_AGE_MICROS {
        CandidateAgeGate::TooYoung
    } else {
        CandidateAgeGate::Eligible
    }
}

#[derive(Clone, Debug)]
pub struct RuleSet {
    packs: Vec<SignaturePack>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrowserAutomaticActionLevel {
    Automatic,
    ObserveOnly,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrowserFamilySupport {
    pub family: String,
    pub product: BrowserProduct,
    pub admitted_versions: Vec<String>,
    pub automatic_action_level: BrowserAutomaticActionLevel,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrowserSupportCatalog {
    pub support_revision: String,
    pub families: Vec<BrowserFamilySupport>,
}

impl RuleSet {
    pub fn embedded() -> Result<Self, RuleError> {
        let sources = [
            include_str!("../../../rules/agent-browser.toml"),
            include_str!("../../../rules/playwright.toml"),
            include_str!("../../../rules/puppeteer.toml"),
        ];
        let mut packs = Vec::with_capacity(sources.len());
        let mut ids = BTreeSet::new();
        for source in sources {
            let pack: SignaturePack =
                toml::from_str(source).map_err(|error| RuleError::Parse(error.to_string()))?;
            pack.validate()?;
            if !ids.insert(pack.id.clone()) {
                return Err(RuleError::InvalidPack(format!(
                    "duplicate pack id {}",
                    pack.id
                )));
            }
            packs.push(pack);
        }
        packs.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(Self { packs })
    }

    #[must_use]
    pub fn packs(&self) -> &[SignaturePack] {
        &self.packs
    }

    #[must_use]
    pub fn browser_support_catalog(&self) -> BrowserSupportCatalog {
        let support_revision = format!(
            "rules:{}",
            self.packs
                .iter()
                .map(|pack| format!("{}@{}", pack.id, pack.version))
                .collect::<Vec<_>>()
                .join("|")
        );
        let families = self
            .packs
            .iter()
            .map(|pack| {
                let (product, admitted_versions, automatic_action_level) =
                    match &pack.version_policy {
                        VersionPolicy::Observational => (
                            BrowserProduct::Unknown,
                            Vec::new(),
                            BrowserAutomaticActionLevel::ObserveOnly,
                        ),
                        VersionPolicy::ExactAllowlist {
                            bundle_id,
                            versions,
                        } => (
                            browser_product(bundle_id),
                            versions.clone(),
                            BrowserAutomaticActionLevel::Automatic,
                        ),
                        VersionPolicy::BoundedRange {
                            bundle_id,
                            minimum_inclusive,
                            maximum_inclusive,
                        } => (
                            browser_product(bundle_id),
                            vec![format!("{minimum_inclusive}..={maximum_inclusive}")],
                            BrowserAutomaticActionLevel::Automatic,
                        ),
                    };
                BrowserFamilySupport {
                    family: pack.id.clone(),
                    product,
                    admitted_versions,
                    automatic_action_level,
                }
            })
            .collect();
        BrowserSupportCatalog {
            support_revision,
            families,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RuleError {
    Parse(String),
    InvalidPack(String),
    InvalidGraph(String),
}

impl Display for RuleError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(message) => write!(formatter, "could not parse signature pack: {message}"),
            Self::InvalidPack(message) => write!(formatter, "invalid signature pack: {message}"),
            Self::InvalidGraph(message) => write!(formatter, "invalid process graph: {message}"),
        }
    }
}

impl Error for RuleError {}

#[derive(Clone, Debug, Default)]
pub struct AnalyzerContext {
    pub self_pid: Option<u32>,
    pub ancestor_pids: BTreeSet<u32>,
    pub task_controllers: Vec<unlinger_core::TaskControllerBinding>,
    /// Durable host-declared ownership of ordinary Playwright CLI sessions.
    /// Absence is the normal, protected state.
    pub session_owners: Vec<unlinger_core::SessionOwnerBinding>,
}

#[derive(Clone, Debug)]
pub struct Analyzer {
    rules: RuleSet,
    context: AnalyzerContext,
}

#[derive(Clone, Debug)]
struct Candidate<'a> {
    pack: &'a SignaturePack,
    root_pid: u32,
    controller_pid: Option<u32>,
    browser_root_pids: Vec<u32>,
    member_pids: Vec<u32>,
    pack_anchor_count: usize,
}

impl Analyzer {
    #[must_use]
    pub fn new(rules: RuleSet, context: AnalyzerContext) -> Self {
        Self { rules, context }
    }

    #[must_use]
    pub fn rules(&self) -> &RuleSet {
        &self.rules
    }

    pub fn observe(&self, snapshot: &Snapshot) -> Result<Vec<IncidentReport>, RuleError> {
        let graph = ProcessGraph::from_snapshot(snapshot)
            .map_err(|error| RuleError::InvalidGraph(error.to_string()))?;
        let candidates = self.candidates(&graph);
        let mut reports = candidates
            .iter()
            .filter_map(|candidate| {
                self.classify(&graph, candidate, snapshot.observed_at_unix_millis)
            })
            .collect::<Vec<_>>();
        reports.sort_by(|left, right| left.incident_id.cmp(&right.incident_id));
        Ok(reports)
    }

    #[must_use]
    pub fn reconcile(
        &self,
        first: &[IncidentReport],
        second: &[IncidentReport],
    ) -> Vec<IncidentReport> {
        self.reconcile_with_abandonment(first, second, &BTreeSet::new())
    }

    #[must_use]
    pub fn reconcile_with_abandonment(
        &self,
        first: &[IncidentReport],
        second: &[IncidentReport],
        confirmed_tracking_keys: &BTreeSet<String>,
    ) -> Vec<IncidentReport> {
        let first_by_key = first
            .iter()
            .map(|report| (report.tracking_key.as_str(), report))
            .collect::<BTreeMap<_, _>>();
        let mut reconciled = second.to_vec();
        for report in &mut reconciled {
            if report.state != IncidentState::Cooling {
                continue;
            }
            let Some(previous) = first_by_key.get(report.tracking_key.as_str()) else {
                continue;
            };
            if previous.state != IncidentState::Cooling {
                continue;
            }
            let unchanged = previous.root.identity_fingerprint == report.root.identity_fingerprint
                && previous.member_fingerprint == report.member_fingerprint;
            report.gates.stable_across_two_observations = unchanged;
            report.gates.process_identity_unchanged = unchanged;
            report.gates.confirmed_abandonment =
                confirmed_tracking_keys.contains(&report.tracking_key);
            if unchanged && report.gates.cleanup_eligible() {
                report.state = IncidentState::Confirmed;
                report.evidence.push(EvidenceItem {
                    id: "abandonment.grace_elapsed".to_owned(),
                    family: EvidenceFamily::Abandonment,
                    source_pid: Some(report.root.pid),
                });
                report.evidence.push(EvidenceItem {
                    id: "observation.stable_twice".to_owned(),
                    family: EvidenceFamily::Abandonment,
                    source_pid: Some(report.root.pid),
                });
            } else if !unchanged {
                report.state = IncidentState::Ambiguous;
                report.gates.no_protection_rule = false;
                report.evidence.push(EvidenceItem {
                    id: "protection.identity_or_membership_changed".to_owned(),
                    family: EvidenceFamily::Protection,
                    source_pid: Some(report.root.pid),
                });
            }
            sort_evidence(&mut report.evidence);
        }
        reconciled
    }

    fn candidates<'a>(&'a self, graph: &ProcessGraph) -> Vec<Candidate<'a>> {
        let mut selected: BTreeMap<u32, Candidate<'a>> = BTreeMap::new();
        for pack in self.rules.packs() {
            let browser_roots = graph
                .processes()
                .filter(|process| is_browser_root(process, pack))
                .map(ProcessRecord::pid)
                .collect::<Vec<_>>();
            let browser_root_set = browser_roots.iter().copied().collect::<BTreeSet<_>>();
            let controllers = graph
                .processes()
                .filter(|process| {
                    !browser_root_set.contains(&process.pid()) && matches_controller(process, pack)
                })
                .map(ProcessRecord::pid)
                .collect::<BTreeSet<_>>();

            let mut by_controller: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            let mut unowned = Vec::new();
            for browser_pid in browser_roots {
                let nearest_controller = graph
                    .ancestor_pids(browser_pid)
                    .into_iter()
                    .find(|pid| controllers.contains(pid));
                if let Some(controller_pid) = nearest_controller {
                    by_controller
                        .entry(controller_pid)
                        .or_default()
                        .push(browser_pid);
                } else if graph
                    .get(browser_pid)
                    .is_some_and(|process| pack_anchor_count(process, pack) > 0)
                {
                    unowned.push(browser_pid);
                }
            }

            let controllers_with_browsers = by_controller.keys().copied().collect::<BTreeSet<_>>();
            for (controller_pid, mut browsers) in by_controller {
                browsers.sort_unstable();
                let mut members = vec![controller_pid];
                for browser_pid in &browsers {
                    members.extend(graph.descendant_pids(*browser_pid));
                }
                members.extend(joined_recorder_pids(graph, controller_pid, &browsers, pack));
                members.sort_unstable();
                members.dedup();
                let candidate = Candidate {
                    pack,
                    root_pid: controller_pid,
                    controller_pid: Some(controller_pid),
                    browser_root_pids: browsers,
                    member_pids: members,
                    pack_anchor_count: graph
                        .get(controller_pid)
                        .map_or(0, |process| pack_anchor_count(process, pack)),
                };
                select_candidate(&mut selected, candidate);
            }

            for controller_pid in controllers.difference(&controllers_with_browsers) {
                let Some(process) = graph.get(*controller_pid) else {
                    continue;
                };
                let candidate = Candidate {
                    pack,
                    root_pid: *controller_pid,
                    controller_pid: Some(*controller_pid),
                    browser_root_pids: Vec::new(),
                    member_pids: vec![*controller_pid],
                    pack_anchor_count: pack_anchor_count(process, pack),
                };
                select_candidate(&mut selected, candidate);
            }

            for browser_pid in unowned {
                let Some(process) = graph.get(browser_pid) else {
                    continue;
                };
                let candidate = Candidate {
                    pack,
                    root_pid: browser_pid,
                    controller_pid: None,
                    browser_root_pids: vec![browser_pid],
                    member_pids: graph.descendant_pids(browser_pid),
                    pack_anchor_count: pack_anchor_count(process, pack),
                };
                select_candidate(&mut selected, candidate);
            }
        }
        selected.into_values().collect()
    }

    fn classify(
        &self,
        graph: &ProcessGraph,
        candidate: &Candidate<'_>,
        observed_at_unix_millis: u64,
    ) -> Option<IncidentReport> {
        let root = graph.get(candidate.root_pid)?;
        let members = candidate
            .member_pids
            .iter()
            .filter_map(|pid| graph.get(*pid))
            .collect::<Vec<_>>();
        let browser_roots = candidate
            .browser_root_pids
            .iter()
            .filter_map(|pid| graph.get(*pid))
            .collect::<Vec<_>>();
        let has_browser_roots = !browser_roots.is_empty();

        let mut evidence = Vec::new();
        let mut protection = BTreeSet::new();
        let same_user = members
            .iter()
            .all(|process| process.uid == graph.current_uid() && process.uid != 0);
        if !same_user {
            protection.insert("protection.uid_or_root".to_owned());
        }

        if candidate.member_pids.contains(&0) || candidate.member_pids.contains(&1) {
            protection.insert("protection.system_pid".to_owned());
        }
        if self
            .context
            .self_pid
            .is_some_and(|pid| candidate.member_pids.contains(&pid))
            || candidate
                .member_pids
                .iter()
                .any(|pid| self.context.ancestor_pids.contains(pid))
        {
            protection.insert("protection.unlinger_or_ancestor".to_owned());
        }

        if candidate
            .member_pids
            .iter()
            .any(|pid| graph.lineage_has_cycle(*pid) || graph.has_unresolved_parent(*pid))
        {
            protection.insert("protection.incomplete_or_cyclic_graph".to_owned());
        }
        if members
            .iter()
            .any(|process| !process.has_complete_classification_facts())
        {
            protection.insert("protection.incomplete_process_facts".to_owned());
        }

        let has_controller = candidate.controller_pid.is_some();
        let framework_argument = candidate
            .controller_pid
            .and_then(|pid| graph.get(pid))
            .into_iter()
            .chain(browser_roots.iter().copied())
            .any(|process| process_contains_any(process, &candidate.pack.framework_markers));
        let headless = has_browser_roots
            && browser_roots
                .iter()
                .all(|process| args_contain_any(process, HEADLESS_MARKERS));
        let transport = browser_roots
            .iter()
            .any(|process| args_contain_any(process, TRANSPORT_MARKERS));
        let debug_pipe = browser_roots
            .iter()
            .any(|process| args_contain(process, "--remote-debugging-pipe"));
        let version_gate = has_browser_roots
            .then(|| evaluate_browser_versions(&browser_roots, &candidate.pack.version_policy));
        let recognized_browser_product = has_browser_roots
            && policy_bundle_id(&candidate.pack.version_policy).is_some_and(|bundle_id| {
                browser_roots.iter().all(|process| {
                    process
                        .runtime
                        .app_bundle
                        .as_ref()
                        .is_some_and(|fact| fact.bundle_id == bundle_id)
                })
            });

        let profile_paths = browser_roots
            .iter()
            .filter_map(|process| flag_value(process, "--user-data-dir"))
            .collect::<Vec<_>>();
        let standard_profile = profile_paths
            .iter()
            .any(|path| contains_any(path, STANDARD_PROFILE_MARKERS));
        let ephemeral_profile = !profile_paths.is_empty()
            && profile_paths.iter().all(|path| {
                contains_any(path, &candidate.pack.ephemeral_profile_markers)
                    && is_ephemeral_path(path)
            });
        let persistent_profile = !profile_paths.is_empty() && !ephemeral_profile;
        let manual_cdp = !has_controller
            && !ephemeral_profile
            && browser_roots
                .iter()
                .any(|process| args_contain(process, "--remote-debugging-port"));
        let shared_profile = profile_paths.iter().any(|profile| {
            graph.processes().any(|process| {
                !candidate.member_pids.contains(&process.pid())
                    && flag_value(process, "--user-data-dir")
                        .is_some_and(|other| normalize(&other) == normalize(profile))
            })
        });

        if standard_profile {
            protection.insert("protection.standard_browser_profile".to_owned());
        }
        if has_browser_roots && !headless {
            protection.insert("protection.headed_or_human_control".to_owned());
        }
        if persistent_profile {
            protection.insert("protection.persistent_or_unknown_profile".to_owned());
        }
        if manual_cdp {
            protection.insert("protection.manual_cdp".to_owned());
        }
        if shared_profile {
            protection.insert("protection.profile_shared_outside_incident".to_owned());
        }
        let has_debug_port = browser_roots
            .iter()
            .any(|process| args_contain(process, "--remote-debugging-port"));
        if browser_roots
            .iter()
            .any(|process| process.runtime.attached_debug_transport)
        {
            protection.insert("protection.attached_debug_peer".to_owned());
        }
        let control_path_incomplete = has_debug_port
            && browser_roots
                .iter()
                .any(|process| !process.runtime.debug_transport_facts_complete);
        if control_path_incomplete {
            protection.insert("protection.debug_peer_visibility_incomplete".to_owned());
        }
        let owned_task = (candidate.pack.id == "playwright")
            .then(|| self.owned_task_controller(root, candidate.pack))
            .flatten();
        let session_owner = (candidate.pack.id == "playwright" && owned_task.is_none())
            .then(|| self.bound_session_owner(root, candidate.pack))
            .flatten();
        let task_released = owned_task.is_some_and(|binding| binding.released);
        if let Some(binding) = owned_task {
            evidence.push(item(
                "provenance.task_registered",
                EvidenceFamily::AutomationProvenance,
                Some(root.pid()),
            ));
            if !binding.released {
                protection.insert("protection.task_owner_active".to_owned());
            }
            let cli = root
                .runtime
                .playwright_cli
                .as_ref()
                .expect("verified task controller");
            if cli.persistent {
                protection.insert("protection.persistent_or_unknown_profile".to_owned());
            }
            if cli.attached {
                protection.insert("protection.attached_debug_peer".to_owned());
            }
            if !root.runtime.descriptor_facts_complete
                || graph
                    .processes()
                    .any(|process| !process.runtime.task_session_facts_complete)
            {
                protection.insert("protection.task_client_visibility_incomplete".to_owned());
            }
            if !root
                .runtime
                .connected_named_unix_socket_fingerprints
                .is_empty()
                || self.task_has_live_work(graph, &binding.task_id)
            {
                protection.insert("protection.task_client_active".to_owned());
            }
        } else if has_controller {
            if let Some(binding) = session_owner {
                evidence.push(item(
                    "provenance.session_owner_registered",
                    EvidenceFamily::AutomationProvenance,
                    Some(root.pid()),
                ));
                if !binding.released {
                    protection.insert("protection.session_owner_active".to_owned());
                }
                let cli = root
                    .runtime
                    .playwright_cli
                    .as_ref()
                    .expect("verified session owner");
                if cli.persistent {
                    protection.insert("protection.persistent_or_unknown_profile".to_owned());
                }
                if cli.attached {
                    protection.insert("protection.attached_debug_peer".to_owned());
                }
                if !root.runtime.descriptor_facts_complete
                    || graph
                        .processes()
                        .any(|process| !process.runtime.task_session_facts_complete)
                {
                    protection.insert("protection.session_owner_visibility_incomplete".to_owned());
                }
                if !root
                    .runtime
                    .connected_named_unix_socket_fingerprints
                    .is_empty()
                    || self.ordinary_session_has_live_work(graph, binding)
                {
                    protection.insert("protection.session_owner_client_active".to_owned());
                }
            } else if ordinary_cli_session(root)
                && ordinary_controller_version_supported(candidate.pack, root)
            {
                // A compatible ordinary Playwright CLI controller is exactly
                // recognized and still refused: without an exact host-declared
                // owner lease there is no live-owner/abandonment evidence.
                protection.insert("protection.ordinary_session_owner_unverified".to_owned());
            } else {
                protection.insert("protection.controller_version_unverified".to_owned());
            }
        }
        match version_gate {
            Some(BrowserVersionGate::ExactSupported | BrowserVersionGate::RangeSupported) => {}
            Some(BrowserVersionGate::Observational) => {
                protection.insert("protection.version_observational_only".to_owned());
            }
            Some(BrowserVersionGate::MissingFacts) => {
                protection.insert("protection.browser_version_missing".to_owned());
            }
            Some(BrowserVersionGate::MixedFacts) => {
                protection.insert("protection.browser_version_mixed".to_owned());
            }
            Some(BrowserVersionGate::UnsupportedProduct) => {
                protection.insert("protection.browser_product_unsupported".to_owned());
            }
            Some(BrowserVersionGate::UnsupportedVersion) => {
                protection.insert("protection.browser_version_unsupported".to_owned());
            }
            None => evidence.push(item(
                "ambiguity.browser_root_missing",
                EvidenceFamily::Abandonment,
                candidate.controller_pid,
            )),
        }
        match candidate_age_gate(
            observed_at_unix_millis,
            root.identity.started_at_unix_micros,
        ) {
            CandidateAgeGate::Eligible => {}
            CandidateAgeGate::TooYoung => {
                protection.insert("protection.minimum_candidate_age_not_met".to_owned());
            }
            CandidateAgeGate::Unknown => {
                protection.insert("protection.candidate_age_unknown".to_owned());
            }
        }
        if has_browser_roots && has_plausible_unjoined_recorder(graph, candidate, &browser_roots) {
            protection.insert("protection.unjoined_recorder_residue".to_owned());
        }

        let mut provenance_categories = 0usize;
        if has_controller {
            provenance_categories += 1;
            evidence.push(item(
                "provenance.controller_lineage",
                EvidenceFamily::AutomationProvenance,
                candidate.controller_pid,
            ));
        }
        if framework_argument {
            provenance_categories += 1;
            evidence.push(item(
                "provenance.framework_marker",
                EvidenceFamily::AutomationProvenance,
                Some(root.pid()),
            ));
        }
        if ephemeral_profile {
            provenance_categories += 1;
            evidence.push(item(
                "provenance.ephemeral_profile",
                EvidenceFamily::AutomationProvenance,
                candidate.browser_root_pids.first().copied(),
            ));
            evidence.push(item(
                "isolation.dedicated_ephemeral_profile",
                EvidenceFamily::Isolation,
                candidate.browser_root_pids.first().copied(),
            ));
        }
        if transport {
            provenance_categories += 1;
            evidence.push(item(
                if debug_pipe {
                    "provenance.private_debug_pipe"
                } else {
                    "provenance.debug_port"
                },
                EvidenceFamily::AutomationProvenance,
                candidate.browser_root_pids.first().copied(),
            ));
        }
        if headless {
            provenance_categories += 1;
            evidence.push(item(
                "provenance.headless_mode",
                EvidenceFamily::AutomationProvenance,
                candidate.browser_root_pids.first().copied(),
            ));
        }
        if recognized_browser_product {
            provenance_categories += 1;
            evidence.push(item(
                "provenance.automation_browser_binary",
                EvidenceFamily::AutomationProvenance,
                candidate.browser_root_pids.first().copied(),
            ));
        }
        match version_gate {
            Some(BrowserVersionGate::ExactSupported) => evidence.push(item(
                "version.browser_exact_allowlist",
                EvidenceFamily::AutomationProvenance,
                candidate.browser_root_pids.first().copied(),
            )),
            Some(BrowserVersionGate::RangeSupported) => evidence.push(item(
                "version.browser_bounded_range",
                EvidenceFamily::AutomationProvenance,
                candidate.browser_root_pids.first().copied(),
            )),
            _ => {}
        }
        let framework_anchor = has_controller || framework_argument || ephemeral_profile;
        let strong_provenance = framework_anchor && provenance_categories >= 3;

        let verified_owner_release = owned_task
            .map(|binding| binding.released)
            .or_else(|| session_owner.map(|binding| binding.released));
        let owner_released = verified_owner_release == Some(true);

        let controller_parent_live = !owner_released
            && candidate.controller_pid.is_some_and(|pid| {
                graph.get(pid).is_some_and(|controller| {
                    controller.parent_pid > 1 && graph.get(controller.parent_pid).is_some()
                })
            });
        let controller_reparented = candidate.controller_pid.is_some_and(|pid| {
            graph
                .get(pid)
                .is_some_and(|controller| controller.parent_pid == 1)
        });
        let owner_missing = match verified_owner_release {
            Some(released) => released,
            None => {
                controller_reparented
                    || (candidate.controller_pid.is_none()
                        && has_browser_roots
                        && browser_roots.iter().all(|browser| {
                            browser.parent_pid == 1 || graph.get(browser.parent_pid).is_none()
                        }))
            }
        };
        if task_released {
            evidence.push(item(
                "abandonment.task_released",
                EvidenceFamily::Abandonment,
                Some(root.pid()),
            ));
        } else if session_owner.is_some_and(|binding| binding.released) {
            evidence.push(item(
                "abandonment.session_owner_released",
                EvidenceFamily::Abandonment,
                Some(root.pid()),
            ));
        } else if controller_parent_live {
            evidence.push(item(
                "abandonment.live_controller_owner",
                EvidenceFamily::Abandonment,
                candidate.controller_pid,
            ));
        } else if controller_reparented {
            evidence.push(item(
                "abandonment.controller_reparented",
                EvidenceFamily::Abandonment,
                candidate.controller_pid,
            ));
        } else if owner_missing {
            evidence.push(item(
                "abandonment.controller_missing",
                EvidenceFamily::Abandonment,
                Some(root.pid()),
            ));
        }

        let isolated = ephemeral_profile && !shared_profile && !standard_profile;
        for id in &protection {
            evidence.push(item(id, EvidenceFamily::Protection, Some(root.pid())));
        }
        sort_evidence(&mut evidence);

        let gates = GateLedger {
            same_user,
            strong_automation_provenance: strong_provenance,
            confirmed_abandonment: false,
            isolated_session: isolated,
            stable_across_two_observations: false,
            process_identity_unchanged: false,
            no_protection_rule: protection.is_empty(),
        };
        let state = if !protection.is_empty() {
            IncidentState::Protected
        } else if controller_parent_live {
            IncidentState::Active
        } else if strong_provenance && owner_missing && isolated {
            IncidentState::Cooling
        } else {
            IncidentState::Ambiguous
        };

        let identity_fingerprint = fingerprint_process_identity(&root.identity);
        let incident_key = format!(
            "{}:{}:{}",
            candidate.pack.id, root.identity.pid, identity_fingerprint
        );
        let tracking_key_row = format!("{}:{}", candidate.pack.id, root.identity.pid);
        let mut role_counts = BTreeMap::<ProcessRole, usize>::new();
        let mut targets = Vec::with_capacity(members.len());
        for process in &members {
            let role = process_role(process, candidate);
            *role_counts.entry(role).or_default() += 1;
            targets.push(ProcessTarget {
                identity: process.identity.clone(),
                process_group_id: process.process_group_id,
                role,
            });
        }
        let mut session_rows = profile_paths
            .iter()
            .map(|path| normalize(path))
            .collect::<Vec<_>>();
        session_rows.sort_unstable();
        let session_fingerprint = if session_rows.is_empty() {
            let fallback = format!("{}:{}", candidate.pack.id, identity_fingerprint);
            format!("ses-{}", fingerprint_parts([fallback.as_bytes()]))
        } else {
            format!(
                "ses-{}",
                fingerprint_parts(session_rows.iter().map(String::as_bytes))
            )
        };
        let mut unique_profiles = BTreeMap::new();
        for profile in &profile_paths {
            unique_profiles
                .entry(normalize(profile))
                .or_insert_with(|| profile.clone());
        }
        let runtime_artifacts = if candidate.pack.artifact_policy.devtools_active_port
            && version_gate.is_some_and(BrowserVersionGate::supported)
            && protection.is_empty()
            && strong_provenance
            && owner_missing
            && ephemeral_profile
            && !shared_profile
            && !standard_profile
            && unique_profiles.len() == 1
        {
            unique_profiles
                .into_values()
                .next()
                .and_then(|profile| {
                    RuntimeArtifactCandidate::devtools_active_port(
                        Path::new(&profile),
                        graph.current_uid(),
                        &session_fingerprint,
                    )
                    .ok()
                })
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        let browser_compatibility = browser_compatibility(
            &browser_roots,
            version_gate,
            unverified_controller_reason(
                has_controller,
                owned_task.is_some(),
                session_owner.is_some(),
                root,
                candidate.pack,
            ),
            control_path_incomplete,
        );

        Some(IncidentReport {
            incident_id: format!("inc-{}", fingerprint_parts([incident_key.as_bytes()])),
            tracking_key: format!("trk-{}", fingerprint_parts([tracking_key_row.as_bytes()])),
            session_fingerprint,
            signature_pack: candidate.pack.id.clone(),
            signature_version: candidate.pack.version.clone(),
            state,
            root: RootSummary {
                pid: root.pid(),
                started_at_unix_micros: root.identity.started_at_unix_micros,
                executable_basename: root.executable_basename(),
                identity_fingerprint,
            },
            member_count: members.len(),
            resident_memory_bytes: members
                .iter()
                .map(|process| process.resident_memory_bytes)
                .sum(),
            member_fingerprint: graph.process_set_fingerprint(&candidate.member_pids),
            roles: role_counts
                .into_iter()
                .map(|(role, count)| ProcessRoleCount { role, count })
                .collect(),
            evidence,
            gates,
            browser_compatibility,
            targets,
            runtime_artifacts,
        })
    }

    fn owned_task_controller(
        &self,
        process: &ProcessRecord,
        pack: &SignaturePack,
    ) -> Option<&unlinger_core::TaskControllerBinding> {
        let cli = process.runtime.playwright_cli.as_ref()?;
        if !pack
            .task_controller_version
            .as_deref()
            .is_some_and(|spec| controller_version_matches(spec, &cli.version))
        {
            return None;
        }
        let task_id = unlinger_core::task_id_from_session(&cli.session_name)?;
        self.context.task_controllers.iter().find(|binding| {
            binding.task_id == task_id && binding.controller.exact_match(&process.identity)
        })
    }

    /// Exact host-declared ownership for an ordinary Playwright CLI session.
    ///
    /// The lease binds one ordinary selector fingerprint to one exact
    /// controller identity and one controller version. Missing, mismatched,
    /// cross-workspace, cross-version or unreadable facts simply do not bind,
    /// so the session stays protected. The task-owned `unlinger-<id>` lane is
    /// never matched here.
    fn bound_session_owner(
        &self,
        process: &ProcessRecord,
        pack: &SignaturePack,
    ) -> Option<&unlinger_core::SessionOwnerBinding> {
        if pack.id != "playwright" || self.context.session_owners.is_empty() {
            return None;
        }
        let cli = process.runtime.playwright_cli.as_ref()?;
        if unlinger_core::task_id_from_session(&cli.session_name).is_some() {
            return None;
        }
        if !pack
            .session_owner_controller_version
            .as_deref()
            .is_some_and(|spec| controller_version_matches(spec, &cli.version))
        {
            return None;
        }
        let selector_fingerprint = cli.selector_fingerprint.as_deref()?;
        self.context.session_owners.iter().find(|binding| {
            binding.selector_fingerprint == selector_fingerprint
                && binding.session_name == cli.session_name
                && binding.controller_version == cli.version
                && binding.controller.exact_match(&process.identity)
        })
    }

    fn task_has_live_work(&self, graph: &ProcessGraph, task_id: &str) -> bool {
        self.session_has_live_work(graph, task_id)
    }

    /// True when any process outside the bound task session still carries the
    /// task selector. The bound controller and its own descendants are the
    /// session under test, not independent work.
    fn session_has_live_work(&self, graph: &ProcessGraph, session_id: &str) -> bool {
        let mut browser_members = BTreeSet::new();
        for binding in &self.context.task_controllers {
            if binding.task_id == session_id
                && graph
                    .get(binding.controller.pid)
                    .is_some_and(|process| binding.controller.exact_match(&process.identity))
            {
                browser_members.extend(graph.descendant_pids(binding.controller.pid));
                browser_members.insert(binding.controller.pid);
            }
        }
        self.any_external_session_work(graph, &browser_members, |process| {
            process
                .runtime
                .task_session_name
                .as_deref()
                .and_then(unlinger_core::task_id_from_session)
                == Some(session_id)
                || ["--session", "-s"].into_iter().any(|flag| {
                    flag_value(process, flag)
                        .as_deref()
                        .and_then(unlinger_core::task_id_from_session)
                        == Some(session_id)
                })
        })
    }

    /// Ordinary sessions do not get an issued selector, so the only
    /// client-intent facts available are an explicit `-s/--session` argument
    /// and the controller's own live named-socket connections.
    fn ordinary_session_has_live_work(
        &self,
        graph: &ProcessGraph,
        binding: &unlinger_core::SessionOwnerBinding,
    ) -> bool {
        let mut browser_members = BTreeSet::new();
        if graph
            .get(binding.controller.pid)
            .is_some_and(|process| binding.controller.exact_match(&process.identity))
        {
            browser_members.extend(graph.descendant_pids(binding.controller.pid));
            browser_members.insert(binding.controller.pid);
        }
        self.any_external_session_work(graph, &browser_members, |process| {
            ["--session", "-s"].into_iter().any(|flag| {
                flag_value(process, flag).as_deref() == Some(binding.session_name.as_str())
            })
        })
    }

    fn any_external_session_work(
        &self,
        graph: &ProcessGraph,
        session_members: &BTreeSet<u32>,
        carries_selector: impl Fn(&ProcessRecord) -> bool,
    ) -> bool {
        graph.processes().any(|process| {
            if session_members.contains(&process.pid()) {
                return false;
            }
            if process.executable_basename() == "chrome_crashpad_handler"
                && args_contain(process, "--monitor-self-annotation=ptype=crashpad-handler")
                && process
                    .runtime
                    .crashpad_bundle
                    .as_ref()
                    .is_some_and(|bundle| {
                        bundle.bundle_id == "com.google.chrome.for.testing"
                            && graph.processes().any(|browser| {
                                session_members.contains(&browser.pid())
                                    && browser.runtime.app_bundle.as_ref() == Some(bundle)
                            })
                    })
            {
                // These helpers detach by design and exit with their browser.
                // This exception only avoids counting them as active work; it
                // never adds them to a cleanup plan or signal target set.
                return false;
            }
            if process.executable_basename() == "chrome-headless-shell"
                && (args_contain(process, "--type=crashpad-handler")
                    || args_contain(process, "--monitor-self-annotation=ptype=crashpad-handler"))
                && process.runtime.app_bundle.as_ref().is_some_and(|bundle| {
                    bundle.bundle_id == "com.google.chrome.for.testing"
                        && graph.processes().any(|browser| {
                            session_members.contains(&browser.pid())
                                && browser.runtime.app_bundle.as_ref() == Some(bundle)
                        })
                })
            {
                return false;
            }
            carries_selector(process)
        })
    }
}

impl IncidentRevalidator for Analyzer {
    fn revalidate(
        &self,
        snapshot: &Snapshot,
        plan: &CleanupPlan,
        phase: RevalidationPhase,
    ) -> Revalidation {
        self.revalidate_with_diagnostic(snapshot, plan, phase).0
    }
}

impl Analyzer {
    #[must_use]
    pub fn revalidate_with_diagnostic(
        &self,
        snapshot: &Snapshot,
        plan: &CleanupPlan,
        phase: RevalidationPhase,
    ) -> (Revalidation, Option<RevalidationDiagnostic>) {
        let diagnostic = revalidation_facts_incomplete(self, snapshot, plan, phase);
        if diagnostic.is_some() {
            return (
                Revalidation {
                    status: RevalidationStatus::Blocked,
                    reason_id: "revalidation.relevant_facts_incomplete".to_owned(),
                },
                diagnostic,
            );
        }
        (
            self.revalidate_complete_snapshot(snapshot, plan, phase),
            None,
        )
    }
}

impl Analyzer {
    fn revalidate_complete_snapshot(
        &self,
        snapshot: &Snapshot,
        plan: &CleanupPlan,
        phase: RevalidationPhase,
    ) -> Revalidation {
        let reports = match self.observe(snapshot) {
            Ok(reports) => reports,
            Err(_) => {
                return Revalidation {
                    status: RevalidationStatus::Blocked,
                    reason_id: "revalidation.classifier_failed".to_owned(),
                };
            }
        };
        let matching = reports
            .iter()
            .filter(|report| report.session_fingerprint == plan.session_fingerprint)
            .collect::<Vec<_>>();

        if phase == RevalidationPhase::RevivalCheck {
            return if matching.is_empty() {
                Revalidation {
                    status: RevalidationStatus::Gone,
                    reason_id: "revalidation.session_absent".to_owned(),
                }
            } else {
                Revalidation {
                    status: RevalidationStatus::Revived,
                    reason_id: "revalidation.session_reappeared".to_owned(),
                }
            };
        }

        let plan_identities = plan
            .targets
            .iter()
            .map(|target| (target.identity.pid, &target.identity))
            .collect::<BTreeMap<_, _>>();
        let current_targets = snapshot
            .processes
            .iter()
            .filter(|process| plan_identities.contains_key(&process.pid()))
            .collect::<Vec<_>>();
        if current_targets.is_empty() {
            return Revalidation {
                status: RevalidationStatus::Gone,
                reason_id: "revalidation.frozen_targets_absent".to_owned(),
            };
        }
        if current_targets.iter().any(|process| {
            plan_identities
                .get(&process.pid())
                .is_none_or(|identity| !identity.exact_match(&process.identity))
        }) {
            return Revalidation {
                status: RevalidationStatus::Blocked,
                reason_id: "revalidation.identity_changed".to_owned(),
            };
        }
        if current_targets.iter().any(|process| {
            process.uid == 0
                || process.uid != snapshot.current_uid
                || !process.has_complete_classification_facts()
                || self.context.self_pid == Some(process.pid())
                || self.context.ancestor_pids.contains(&process.pid())
        }) {
            return Revalidation {
                status: RevalidationStatus::Blocked,
                reason_id: "revalidation.current_target_protected".to_owned(),
            };
        }
        if reports.iter().any(|report| {
            report.session_fingerprint != plan.session_fingerprint
                && report.targets.iter().any(|target| {
                    plan_identities
                        .get(&target.identity.pid)
                        .is_some_and(|identity| identity.exact_match(&target.identity))
                })
        }) {
            return Revalidation {
                status: RevalidationStatus::Blocked,
                reason_id: "revalidation.overlapping_session_changed".to_owned(),
            };
        }
        if matching.iter().any(|report| {
            report.state != IncidentState::Cooling
                || !report.gates.same_user
                || !report.gates.strong_automation_provenance
                || !report.gates.isolated_session
                || !report.gates.no_protection_rule
        }) {
            return Revalidation {
                status: RevalidationStatus::Blocked,
                reason_id: "revalidation.confidence_downgraded".to_owned(),
            };
        }
        if matching.iter().any(|report| {
            report.targets.iter().any(|target| {
                plan_identities
                    .get(&target.identity.pid)
                    .is_none_or(|identity| !identity.exact_match(&target.identity))
            })
        }) {
            return Revalidation {
                status: RevalidationStatus::Blocked,
                reason_id: "revalidation.new_or_changed_member".to_owned(),
            };
        }

        Revalidation {
            status: RevalidationStatus::Eligible,
            reason_id: if matching.is_empty() {
                "revalidation.exact_frozen_subset".to_owned()
            } else {
                "revalidation.incident_still_eligible".to_owned()
            },
        }
    }
}

fn revalidation_facts_incomplete(
    analyzer: &Analyzer,
    snapshot: &Snapshot,
    plan: &CleanupPlan,
    phase: RevalidationPhase,
) -> Option<RevalidationDiagnostic> {
    let diagnostic_phase = match phase {
        RevalidationPhase::BeforeSignal => RevalidationDiagnosticPhase::BeforeSignal,
        RevalidationPhase::RevivalCheck => RevalidationDiagnosticPhase::RevivalCheck,
    };
    let unreadable = snapshot.coverage.unreadable_processes != 0;
    let listed_count_mismatch = snapshot.coverage.listed_processes
        != snapshot
            .coverage
            .inspected_processes
            .saturating_add(snapshot.coverage.unreadable_processes);
    let snapshot_count_mismatch = snapshot.processes.len() != snapshot.coverage.inspected_processes;
    if unreadable || listed_count_mismatch || snapshot_count_mismatch {
        return Some(RevalidationDiagnostic {
            incident_id: plan.incident_id.clone(),
            phase: diagnostic_phase,
            snapshot_observed_at_unix_millis: snapshot.observed_at_unix_millis,
            coverage: snapshot.coverage.clone(),
            cause: RevalidationIncompleteCause::Coverage {
                unreadable,
                listed_count_mismatch,
                snapshot_count_mismatch,
            },
        });
    }
    let Some(pack) = analyzer
        .rules
        .packs()
        .iter()
        .find(|pack| pack.id == plan.signature_pack && pack.version == plan.signature_version)
    else {
        return Some(RevalidationDiagnostic {
            incident_id: plan.incident_id.clone(),
            phase: diagnostic_phase,
            snapshot_observed_at_unix_millis: snapshot.observed_at_unix_millis,
            coverage: snapshot.coverage.clone(),
            cause: RevalidationIncompleteCause::MissingSignaturePack {
                signature_pack: plan.signature_pack.clone(),
                signature_version: plan.signature_version.clone(),
            },
        });
    };
    let target_pids = plan
        .targets
        .iter()
        .map(|target| target.identity.pid)
        .collect::<BTreeSet<_>>();
    let target_process_groups = plan
        .targets
        .iter()
        .map(|target| target.process_group_id)
        .filter(|process_group_id| *process_group_id != 0)
        .collect::<BTreeSet<_>>();
    let target_executables = plan
        .targets
        .iter()
        .filter_map(|target| {
            Some((
                target.identity.executable_device?,
                target.identity.executable_inode?,
            ))
        })
        .collect::<BTreeSet<_>>();

    let related = snapshot.processes.iter().find_map(|process| {
        if process.has_complete_classification_facts() {
            return None;
        }
        let executable_matches = process
            .identity
            .executable_device
            .zip(process.identity.executable_inode)
            .is_some_and(|identity| target_executables.contains(&identity));
        let associations = [
            target_pids
                .contains(&process.pid())
                .then_some(RevalidationAssociation::FrozenTarget),
            (process.process_group_id != 0
                && target_process_groups.contains(&process.process_group_id))
            .then_some(RevalidationAssociation::TargetProcessGroup),
            executable_matches.then_some(RevalidationAssociation::TargetExecutable),
            matches_controller(process, pack).then_some(RevalidationAssociation::Controller),
            is_browser_root(process, pack).then_some(RevalidationAssociation::BrowserRoot),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        if associations.is_empty() {
            return None;
        }
        Some(RevalidationIncompleteCause::RelatedProcess {
            pid: process.pid(),
            identity_fingerprint: fingerprint_process_identity(&process.identity),
            associations,
            missing_fields: missing_classification_fields(process),
        })
    })?;
    Some(RevalidationDiagnostic {
        incident_id: plan.incident_id.clone(),
        phase: diagnostic_phase,
        snapshot_observed_at_unix_millis: snapshot.observed_at_unix_millis,
        coverage: snapshot.coverage.clone(),
        cause: related,
    })
}

fn missing_classification_fields(process: &ProcessRecord) -> Vec<RevalidationMissingField> {
    [
        process
            .executable_path
            .is_none()
            .then_some(RevalidationMissingField::ExecutablePath),
        process
            .arguments
            .is_none()
            .then_some(RevalidationMissingField::Arguments),
        (!process.executable.is_complete())
            .then_some(RevalidationMissingField::ExecutableFileIdentity),
        process
            .identity
            .executable_device
            .is_none()
            .then_some(RevalidationMissingField::MappedExecutableDevice),
        process
            .identity
            .executable_inode
            .is_none()
            .then_some(RevalidationMissingField::MappedExecutableInode),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn select_candidate<'a>(selected: &mut BTreeMap<u32, Candidate<'a>>, candidate: Candidate<'a>) {
    let replace = selected.get(&candidate.root_pid).is_none_or(|existing| {
        candidate.pack_anchor_count > existing.pack_anchor_count
            || (candidate.pack_anchor_count == existing.pack_anchor_count
                && candidate.pack.id < existing.pack.id)
    });
    if replace {
        selected.insert(candidate.root_pid, candidate);
    }
}

fn joined_recorder_pids(
    graph: &ProcessGraph,
    controller_pid: u32,
    browser_root_pids: &[u32],
    pack: &SignaturePack,
) -> Vec<u32> {
    let Some(controller) = graph.get(controller_pid) else {
        return Vec::new();
    };
    if controller.process_group_id == 0
        || !browser_root_pids.iter().any(|pid| {
            graph.get(*pid).is_some_and(|browser| {
                browser.process_group_id != 0
                    && browser.process_group_id == controller.process_group_id
            })
        })
    {
        return Vec::new();
    }
    graph
        .processes()
        .filter(|process| {
            process.parent_pid == controller_pid
                && process.uid == controller.uid
                && process.tty_device.is_none()
                && process.identity.started_at_unix_micros
                    >= controller.identity.started_at_unix_micros
                && process.process_group_id == controller.process_group_id
                && matches_recorder(process, pack)
        })
        .map(ProcessRecord::pid)
        .collect()
}

fn has_plausible_unjoined_recorder(
    graph: &ProcessGraph,
    candidate: &Candidate<'_>,
    browser_roots: &[&ProcessRecord],
) -> bool {
    graph.processes().any(|process| {
        !candidate.member_pids.contains(&process.pid())
            && matches_recorder(process, candidate.pack)
            && process.uid == graph.current_uid()
            && process.tty_device.is_none()
            && browser_roots.iter().any(|browser| {
                process.identity.started_at_unix_micros >= browser.identity.started_at_unix_micros
                    && process.process_group_id != 0
                    && process.process_group_id == browser.process_group_id
            })
    })
}

fn is_controller_runtime_executable(basename: &str) -> bool {
    matches!(
        basename,
        "node"
            | "nodejs"
            | "bun"
            | "deno"
            | "tsx"
            | "npx"
            | "npm"
            | "pnpm"
            | "yarn"
            | "uv"
            | "uvx"
            | "python"
            | "python3"
    ) || basename
        .strip_prefix("python3.")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
}

fn matches_controller(process: &ProcessRecord, pack: &SignaturePack) -> bool {
    let basename = process.executable_basename().to_ascii_lowercase();
    if matches_recorder(process, pack)
        || basename.contains("crashpad")
        || process.arguments.as_ref().is_some_and(|arguments| {
            arguments
                .iter()
                .any(|argument| argument.to_ascii_lowercase().starts_with("--type="))
        })
    {
        return false;
    }
    if contains_any(&basename, &pack.controller_markers) {
        return true;
    }
    if !is_controller_runtime_executable(&basename) {
        return false;
    }
    process.arguments.as_ref().is_some_and(|arguments| {
        arguments
            .iter()
            .filter(|argument| !argument.starts_with('-'))
            .any(|argument| contains_any(argument, &pack.controller_markers))
    })
}

fn matches_recorder(process: &ProcessRecord, pack: &SignaturePack) -> bool {
    let basename = process.executable_basename().to_ascii_lowercase();
    pack.recorder_executable_basenames.contains(&basename)
}

fn is_browser_root(process: &ProcessRecord, pack: &SignaturePack) -> bool {
    let executable = process.executable_basename().to_ascii_lowercase();
    contains_any(&executable, &pack.browser_executable_markers)
        && !process.arguments.as_ref().is_some_and(|arguments| {
            arguments
                .iter()
                .any(|argument| argument.to_ascii_lowercase().starts_with("--type="))
        })
}

fn pack_anchor_count(process: &ProcessRecord, pack: &SignaturePack) -> usize {
    usize::from(process_contains_any(process, &pack.framework_markers))
        + usize::from(
            flag_value(process, "--user-data-dir")
                .is_some_and(|path| contains_any(&path, &pack.ephemeral_profile_markers)),
        )
}

fn process_contains_any(process: &ProcessRecord, markers: &[String]) -> bool {
    let mut parts = vec![process.name.as_str()];
    if let Some(path) = &process.executable_path {
        parts.push(path);
    }
    if let Some(arguments) = &process.arguments {
        parts.extend(arguments.iter().map(String::as_str));
    }
    parts.into_iter().any(|part| contains_any(part, markers))
}

fn args_contain(process: &ProcessRecord, marker: &str) -> bool {
    process.arguments.as_ref().is_some_and(|arguments| {
        arguments.iter().any(|argument| {
            let argument = argument.to_ascii_lowercase();
            let marker = marker.to_ascii_lowercase();
            argument == marker || argument.starts_with(&format!("{marker}="))
        })
    })
}

fn args_contain_any(process: &ProcessRecord, markers: &[&str]) -> bool {
    markers.iter().any(|marker| args_contain(process, marker))
}

fn flag_value(process: &ProcessRecord, flag: &str) -> Option<String> {
    let arguments = process.arguments.as_ref()?;
    let normalized_flag = flag.to_ascii_lowercase();
    for (index, argument) in arguments.iter().enumerate() {
        let normalized = argument.to_ascii_lowercase();
        if normalized == normalized_flag {
            return arguments.get(index + 1).cloned();
        }
        if let Some(value) = normalized.strip_prefix(&format!("{normalized_flag}=")) {
            let offset = argument.len().saturating_sub(value.len());
            return Some(argument[offset..].to_owned());
        }
    }
    None
}

fn contains_any<T: AsRef<str>>(value: &str, markers: &[T]) -> bool {
    let value = normalize(value);
    markers
        .iter()
        .any(|marker| value.contains(&normalize(marker.as_ref())))
}

fn normalize(value: &str) -> String {
    value.to_ascii_lowercase().replace('\\', "/")
}

fn is_ephemeral_path(path: &str) -> bool {
    let path = normalize(path);
    path.starts_with("/tmp/")
        || path.starts_with("/private/tmp/")
        || path.starts_with("/var/folders/")
        || path.contains("playwright_chromiumdev_profile")
        || path.contains("puppeteer_dev_chrome_profile")
}

fn process_role(process: &ProcessRecord, candidate: &Candidate<'_>) -> ProcessRole {
    if candidate.controller_pid == Some(process.pid()) {
        return ProcessRole::Controller;
    }
    if candidate.browser_root_pids.contains(&process.pid()) {
        return ProcessRole::BrowserRoot;
    }
    let basename = process.executable_basename().to_ascii_lowercase();
    if basename.contains("crashpad") || basename.contains("crash handler") {
        return ProcessRole::CrashHandler;
    }
    if matches_recorder(process, candidate.pack) {
        return ProcessRole::Recorder;
    }
    if let Some(arguments) = &process.arguments {
        for argument in arguments {
            let argument = argument.to_ascii_lowercase();
            if let Some(kind) = argument.strip_prefix("--type=") {
                return match kind {
                    "renderer" => ProcessRole::Renderer,
                    "gpu-process" => ProcessRole::Gpu,
                    "utility" => ProcessRole::Utility,
                    _ => ProcessRole::BrowserHelper,
                };
            }
        }
    }
    ProcessRole::IncidentMember
}

fn item(id: &str, family: EvidenceFamily, source_pid: Option<u32>) -> EvidenceItem {
    EvidenceItem {
        id: id.to_owned(),
        family,
        source_pid,
    }
}

fn sort_evidence(evidence: &mut Vec<EvidenceItem>) {
    evidence.sort_by(|left, right| {
        (left.family, left.id.as_str(), left.source_pid).cmp(&(
            right.family,
            right.id.as_str(),
            right.source_pid,
        ))
    });
    evidence.dedup_by(|left, right| {
        left.family == right.family && left.id == right.id && left.source_pid == right.source_pid
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use unlinger_core::{
        AppBundleVersion, ExecutableIdentity, ProcessIdentity, ProcessRuntimeFacts, ProcessStatus,
        SnapshotCoverage,
    };

    #[derive(Debug, Deserialize)]
    struct Corpus {
        schema_version: u32,
        cases: Vec<FixtureCase>,
    }

    #[derive(Debug, Deserialize)]
    struct FixtureCase {
        name: String,
        expected_state: IncidentState,
        expected_pack: Option<String>,
        second_observation: bool,
        processes: Vec<FixtureProcess>,
        #[serde(default)]
        second_processes: Vec<FixtureProcess>,
    }

    #[derive(Clone, Debug, Deserialize)]
    struct FixtureProcess {
        pid: u32,
        ppid: u32,
        pgid: u32,
        start: u64,
        name: String,
        exe: String,
        args: Vec<String>,
        #[serde(default = "default_uid")]
        uid: u32,
        #[serde(default)]
        tty_device: Option<u32>,
        #[serde(default)]
        app_bundle: Option<FixtureAppBundle>,
    }

    #[derive(Clone, Debug, Deserialize)]
    struct FixtureAppBundle {
        bundle_id: String,
        short_version: String,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SupportMatrix {
        schema_version: u32,
        platform: SupportPlatform,
        recognized_families: Vec<SupportedFamily>,
        artifacts: Vec<SupportedArtifact>,
        storage_residue: Vec<SupportedStorageResidue>,
        protocol: ProtocolSupport,
        acceptance: AcceptanceSupport,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SupportPlatform {
        source_target: SourceTarget,
        architectures: Vec<ArchitectureSupport>,
        universal_binary_verified: bool,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SourceTarget {
        os: String,
        minimum_major: u32,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ArchitectureSupport {
        id: String,
        source_verified: bool,
        controlled_field_verified: bool,
        release_verified: bool,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SupportedFamily {
        id: String,
        deterministic_classification: bool,
        automatic_process_eligibility: ProcessEligibility,
        always_protected: Vec<String>,
        synthetic_verified: bool,
        controlled_field_verified: bool,
        ambient_field_verified: bool,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct VersionRangeEligibility {
        minimum_inclusive: String,
        maximum_inclusive: String,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ProcessEligibility {
        bundle_id: String,
        version_range: VersionRangeEligibility,
        controller_present: bool,
        #[serde(default)]
        task_controller_version: Option<String>,
        #[serde(default)]
        session_owner_controller_version: Option<String>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SupportedArtifact {
        kind: String,
        automatic_eligibility: String,
        current_rule_enabled: bool,
        synthetic_verified: bool,
        controlled_field_verified: bool,
        ambient_field_verified: bool,
        known_residuals: Vec<String>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ProtocolSupport {
        source_app_schema: u32,
        source_operator_schema: u32,
        server_accepts: Vec<u32>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SupportedStorageResidue {
        kind: String,
        observation: String,
        automatic_eligibility: String,
        size_semantics: String,
        reference_check: String,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct AcceptanceSupport {
        private_enforcement_candidate_verified: bool,
        ambient_enforcement_accepted: bool,
        multi_day_dogfood_accepted: bool,
        public_release: bool,
    }

    fn default_uid() -> u32 {
        501
    }

    fn exact_cft_bundle() -> FixtureAppBundle {
        FixtureAppBundle {
            bundle_id: "com.google.chrome.for.testing".to_owned(),
            short_version: "151.0.7922.34".to_owned(),
        }
    }

    fn snapshot(processes: &[FixtureProcess], observed_at: u64) -> Snapshot {
        let records = processes
            .iter()
            .map(|process| ProcessRecord {
                identity: ProcessIdentity {
                    pid: process.pid,
                    started_at_unix_micros: process.start,
                    executable_device: Some(1),
                    executable_inode: Some(u64::from(process.pid) + process.start),
                },
                parent_pid: process.ppid,
                process_group_id: process.pgid,
                uid: process.uid,
                tty_device: process.tty_device,
                name: process.name.clone(),
                executable_path: Some(process.exe.clone()),
                executable: ExecutableIdentity {
                    device: Some(1),
                    inode: Some(u64::from(process.pid) + process.start),
                    size: Some(1),
                    modified_unix_nanos: Some(1),
                },
                arguments: Some(process.args.clone()),
                resident_memory_bytes: 1024,
                status: ProcessStatus::Sleeping,
                runtime: ProcessRuntimeFacts {
                    descriptor_facts_complete: true,
                    debug_transport_facts_complete: true,
                    app_bundle: process.app_bundle.as_ref().map(|bundle| AppBundleVersion {
                        bundle_id: bundle.bundle_id.clone(),
                        short_version: bundle.short_version.clone(),
                    }),
                    ..ProcessRuntimeFacts::default()
                },
            })
            .collect::<Vec<_>>();
        Snapshot {
            observed_at_unix_millis: observed_at,
            current_uid: 501,
            coverage: SnapshotCoverage {
                listed_processes: records.len(),
                inspected_processes: records.len(),
                ..SnapshotCoverage::default()
            },
            processes: records,
        }
    }

    fn analyzer() -> Analyzer {
        Analyzer::new(
            RuleSet::embedded().expect("embedded rules"),
            AnalyzerContext::default(),
        )
    }

    fn corpus_case(name: &str) -> FixtureCase {
        let corpus: Corpus =
            serde_json::from_str(include_str!("../../../fixtures/macos/phase0-corpus.json"))
                .expect("valid corpus");
        corpus
            .cases
            .into_iter()
            .find(|case| case.name == name)
            .unwrap_or_else(|| panic!("missing fixture case {name:?}"))
    }

    fn fixture_process(
        pid: u32,
        ppid: u32,
        pgid: u32,
        start: u64,
        name: &str,
        executable: &str,
        arguments: &[&str],
    ) -> FixtureProcess {
        FixtureProcess {
            pid,
            ppid,
            pgid,
            start,
            name: name.to_owned(),
            exe: executable.to_owned(),
            args: arguments.iter().map(|value| (*value).to_owned()).collect(),
            uid: 501,
            tty_device: None,
            app_bundle: None,
        }
    }

    fn playwright_controller(pid: u32, ppid: u32, pgid: u32) -> FixtureProcess {
        fixture_process(
            pid,
            ppid,
            pgid,
            1_000_000,
            "node",
            "/synthetic/bin/node",
            &[
                "node",
                "/synthetic/node_modules/playwright/cli.js",
                "run-server",
            ],
        )
    }

    fn cft_browser(pid: u32, ppid: u32, pgid: u32, profile: &str) -> FixtureProcess {
        let mut process = fixture_process(
            pid,
            ppid,
            pgid,
            1_100_000,
            "Google Chrome for Testing",
            "/synthetic/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
            &[
                "Google Chrome for Testing",
                "--headless=new",
                "--remote-debugging-pipe",
                profile,
            ],
        );
        process.app_bundle = Some(exact_cft_bundle());
        process
    }

    /// An ordinary (host-named) Playwright CLI daemon with its exact transient
    /// CLI facts, as the macOS backend would report them.
    fn ordinary_cli_session(
        snapshot: &mut Snapshot,
        session: &str,
        registry_namespace: &str,
        version: &str,
    ) {
        for process in snapshot.processes.iter_mut() {
            process.runtime.task_session_facts_complete = true;
        }
        snapshot.processes[0].runtime.playwright_cli = Some(unlinger_core::PlaywrightCliRuntime {
            session_name: session.to_owned(),
            version: version.to_owned(),
            persistent: false,
            attached: false,
            selector_fingerprint: Some(unlinger_core::ordinary_selector_fingerprint(
                registry_namespace,
                session,
            )),
        });
    }

    fn ffmpeg(pid: u32, ppid: u32, pgid: u32) -> FixtureProcess {
        fixture_process(
            pid,
            ppid,
            pgid,
            1_200_000,
            "ffmpeg",
            "/opt/local/bin/ffmpeg",
            &["ffmpeg", "-f", "avfoundation"],
        )
    }

    #[test]
    fn embedded_packs_are_valid_and_unique() {
        let rules = RuleSet::embedded().expect("embedded packs are valid");
        assert_eq!(rules.packs().len(), 3);
        assert_eq!(
            rules
                .packs()
                .iter()
                .map(|pack| pack.id.as_str())
                .collect::<Vec<_>>(),
            vec!["agent-browser", "playwright", "puppeteer"]
        );
        assert!(rules.packs().iter().all(|pack| {
            pack.schema_version == 2
                && pack.version
                    == if pack.id == "playwright" {
                        "0.7.0"
                    } else {
                        "0.5.0"
                    }
                && pack.graceful_strategy == GracefulStrategy::OsTermOnly
                && pack.recorder_executable_basenames == ["ffmpeg"]
                && matches!(pack.version_policy, VersionPolicy::BoundedRange { .. })
        }));
        assert!(
            rules
                .packs()
                .iter()
                .all(|pack| !pack.artifact_policy.devtools_active_port)
        );
    }

    #[test]
    fn machine_readable_support_matrix_matches_embedded_authority() {
        let matrix: SupportMatrix =
            serde_json::from_str(include_str!("../../../docs/support-matrix.v1.json"))
                .expect("support matrix must decode strictly");
        let rules = RuleSet::embedded().expect("embedded rules");

        assert_eq!(matrix.schema_version, 1);
        assert_eq!(matrix.platform.source_target.os, "macos");
        assert_eq!(matrix.platform.source_target.minimum_major, 14);
        assert!(!matrix.platform.universal_binary_verified);
        assert_eq!(matrix.platform.architectures.len(), 2);
        let arm64 = matrix
            .platform
            .architectures
            .iter()
            .find(|architecture| architecture.id == "arm64")
            .expect("arm64 support row");
        assert!(arm64.source_verified);
        assert!(arm64.controlled_field_verified);
        assert!(!arm64.release_verified);
        let x86_64 = matrix
            .platform
            .architectures
            .iter()
            .find(|architecture| architecture.id == "x86_64")
            .expect("x86_64 support row");
        assert!(!x86_64.source_verified);
        assert!(!x86_64.controlled_field_verified);
        assert!(!x86_64.release_verified);

        let matrix_ids = matrix
            .recognized_families
            .iter()
            .map(|family| family.id.as_str())
            .collect::<Vec<_>>();
        let pack_ids = rules
            .packs()
            .iter()
            .map(|pack| pack.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(matrix_ids, pack_ids);
        for (family, pack) in matrix.recognized_families.iter().zip(rules.packs()) {
            assert!(family.deterministic_classification);
            assert!(family.synthetic_verified);
            assert!(!family.ambient_field_verified);
            assert_eq!(
                family.automatic_process_eligibility.controller_present,
                pack.task_controller_version.is_some()
            );
            assert_eq!(
                family.automatic_process_eligibility.task_controller_version,
                pack.task_controller_version
            );
            assert_eq!(
                family
                    .automatic_process_eligibility
                    .session_owner_controller_version,
                pack.session_owner_controller_version
            );
            assert!(family.always_protected.iter().any(|shape| shape
                == if pack.task_controller_version.is_some() {
                    "unregistered_or_unverified_controller"
                } else {
                    "controller_bearing"
                }));
            let VersionPolicy::BoundedRange {
                bundle_id,
                minimum_inclusive,
                maximum_inclusive,
            } = &pack.version_policy
            else {
                panic!("{} must retain bounded range version admission", pack.id);
            };
            assert_eq!(family.automatic_process_eligibility.bundle_id, *bundle_id);
            assert_eq!(
                family
                    .automatic_process_eligibility
                    .version_range
                    .minimum_inclusive,
                *minimum_inclusive
            );
            assert_eq!(
                family
                    .automatic_process_eligibility
                    .version_range
                    .maximum_inclusive,
                *maximum_inclusive
            );
            assert_eq!(family.controlled_field_verified, family.id == "playwright");
        }

        assert_eq!(matrix.artifacts.len(), 1);
        let artifact = &matrix.artifacts[0];
        assert_eq!(artifact.kind, "devtools_active_port");
        assert_eq!(
            artifact.automatic_eligibility,
            "disabled_in_current_process_only_policy"
        );
        assert!(!artifact.current_rule_enabled);
        assert!(artifact.synthetic_verified);
        assert!(artifact.controlled_field_verified);
        assert!(!artifact.ambient_field_verified);
        assert_eq!(artifact.known_residuals.len(), 2);

        assert_eq!(matrix.storage_residue.len(), 1);
        let residue = &matrix.storage_residue[0];
        assert_eq!(residue.kind, "chrome_code_sign_clone");
        assert_eq!(residue.observation, "exact_current_user_clone_root");
        assert_eq!(
            residue.automatic_eligibility,
            "enforce_only_after_two_observations_and_complete_process_reference_proof"
        );
        assert_eq!(residue.size_semantics, "logical_bytes_not_physical_reclaim");
        assert_eq!(
            residue.reference_check,
            "per_candidate_executable_or_absolute_argv_path_and_cleanup_helper_suffix; verified_unlinked_unrelated_processes_with_intact_argv_are_permitted; global_incomplete_or_ambiguous_proof_blocks_all"
        );

        assert_eq!(matrix.protocol.source_app_schema, 5);
        assert_eq!(matrix.protocol.source_operator_schema, 1);
        assert_eq!(matrix.protocol.server_accepts, [1, 5]);
        assert!(matrix.acceptance.private_enforcement_candidate_verified);
        assert!(!matrix.acceptance.ambient_enforcement_accepted);
        assert!(!matrix.acceptance.multi_day_dogfood_accepted);
        assert!(!matrix.acceptance.public_release);
    }

    #[test]
    fn structured_version_policy_validates_exact_and_numeric_ranges() {
        let mut pack = RuleSet::embedded().expect("embedded packs").packs()[0].clone();
        assert_eq!(pack.schema_version, 2);
        assert!(matches!(
            pack.version_policy,
            VersionPolicy::BoundedRange { .. }
        ));

        pack.version_policy = VersionPolicy::BoundedRange {
            bundle_id: "com.google.chrome.for.testing".to_owned(),
            minimum_inclusive: "151.0.9.0".to_owned(),
            maximum_inclusive: "151.0.10.0".to_owned(),
        };
        pack.validate().expect("numeric ascending range");

        pack.version_policy = VersionPolicy::BoundedRange {
            bundle_id: "com.google.chrome.for.testing".to_owned(),
            minimum_inclusive: "151.0.10.0".to_owned(),
            maximum_inclusive: "151.0.9.0".to_owned(),
        };
        assert!(matches!(pack.validate(), Err(RuleError::InvalidPack(_))));

        pack.version_policy = VersionPolicy::ExactAllowlist {
            bundle_id: "com.google.chrome.for.testing".to_owned(),
            versions: vec!["151.0.7922.34".to_owned(), "151.0.7922.34".to_owned()],
        };
        assert!(matches!(pack.validate(), Err(RuleError::InvalidPack(_))));

        pack.version_policy = VersionPolicy::ExactAllowlist {
            bundle_id: "com.google.chrome.for.testing".to_owned(),
            versions: Vec::new(),
        };
        assert!(matches!(pack.validate(), Err(RuleError::InvalidPack(_))));

        pack.schema_version = 1;
        assert!(matches!(pack.validate(), Err(RuleError::InvalidPack(_))));

        let mut range_browser = cft_browser(
            99,
            1,
            99,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-range",
        );
        range_browser
            .app_bundle
            .as_mut()
            .expect("bundle fact")
            .short_version = "151.0.10.0".to_owned();
        let range_snapshot = snapshot(&[range_browser], 120_000);
        let policy = VersionPolicy::BoundedRange {
            bundle_id: "com.google.chrome.for.testing".to_owned(),
            minimum_inclusive: "151.0.9.0".to_owned(),
            maximum_inclusive: "151.0.10.0".to_owned(),
        };
        assert_eq!(
            evaluate_browser_versions(&[&range_snapshot.processes[0]], &policy),
            BrowserVersionGate::RangeSupported
        );
    }

    #[test]
    fn bounded_browser_version_range_admits_in_range_and_protects_out_of_range() {
        let case = corpus_case("abandoned Playwright browser without controller");
        let analyzer = analyzer();
        let exact = snapshot(&case.processes, 120_000);
        for supported_version in [
            "143.0.7499.4",
            "151.0.7922.34",
            "152.0.7977.42",
            "153.0.8010.12",
            "180.0.0.0",
        ] {
            let mut candidate = exact.clone();
            candidate
                .processes
                .iter_mut()
                .find(|process| process.pid() == 300)
                .expect("browser root")
                .runtime
                .app_bundle
                .as_mut()
                .expect("bundle fact")
                .short_version = supported_version.to_owned();
            let report = analyzer
                .observe(&candidate)
                .expect("observe supported version")
                .into_iter()
                .find(|report| report.signature_pack == "playwright")
                .expect("Playwright report");
            assert_eq!(report.state, IncidentState::Cooling, "{supported_version}");
            assert_eq!(
                report.browser_compatibility.decision,
                BrowserCompatibilityDecision::Automatic,
                "{supported_version}"
            );
            assert!(
                report.evidence.iter().any(|item| {
                    item.id == "version.browser_bounded_range"
                        && item.family == EvidenceFamily::AutomationProvenance
                }),
                "{supported_version}"
            );
        }

        for (label, mutation, expected_evidence) in [
            ("missing", None, "protection.browser_version_missing"),
            (
                "unknown-product",
                Some(AppBundleVersion {
                    bundle_id: "org.chromium.Chromium".to_owned(),
                    short_version: "151.0.7922.34".to_owned(),
                }),
                "protection.browser_product_unsupported",
            ),
            (
                "below-range",
                Some(AppBundleVersion {
                    bundle_id: "com.google.chrome.for.testing".to_owned(),
                    short_version: "142.0.9999.99".to_owned(),
                }),
                "protection.browser_version_unsupported",
            ),
            (
                "above-range",
                Some(AppBundleVersion {
                    bundle_id: "com.google.chrome.for.testing".to_owned(),
                    short_version: "180.0.0.1".to_owned(),
                }),
                "protection.browser_version_unsupported",
            ),
        ] {
            let mut changed = exact.clone();
            changed
                .processes
                .iter_mut()
                .find(|process| process.pid() == 300)
                .unwrap_or_else(|| panic!("{label} root"))
                .runtime
                .app_bundle = mutation;
            let report = analyzer
                .observe(&changed)
                .unwrap_or_else(|error| panic!("{label} observation failed: {error}"))
                .into_iter()
                .find(|report| report.signature_pack == "playwright")
                .unwrap_or_else(|| panic!("{label} missing report"));
            assert_eq!(report.state, IncidentState::Protected, "{label}");
            assert!(
                report
                    .evidence
                    .iter()
                    .any(|item| item.id == expected_evidence),
                "{label}: {:?}",
                report.evidence
            );
            assert!(report.runtime_artifacts.is_empty(), "{label}");
        }
    }

    #[test]
    fn browser_compatibility_and_support_catalog_are_rule_owned() {
        let case = corpus_case("abandoned Playwright browser without controller");
        let analyzer = analyzer();
        let exact = analyzer
            .observe(&snapshot(&case.processes, 120_000))
            .expect("observe exact version")
            .into_iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("Playwright report");
        assert_eq!(
            exact.browser_compatibility,
            BrowserCompatibility {
                product: BrowserProduct::ChromeForTesting,
                observed_version: Some("151.0.7922.34".to_owned()),
                decision: BrowserCompatibilityDecision::Automatic,
                reason_id: None,
            }
        );

        let catalog = RuleSet::embedded()
            .expect("embedded rules")
            .browser_support_catalog();
        assert!(catalog.support_revision.starts_with("rules:"));
        assert_eq!(catalog.families.len(), 3);
        let playwright = catalog
            .families
            .iter()
            .find(|family| family.family == "playwright")
            .expect("Playwright support");
        assert_eq!(playwright.product, BrowserProduct::ChromeForTesting);
        assert_eq!(
            playwright.admitted_versions,
            vec!["143.0.0.0..=180.0.0.0".to_owned()]
        );
        assert_eq!(
            playwright.automatic_action_level,
            BrowserAutomaticActionLevel::Automatic
        );
    }

    #[test]
    fn observational_policy_is_report_only_and_a_version_change_blocks_revalidation() {
        let case = corpus_case("abandoned Playwright browser without controller");
        let exact_snapshot = snapshot(&case.processes, 120_000);
        let exact_analyzer = analyzer();
        let first = exact_analyzer
            .observe(&exact_snapshot)
            .expect("first exact observation");
        let second_snapshot = snapshot(&case.processes, 135_000);
        let second = exact_analyzer
            .observe(&second_snapshot)
            .expect("second exact observation");
        let confirmed_keys = second
            .iter()
            .map(|report| report.tracking_key.clone())
            .collect::<BTreeSet<_>>();
        let confirmed = exact_analyzer.reconcile_with_abandonment(&first, &second, &confirmed_keys);
        let report = confirmed
            .iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("confirmed Playwright report");
        assert_eq!(report.state, IncidentState::Confirmed);
        let plan = CleanupPlan::from_confirmed(report).expect("confirmed plan");

        let mut incomplete_revival = second_snapshot.clone();
        incomplete_revival
            .processes
            .iter_mut()
            .find(|process| process.pid() == 300)
            .expect("browser root")
            .arguments = None;
        incomplete_revival.coverage.arguments_unavailable = 1;
        assert_eq!(
            exact_analyzer.revalidate(&incomplete_revival, &plan, RevalidationPhase::RevivalCheck,),
            Revalidation {
                status: RevalidationStatus::Blocked,
                reason_id: "revalidation.relevant_facts_incomplete".to_owned(),
            }
        );

        let unrelated_process = fixture_process(
            990,
            1,
            990,
            1_300_000,
            "unrelated-helper",
            "/synthetic/bin/unrelated-helper",
            &["unrelated-helper"],
        );
        let mut unrelated_incomplete = snapshot(&[unrelated_process], 136_000);
        let unrelated = &mut unrelated_incomplete.processes[0];
        unrelated.arguments = None;
        unrelated.executable.device = None;
        unrelated.executable.inode = None;
        unrelated.identity.executable_device = None;
        unrelated.identity.executable_inode = None;
        unrelated_incomplete.coverage.arguments_unavailable = 1;
        unrelated_incomplete
            .coverage
            .executable_identity_unavailable = 1;
        assert_eq!(
            exact_analyzer.revalidate(
                &unrelated_incomplete,
                &plan,
                RevalidationPhase::RevivalCheck,
            ),
            Revalidation {
                status: RevalidationStatus::Gone,
                reason_id: "revalidation.session_absent".to_owned(),
            }
        );

        let mut overlapping_changed_session = second_snapshot.clone();
        let changed_profile = overlapping_changed_session
            .processes
            .iter_mut()
            .find(|process| process.pid() == 300)
            .expect("browser root")
            .arguments
            .as_mut()
            .expect("browser arguments")
            .iter_mut()
            .find(|argument| argument.starts_with("--user-data-dir="))
            .expect("profile argument");
        *changed_profile =
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-overlap-changed"
                .to_owned();
        let overlapping_report = exact_analyzer
            .observe(&overlapping_changed_session)
            .expect("observe changed overlapping session")
            .into_iter()
            .find(|report| {
                report.targets.iter().any(|target| {
                    target.identity.pid == plan.root_identity.pid
                        && target.identity.exact_match(&plan.root_identity)
                })
            })
            .expect("overlapping current report");
        assert_ne!(
            overlapping_report.session_fingerprint,
            plan.session_fingerprint
        );
        assert_eq!(
            exact_analyzer.revalidate(
                &overlapping_changed_session,
                &plan,
                RevalidationPhase::BeforeSignal,
            ),
            Revalidation {
                status: RevalidationStatus::Blocked,
                reason_id: "revalidation.overlapping_session_changed".to_owned(),
            }
        );

        let mut changed = second_snapshot;
        changed
            .processes
            .iter_mut()
            .find(|process| process.pid() == 300)
            .expect("browser root")
            .runtime
            .app_bundle
            .as_mut()
            .expect("bundle fact")
            .short_version = "180.0.0.1".to_owned();
        assert_eq!(
            exact_analyzer.revalidate(&changed, &plan, RevalidationPhase::BeforeSignal),
            Revalidation {
                status: RevalidationStatus::Blocked,
                reason_id: "revalidation.confidence_downgraded".to_owned(),
            }
        );

        let mut observational_pack = RuleSet::embedded()
            .expect("embedded rules")
            .packs()
            .iter()
            .find(|pack| pack.id == "playwright")
            .expect("Playwright pack")
            .clone();
        observational_pack.version_policy = VersionPolicy::Observational;
        let observational = Analyzer::new(
            RuleSet {
                packs: vec![observational_pack],
            },
            AnalyzerContext::default(),
        );
        let report = observational
            .observe(&exact_snapshot)
            .expect("observe observational pack")
            .into_iter()
            .next()
            .expect("observational report");
        assert_eq!(report.state, IncidentState::Protected);
        assert!(
            report
                .evidence
                .iter()
                .any(|item| { item.id == "protection.version_observational_only" })
        );
    }

    #[test]
    fn revalidation_diagnostic_distinguishes_incomplete_coverage_and_related_processes() {
        let case = corpus_case("abandoned Playwright browser without controller");
        let exact_snapshot = snapshot(&case.processes, 120_000);
        let analyzer = analyzer();
        let first = analyzer
            .observe(&exact_snapshot)
            .expect("first exact observation");
        let second_snapshot = snapshot(&case.processes, 135_000);
        let second = analyzer
            .observe(&second_snapshot)
            .expect("second exact observation");
        let confirmed_keys = second
            .iter()
            .map(|report| report.tracking_key.clone())
            .collect::<BTreeSet<_>>();
        let report = analyzer
            .reconcile_with_abandonment(&first, &second, &confirmed_keys)
            .into_iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("confirmed Playwright report");
        let plan = CleanupPlan::from_confirmed(&report).expect("confirmed plan");

        let complete = analyzer.revalidate_with_diagnostic(
            &second_snapshot,
            &plan,
            RevalidationPhase::BeforeSignal,
        );
        assert_eq!(complete.0.reason_id, "revalidation.incident_still_eligible");
        assert_eq!(complete.1, None);

        let mut coverage = second_snapshot.clone();
        coverage.coverage.unreadable_processes = 1;
        let (validation, diagnostic) =
            analyzer.revalidate_with_diagnostic(&coverage, &plan, RevalidationPhase::BeforeSignal);
        assert_eq!(
            validation.reason_id,
            "revalidation.relevant_facts_incomplete"
        );
        let diagnostic = diagnostic.expect("coverage diagnostic");
        assert_eq!(diagnostic.incident_id, plan.incident_id);
        assert_eq!(diagnostic.coverage, coverage.coverage);
        assert_eq!(
            diagnostic.cause,
            RevalidationIncompleteCause::Coverage {
                unreadable: true,
                listed_count_mismatch: true,
                snapshot_count_mismatch: false,
            }
        );

        let mut listed = second_snapshot.clone();
        listed.coverage.listed_processes += 1;
        let (_, diagnostic) =
            analyzer.revalidate_with_diagnostic(&listed, &plan, RevalidationPhase::BeforeSignal);
        assert!(matches!(
            diagnostic.expect("listed coverage diagnostic").cause,
            RevalidationIncompleteCause::Coverage {
                unreadable: false,
                listed_count_mismatch: true,
                snapshot_count_mismatch: false,
            }
        ));

        let mut snapshot_count = second_snapshot.clone();
        snapshot_count.coverage.inspected_processes += 1;
        let (_, diagnostic) = analyzer.revalidate_with_diagnostic(
            &snapshot_count,
            &plan,
            RevalidationPhase::BeforeSignal,
        );
        assert!(matches!(
            diagnostic.expect("snapshot count diagnostic").cause,
            RevalidationIncompleteCause::Coverage {
                unreadable: false,
                listed_count_mismatch: true,
                snapshot_count_mismatch: true,
            }
        ));

        let mut related = second_snapshot.clone();
        let root = related
            .processes
            .iter_mut()
            .find(|process| process.pid() == plan.root_identity.pid)
            .expect("plan root");
        root.arguments = None;
        related.coverage.arguments_unavailable = 1;
        let (validation, diagnostic) =
            analyzer.revalidate_with_diagnostic(&related, &plan, RevalidationPhase::RevivalCheck);
        assert_eq!(
            validation.reason_id,
            "revalidation.relevant_facts_incomplete"
        );
        let diagnostic = diagnostic.expect("related-process diagnostic");
        assert!(matches!(
            diagnostic.cause,
            RevalidationIncompleteCause::RelatedProcess {
                pid,
                ref associations,
                ref missing_fields,
                ..
            } if pid == plan.root_identity.pid
                && associations.contains(&RevalidationAssociation::FrozenTarget)
                && missing_fields.contains(&RevalidationMissingField::Arguments)
        ));

        let diagnostic = RevalidationDiagnostic {
            incident_id: plan.incident_id.clone(),
            phase: RevalidationDiagnosticPhase::BeforeSignal,
            snapshot_observed_at_unix_millis: 42,
            coverage: SnapshotCoverage::default(),
            cause: RevalidationIncompleteCause::RelatedProcess {
                pid: plan.root_identity.pid,
                identity_fingerprint: "0123456789abcdef".to_owned(),
                associations: vec![RevalidationAssociation::FrozenTarget],
                missing_fields: vec![RevalidationMissingField::Arguments],
            },
        };
        let json = serde_json::to_string(&diagnostic).expect("path-free diagnostic JSON");
        assert!(!json.contains("/private/"));
        assert!(!json.contains("--user-data-dir"));
    }

    #[test]
    fn minimum_candidate_age_is_a_hard_non_evidentiary_gate() {
        let case = corpus_case("abandoned Playwright browser without controller");
        let analyzer = analyzer();

        let too_young = analyzer
            .observe(&snapshot(&case.processes, 62_999))
            .expect("young observation")
            .into_iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("young report");
        assert_eq!(too_young.state, IncidentState::Protected);
        assert!(too_young.evidence.iter().any(|item| {
            item.id == "protection.minimum_candidate_age_not_met"
                && item.family == EvidenceFamily::Protection
        }));

        let old_enough = analyzer
            .observe(&snapshot(&case.processes, 63_000))
            .expect("boundary observation")
            .into_iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("boundary report");
        assert_eq!(old_enough.state, IncidentState::Cooling);
        assert!(!old_enough.evidence.iter().any(|item| {
            item.id.contains("candidate_age") || item.id.contains("minimum_candidate_age")
        }));

        let mut unknown_processes = case.processes.clone();
        unknown_processes[0].start = 0;
        let unknown = analyzer
            .observe(&snapshot(&unknown_processes, 120_000))
            .expect("unknown-age observation")
            .into_iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("unknown-age report");
        assert_eq!(unknown.state, IncidentState::Protected);
        assert!(
            unknown
                .evidence
                .iter()
                .any(|item| item.id == "protection.candidate_age_unknown")
        );

        unknown_processes[0].start = 121_000_000;
        let underflow = analyzer
            .observe(&snapshot(&unknown_processes, 120_000))
            .expect("underflow observation")
            .into_iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("underflow report");
        assert!(
            underflow
                .evidence
                .iter()
                .any(|item| item.id == "protection.candidate_age_unknown")
        );
    }

    #[test]
    fn controller_and_recorder_sessionization_is_bounded_and_fail_closed() {
        let controller = playwright_controller(800, 1, 800);
        let browser = cft_browser(
            801,
            800,
            800,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-recorder",
        );
        let joined = ffmpeg(802, 800, 800);
        let different_pgid = ffmpeg(803, 800, 803);
        let host = fixture_process(
            90,
            1,
            90,
            500_000,
            "Codex",
            "/Applications/Codex",
            &["Codex"],
        );
        let host_child = ffmpeg(804, 90, 800);
        let mut manual = ffmpeg(805, 800, 800);
        manual.tty_device = Some(1);
        let analyzer = analyzer();
        let reports = analyzer
            .observe(&snapshot(
                &[
                    host,
                    controller,
                    browser,
                    joined,
                    different_pgid,
                    host_child,
                    manual,
                ],
                120_000,
            ))
            .expect("observe recorder topology");
        let report = reports
            .iter()
            .find(|report| report.signature_pack == "playwright" && report.root.pid == 800)
            .expect("Playwright controller report");

        assert_eq!(report.state, IncidentState::Protected);
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "abandonment.controller_reparented")
        );
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "protection.controller_version_unverified")
        );
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "protection.unjoined_recorder_residue")
        );
        assert_eq!(
            report
                .roles
                .iter()
                .find(|role| role.role == ProcessRole::Recorder)
                .map(|role| role.count),
            Some(1)
        );
        let target_pids = report
            .targets
            .iter()
            .map(|target| target.identity.pid)
            .collect::<BTreeSet<_>>();
        assert!(target_pids.contains(&802));
        assert!(!target_pids.contains(&803));
        assert!(!target_pids.contains(&804));
        assert!(!target_pids.contains(&805));
    }

    #[test]
    fn controller_only_is_visible_but_version_protected_and_never_confirms() {
        let controller = playwright_controller(900, 1, 900);
        let analyzer = analyzer();
        let first = analyzer
            .observe(&snapshot(std::slice::from_ref(&controller), 120_000))
            .expect("controller-only first observation");
        let report = first
            .iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("controller-only report");
        assert_eq!(report.state, IncidentState::Protected);
        assert_eq!(report.member_count, 1);
        assert_eq!(report.targets[0].role, ProcessRole::Controller);
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "ambiguity.browser_root_missing")
        );
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "abandonment.controller_reparented")
        );
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "protection.controller_version_unverified")
        );
        assert!(
            !report
                .evidence
                .iter()
                .any(|item| item.id == "provenance.headless_mode")
        );

        let second = analyzer
            .observe(&snapshot(std::slice::from_ref(&controller), 135_000))
            .expect("controller-only second observation");
        let keys = second
            .iter()
            .map(|report| report.tracking_key.clone())
            .collect::<BTreeSet<_>>();
        assert!(
            analyzer
                .reconcile_with_abandonment(&first, &second, &keys)
                .iter()
                .all(|report| report.state != IncidentState::Confirmed)
        );
    }

    #[test]
    fn a_released_owned_cli_session_can_cool_without_weakening_other_protections() {
        let id = "0123456789abcdef0123456789abcdef";
        let controller = playwright_controller(900, 1, 900);
        let browser = cft_browser(
            901,
            900,
            900,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-owned",
        );
        let mut snap = snapshot(&[controller, browser], 120_000);
        for process in &mut snap.processes {
            process.runtime.task_session_facts_complete = true;
        }
        snap.processes[0].runtime.playwright_cli = Some(unlinger_core::PlaywrightCliRuntime {
            session_name: format!("unlinger-{id}"),
            version: "1.63.0-alpha-2026-08-31".to_owned(),
            persistent: false,
            attached: false,
            selector_fingerprint: None,
        });
        let binding = unlinger_core::TaskControllerBinding {
            task_id: id.to_owned(),
            controller: snap.processes[0].identity.clone(),
            released: true,
        };
        let owned = Analyzer::new(
            RuleSet::embedded().unwrap(),
            AnalyzerContext {
                task_controllers: vec![binding.clone()],
                ..AnalyzerContext::default()
            },
        );
        let report = owned.observe(&snap).unwrap().remove(0);
        assert_eq!(report.state, IncidentState::Cooling);
        assert!(
            report
                .evidence
                .iter()
                .any(|e| e.id == "abandonment.task_released")
        );
        assert_eq!(
            analyzer().observe(&snap).unwrap()[0].state,
            IncidentState::Protected
        );

        // Crashpad normally detaches from the browser tree. Its exact CfT helper
        // is browser infrastructure, while arbitrary detached task work remains protected.
        let mut helper = snap.processes[1].clone();
        helper.identity.pid = 999;
        helper.parent_pid = 1;
        helper.executable_path = Some("/synthetic/Google Chrome for Testing.app/Contents/Frameworks/Helpers/chrome_crashpad_handler".to_owned());
        helper.arguments = Some(vec![
            "chrome_crashpad_handler".to_owned(),
            "--monitor-self-annotation=ptype=crashpad-handler".to_owned(),
        ]);
        helper.runtime.task_session_name = Some(format!("unlinger-{id}"));
        helper.runtime.crashpad_bundle = helper.runtime.app_bundle.take();
        let mut with_helper = snap.clone();
        with_helper.processes.push(helper);
        with_helper.coverage.listed_processes += 1;
        with_helper.coverage.inspected_processes += 1;
        assert_eq!(
            owned.observe(&with_helper).unwrap()[0].state,
            IncidentState::Cooling
        );
        with_helper.processes[2].runtime.crashpad_bundle = None;
        assert_eq!(
            owned.observe(&with_helper).unwrap()[0].state,
            IncidentState::Protected
        );

        let mut active = owned.clone();
        active.context.task_controllers[0].released = false;
        assert_eq!(
            active.observe(&snap).unwrap()[0].state,
            IncidentState::Protected
        );

        for blocked in [
            "persistent",
            "attached",
            "client",
            "version",
            "identity",
            "visibility",
        ] {
            let mut altered = snap.clone();
            match blocked {
                "persistent" => {
                    altered.processes[0]
                        .runtime
                        .playwright_cli
                        .as_mut()
                        .unwrap()
                        .persistent = true
                }
                "attached" => {
                    altered.processes[0]
                        .runtime
                        .playwright_cli
                        .as_mut()
                        .unwrap()
                        .attached = true
                }
                "client" => {
                    altered.processes[0]
                        .runtime
                        .connected_named_unix_socket_fingerprints = vec!["owned-server".to_owned()]
                }
                "version" => {
                    altered.processes[0]
                        .runtime
                        .playwright_cli
                        .as_mut()
                        .unwrap()
                        .version = "1.81.0".to_owned()
                }
                "identity" => altered.processes[0].identity.started_at_unix_micros += 1,
                "visibility" => altered.processes[1].runtime.task_session_facts_complete = false,
                _ => unreachable!(),
            }
            assert_eq!(
                owned.observe(&altered).unwrap()[0].state,
                IncidentState::Protected,
                "{blocked}"
            );
        }
    }

    #[test]
    fn ordinary_cli_session_is_recognized_and_never_confirms_without_a_lease() {
        let controller = playwright_controller(910, 1, 910);
        let browser = cft_browser(
            911,
            910,
            910,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-ordinary",
        );
        let mut first_snapshot = snapshot(&[controller, browser], 120_000);
        ordinary_cli_session(&mut first_snapshot, "default", "0521184cff085302", "1.62.1");
        let analyzer = analyzer();
        let report = analyzer.observe(&first_snapshot).unwrap().remove(0);

        assert_eq!(report.state, IncidentState::Protected);
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "protection.ordinary_session_owner_unverified")
        );
        assert!(
            !report
                .evidence
                .iter()
                .any(|item| item.id == "protection.controller_version_unverified")
        );
        assert_eq!(
            report.browser_compatibility.reason_id.as_deref(),
            Some("protection.ordinary_session_owner_unverified")
        );

        let mut second_snapshot = first_snapshot.clone();
        second_snapshot.observed_at_unix_millis = 135_000;
        let second = analyzer.observe(&second_snapshot).unwrap();
        let keys = second
            .iter()
            .map(|report| report.tracking_key.clone())
            .collect::<BTreeSet<_>>();
        assert!(
            analyzer
                .reconcile_with_abandonment(&[report], &second, &keys)
                .iter()
                .all(|report| report.state != IncidentState::Confirmed)
        );
    }

    #[test]
    fn exact_session_owner_lease_controls_release_version_and_identity() {
        let registry_namespace = "0521184cff085302";
        let controller = playwright_controller(920, 1, 920);
        let browser = cft_browser(
            921,
            920,
            920,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-leased",
        );
        let mut snap = snapshot(&[controller, browser], 120_000);
        ordinary_cli_session(&mut snap, "default", registry_namespace, "1.62.1");
        let selector = unlinger_core::ordinary_selector_fingerprint(registry_namespace, "default");
        let controller_identity = snap.processes[0].identity.clone();
        let binding = |released: bool, version: &str, identity: &unlinger_core::ProcessIdentity| {
            unlinger_core::SessionOwnerBinding {
                lease_id: "0123456789abcdef0123456789abcdef".to_owned(),
                selector_fingerprint: selector.clone(),
                session_name: "default".to_owned(),
                controller: identity.clone(),
                controller_version: version.to_owned(),
                released,
            }
        };
        let leased = |owners: Vec<unlinger_core::SessionOwnerBinding>| {
            Analyzer::new(
                RuleSet::embedded().unwrap(),
                AnalyzerContext {
                    session_owners: owners,
                    ..AnalyzerContext::default()
                },
            )
        };

        // A live leased owner protects; only an exact released lease supplies
        // abandonment evidence.
        let active = leased(vec![binding(false, "1.62.1", &controller_identity)]);
        let report = active.observe(&snap).unwrap().remove(0);
        assert_eq!(report.state, IncidentState::Protected);
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "protection.session_owner_active")
        );
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "provenance.session_owner_registered")
        );

        let released = leased(vec![binding(true, "1.62.1", &controller_identity)]);
        let first = released.observe(&snap).unwrap().remove(0);
        assert_eq!(first.state, IncidentState::Cooling);
        assert!(
            first
                .evidence
                .iter()
                .any(|item| item.id == "abandonment.session_owner_released")
        );
        assert_eq!(
            released
                .reconcile_with_abandonment(
                    std::slice::from_ref(&first),
                    std::slice::from_ref(&first),
                    &BTreeSet::from([first.tracking_key.clone()]),
                )
                .first()
                .map(|report| report.state),
            Some(IncidentState::Confirmed)
        );

        // Cross-version, cross-session, changed controller identity, live
        // client work and unreadable visibility all fail closed.
        let mut wrong_version = snap.processes[0].identity.clone();
        wrong_version.started_at_unix_micros += 1;
        for (label, owners, mutate) in [
            (
                "version",
                vec![binding(
                    true,
                    "1.63.0-alpha-2026-08-31",
                    &controller_identity,
                )],
                None,
            ),
            (
                "identity",
                vec![binding(true, "1.62.1", &wrong_version)],
                None,
            ),
            (
                "cross-workspace",
                vec![unlinger_core::SessionOwnerBinding {
                    lease_id: "ffffffffffffffffffffffffffffffff".to_owned(),
                    selector_fingerprint: unlinger_core::ordinary_selector_fingerprint(
                        "625daa9ea0d6cbcf",
                        "default",
                    ),
                    session_name: "default".to_owned(),
                    controller: controller_identity.clone(),
                    controller_version: "1.62.1".to_owned(),
                    released: true,
                }],
                None,
            ),
            (
                "session-name",
                vec![unlinger_core::SessionOwnerBinding {
                    lease_id: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee".to_owned(),
                    selector_fingerprint: selector.clone(),
                    session_name: "other".to_owned(),
                    controller: controller_identity.clone(),
                    controller_version: "1.62.1".to_owned(),
                    released: true,
                }],
                None,
            ),
            (
                "client",
                vec![binding(true, "1.62.1", &controller_identity)],
                Some("client"),
            ),
            (
                "visibility",
                vec![binding(true, "1.62.1", &controller_identity)],
                Some("visibility"),
            ),
        ] {
            let mut altered = snap.clone();
            match mutate {
                Some("client") => {
                    altered.processes[0]
                        .runtime
                        .connected_named_unix_socket_fingerprints =
                        vec!["external-client".to_owned()];
                }
                Some("visibility") => {
                    altered.processes[1].runtime.task_session_facts_complete = false
                }
                _ => {}
            }
            let report = leased(owners).observe(&altered).unwrap().remove(0);
            assert_eq!(report.state, IncidentState::Protected, "{label}");
        }
    }

    #[test]
    fn unsupported_ordinary_controller_version_stays_protected_even_with_exact_lease() {
        let registry_namespace = "0521184cff085302";
        // Pre-release version inside the admitted controller range is supported with a valid lease.
        let controller = playwright_controller(925, 1, 925);
        let browser = cft_browser(
            926,
            925,
            925,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-prerelease-owner",
        );
        let mut supported_snap = snapshot(&[controller, browser], 120_000);
        ordinary_cli_session(
            &mut supported_snap,
            "default",
            registry_namespace,
            "1.67.0-alpha-2026-12-17",
        );
        let supported_report = Analyzer::new(
            RuleSet::embedded().unwrap(),
            AnalyzerContext {
                session_owners: vec![unlinger_core::SessionOwnerBinding {
                    lease_id: "fedcba9876543210fedcba9876543210".to_owned(),
                    selector_fingerprint: unlinger_core::ordinary_selector_fingerprint(
                        registry_namespace,
                        "default",
                    ),
                    session_name: "default".to_owned(),
                    controller: supported_snap.processes[0].identity.clone(),
                    controller_version: "1.67.0-alpha-2026-12-17".to_owned(),
                    released: true,
                }],
                ..AnalyzerContext::default()
            },
        )
        .observe(&supported_snap)
        .unwrap()
        .remove(0);
        assert_eq!(supported_report.state, IncidentState::Cooling);

        for unsupported_version in ["1.61.9", "1.81.0", "2.0.0"] {
            let controller = playwright_controller(925, 1, 925);
            let browser = cft_browser(
                926,
                925,
                925,
                "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-unsupported-owner",
            );
            let mut snap = snapshot(&[controller, browser], 120_000);
            ordinary_cli_session(
                &mut snap,
                "default",
                registry_namespace,
                unsupported_version,
            );
            let report = Analyzer::new(
                RuleSet::embedded().unwrap(),
                AnalyzerContext {
                    session_owners: vec![unlinger_core::SessionOwnerBinding {
                        lease_id: "fedcba9876543210fedcba9876543210".to_owned(),
                        selector_fingerprint: unlinger_core::ordinary_selector_fingerprint(
                            registry_namespace,
                            "default",
                        ),
                        session_name: "default".to_owned(),
                        controller: snap.processes[0].identity.clone(),
                        controller_version: unsupported_version.to_owned(),
                        released: true,
                    }],
                    ..AnalyzerContext::default()
                },
            )
            .observe(&snap)
            .unwrap()
            .remove(0);

            assert_eq!(
                report.state,
                IncidentState::Protected,
                "{unsupported_version}"
            );
            assert!(
                report
                    .evidence
                    .iter()
                    .any(|item| item.id == "protection.controller_version_unverified"),
                "{unsupported_version}"
            );
            assert_eq!(
                report.browser_compatibility.reason_id.as_deref(),
                Some("protection.controller_version_unverified"),
                "{unsupported_version}"
            );
        }
    }

    #[test]
    fn non_runtime_tools_mentioning_framework_paths_are_not_controllers() {
        let tools = [
            fixture_process(
                950,
                1,
                950,
                1_000_000,
                "zsh",
                "/bin/zsh",
                &["zsh", "-c", "ls /synthetic/ms-playwright"],
            ),
            fixture_process(
                951,
                1,
                951,
                1_000_000,
                "rg",
                "/opt/homebrew/bin/rg",
                &["rg", "playwright", "rules/"],
            ),
            fixture_process(
                952,
                1,
                952,
                1_000_000,
                "du",
                "/usr/bin/du",
                &["du", "-sh", "/synthetic/ms-playwright/daemon"],
            ),
            fixture_process(
                953,
                1,
                953,
                1_000_000,
                "osascript",
                "/usr/bin/osascript",
                &["osascript", "-e", "return \"playwright\""],
            ),
        ];
        let snap = snapshot(&tools, 120_000);
        let reports = analyzer()
            .observe(&snap)
            .expect("observe non-runtime tools");
        assert!(
            reports.is_empty(),
            "unexpected controller matches: {reports:?}"
        );
    }

    #[test]
    fn a_lease_for_another_workspace_or_the_task_lane_never_adopts_a_session() {
        let controller = playwright_controller(930, 1, 930);
        let browser = cft_browser(
            931,
            930,
            930,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-workspace-a",
        );
        let mut snap = snapshot(&[controller, browser], 120_000);
        ordinary_cli_session(&mut snap, "default", "0521184cff085302", "1.62.1");
        let controller_identity = snap.processes[0].identity.clone();

        // The same ordinary session name in a second workspace is a different
        // selector, so its released lease cannot supply abandonment here.
        let other_workspace = unlinger_core::SessionOwnerBinding {
            lease_id: "ffffffffffffffffffffffffffffffff".to_owned(),
            selector_fingerprint: unlinger_core::ordinary_selector_fingerprint(
                "625daa9ea0d6cbcf",
                "default",
            ),
            session_name: "default".to_owned(),
            controller: controller_identity.clone(),
            controller_version: "1.62.1".to_owned(),
            released: true,
        };
        let report = Analyzer::new(
            RuleSet::embedded().unwrap(),
            AnalyzerContext {
                session_owners: vec![other_workspace],
                ..AnalyzerContext::default()
            },
        )
        .observe(&snap)
        .unwrap()
        .remove(0);
        assert_eq!(report.state, IncidentState::Protected);
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "protection.ordinary_session_owner_unverified")
        );

        // A task-owned controller is matched only by the task lane; a
        // session-owner lease for the same fingerprint shape never applies.
        let task_id = "0123456789abcdef0123456789abcdef";
        let mut task_snap = snap.clone();
        ordinary_cli_session(
            &mut task_snap,
            &format!("unlinger-{task_id}"),
            "0521184cff085302",
            "1.62.1",
        );
        let task_selector = unlinger_core::ordinary_selector_fingerprint(
            "0521184cff085302",
            &format!("unlinger-{task_id}"),
        );
        let report = Analyzer::new(
            RuleSet::embedded().unwrap(),
            AnalyzerContext {
                session_owners: vec![unlinger_core::SessionOwnerBinding {
                    lease_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
                    selector_fingerprint: task_selector,
                    session_name: format!("unlinger-{task_id}"),
                    controller: task_snap.processes[0].identity.clone(),
                    controller_version: "1.62.1".to_owned(),
                    released: true,
                }],
                ..AnalyzerContext::default()
            },
        )
        .observe(&task_snap)
        .unwrap()
        .remove(0);
        assert_eq!(report.state, IncidentState::Protected);
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "protection.controller_version_unverified")
        );
    }

    #[test]
    fn mixed_browser_versions_protect_the_whole_controller_session() {
        let controller = playwright_controller(950, 1, 950);
        let first = cft_browser(
            951,
            950,
            950,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-mixed-a",
        );
        let mut second = cft_browser(
            952,
            950,
            950,
            "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-mixed-b",
        );
        second
            .app_bundle
            .as_mut()
            .expect("bundle fact")
            .short_version = "180.0.0.1".to_owned();
        let report = analyzer()
            .observe(&snapshot(&[controller, first, second], 120_000))
            .expect("observe mixed versions")
            .into_iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("mixed report");
        assert_eq!(report.state, IncidentState::Protected);
        assert!(
            report
                .evidence
                .iter()
                .any(|item| item.id == "protection.browser_version_mixed")
        );
    }

    #[test]
    fn process_only_policy_does_not_admit_an_artifact_candidate() {
        let corpus: Corpus =
            serde_json::from_str(include_str!("../../../fixtures/macos/phase0-corpus.json"))
                .expect("valid corpus");
        let case = corpus
            .cases
            .into_iter()
            .find(|case| case.name == "abandoned Playwright browser without controller")
            .expect("Playwright abandoned fixture");
        let analyzer = Analyzer::new(
            RuleSet::embedded().expect("rules"),
            AnalyzerContext::default(),
        );
        let reports = analyzer
            .observe(&snapshot(&case.processes, 120_000))
            .expect("observe fixture");
        let report = reports
            .iter()
            .find(|report| report.signature_pack == "playwright")
            .expect("Playwright report");

        assert!(report.runtime_artifacts.is_empty());
        let json = serde_json::to_string(report).expect("redacted report JSON");
        assert!(!json.contains("playwright_chromiumdev_profile-b"));
        assert!(!json.contains("runtime_artifacts"));
    }

    #[test]
    fn detached_crashpad_handler_is_not_a_browser_root_candidate() {
        let executable = concat!(
            "/Users/example/Library/Caches/ms-playwright/chromium-1234/",
            "chrome-mac-arm64/Google Chrome for Testing.app/Contents/Frameworks/",
            "Google Chrome for Testing Framework.framework/Versions/Current/Helpers/",
            "chrome_crashpad_handler"
        )
        .to_owned();
        let process = FixtureProcess {
            pid: 410,
            ppid: 1,
            pgid: 410,
            start: 10,
            name: "chrome_crashpad_handler".to_owned(),
            exe: executable.clone(),
            args: vec![
                executable,
                "--monitor-self-annotation=ptype=crashpad-handler".to_owned(),
                "--database=/private/tmp/playwright_chromiumdev_profile-case/Crashpad".to_owned(),
            ],
            uid: 501,
            tty_device: None,
            app_bundle: None,
        };
        let analyzer = Analyzer::new(
            RuleSet::embedded().expect("rules"),
            AnalyzerContext::default(),
        );

        let reports = analyzer
            .observe(&snapshot(&[process], 1_000))
            .expect("observe detached crashpad handler");

        assert!(reports.is_empty(), "crashpad helper became {reports:?}");
    }

    #[test]
    fn attached_debug_protocol_peer_protects_an_ephemeral_headless_session() {
        let executable = "/private/tmp/ms-playwright/Google Chrome for Testing".to_owned();
        let process = FixtureProcess {
            pid: 420,
            ppid: 1,
            pgid: 420,
            start: 20,
            name: "Google Chrome for Testing".to_owned(),
            exe: executable.clone(),
            args: vec![
                executable,
                "--headless=new".to_owned(),
                "--remote-debugging-port=9222".to_owned(),
                "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-attached".to_owned(),
                "playwright".to_owned(),
            ],
            uid: 501,
            tty_device: None,
            app_bundle: Some(exact_cft_bundle()),
        };
        let mut snapshot = snapshot(&[process], 1_000);
        snapshot.processes[0].runtime.attached_debug_transport = true;
        let analyzer = Analyzer::new(
            RuleSet::embedded().expect("rules"),
            AnalyzerContext::default(),
        );

        let reports = analyzer.observe(&snapshot).expect("observe attached peer");

        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].state, IncidentState::Protected);
        assert!(
            reports[0]
                .evidence
                .iter()
                .any(|item| item.id == "protection.attached_debug_peer")
        );
    }

    #[test]
    fn incomplete_debug_descriptor_visibility_fails_closed_without_serializing_runtime_facts() {
        let executable = "/private/tmp/ms-playwright/Google Chrome for Testing".to_owned();
        let process = FixtureProcess {
            pid: 421,
            ppid: 1,
            pgid: 421,
            start: 21,
            name: "Google Chrome for Testing".to_owned(),
            exe: executable.clone(),
            args: vec![
                executable,
                "--headless=new".to_owned(),
                "--remote-debugging-port=0".to_owned(),
                "--user-data-dir=/private/tmp/playwright_chromiumdev_profile-incomplete".to_owned(),
                "playwright".to_owned(),
            ],
            uid: 501,
            tty_device: None,
            app_bundle: Some(exact_cft_bundle()),
        };
        let mut snapshot = snapshot(&[process], 1_000);
        snapshot.processes[0].runtime.debug_transport_facts_complete = false;
        snapshot.processes[0].runtime.tcp_established_local_ports = vec![49152];
        let analyzer = Analyzer::new(
            RuleSet::embedded().expect("rules"),
            AnalyzerContext::default(),
        );

        let reports = analyzer
            .observe(&snapshot)
            .expect("observe incomplete descriptor facts");
        let serialized = serde_json::to_value(&snapshot.processes[0]).expect("serialize process");

        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].state, IncidentState::Protected);
        assert!(
            reports[0]
                .evidence
                .iter()
                .any(|item| { item.id == "protection.debug_peer_visibility_incomplete" })
        );
        assert!(serialized.get("runtime").is_none());
        assert!(!serialized.to_string().contains("49152"));
    }

    #[test]
    fn corpus_enforces_positive_and_nearest_counterexamples() {
        let corpus: Corpus =
            serde_json::from_str(include_str!("../../../fixtures/macos/phase0-corpus.json"))
                .expect("valid corpus");
        assert_eq!(corpus.schema_version, 2);
        let analyzer = Analyzer::new(
            RuleSet::embedded().expect("rules"),
            AnalyzerContext::default(),
        );

        for case in corpus.cases {
            let first = analyzer
                .observe(&snapshot(&case.processes, 120_000))
                .unwrap_or_else(|error| panic!("{} first observation failed: {error}", case.name));
            let second_source = if case.second_processes.is_empty() {
                &case.processes
            } else {
                &case.second_processes
            };
            let reports = if case.second_observation {
                let second = analyzer
                    .observe(&snapshot(second_source, 135_000))
                    .unwrap_or_else(|error| {
                        panic!("{} second observation failed: {error}", case.name)
                    });
                let confirmed_tracking_keys = second
                    .iter()
                    .filter(|report| report.state == IncidentState::Cooling)
                    .map(|report| report.tracking_key.clone())
                    .collect::<BTreeSet<_>>();
                analyzer.reconcile_with_abandonment(&first, &second, &confirmed_tracking_keys)
            } else {
                first
            };

            if let Some(expected_pack) = case.expected_pack {
                let report = reports
                    .iter()
                    .find(|report| report.signature_pack == expected_pack)
                    .unwrap_or_else(|| panic!("{} missing {expected_pack} report", case.name));
                assert_eq!(report.state, case.expected_state, "{}", case.name);
            } else {
                assert!(
                    reports
                        .iter()
                        .all(|report| report.state != IncidentState::Confirmed),
                    "{} must never become confirmed",
                    case.name
                );
            }
        }
    }

    #[test]
    fn stable_observations_do_not_confirm_without_external_abandonment_grace() {
        let corpus: Corpus =
            serde_json::from_str(include_str!("../../../fixtures/macos/phase0-corpus.json"))
                .expect("valid corpus");
        let case = corpus
            .cases
            .into_iter()
            .find(|case| case.name == "abandoned agent-browser Chrome-for-Testing tree")
            .expect("fixture case");
        let analyzer = Analyzer::new(
            RuleSet::embedded().expect("rules"),
            AnalyzerContext::default(),
        );
        let first = analyzer
            .observe(&snapshot(&case.processes, 120_000))
            .expect("first observation");
        let second = analyzer
            .observe(&snapshot(&case.processes, 135_000))
            .expect("second observation");
        let reports = analyzer.reconcile(&first, &second);

        assert_eq!(reports[0].state, IncidentState::Cooling);
        assert!(reports[0].gates.stable_across_two_observations);
        assert!(!reports[0].gates.confirmed_abandonment);
    }
}

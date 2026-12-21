use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Unique identifier for a surface
pub type SurfaceId = String;

/// Unique identifier for a hedger
pub type HedgerId = String;

/// Unique identifier for a committee member
pub type MemberId = String;

/// Unique identifier for a proposal
pub type ProposalId = String;

/// Surface definition describing the event contract
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfaceDefinition {
    /// Unique surface identifier
    pub surface_id: SurfaceId,
    /// Human-readable name
    pub name: String,
    /// Detailed description
    pub description: String,
    /// Surface category
    pub category: SurfaceCategory,
    /// Underlying event type
    pub event_type: EventType,
    /// Resolution mechanism
    pub resolution_mechanism: ResolutionMechanism,
    /// Interval structure (e.g., 0-25, 25-50, etc.)
    pub intervals: Vec<IntervalDefinition>,
    /// Edge strikes if applicable
    pub edge_strikes: Vec<EdgeStrikeDefinition>,
    /// Expected resolution date/time
    pub expected_resolution: Option<DateTime<Utc>>,
    /// Contract specifications
    pub contract_specs: ContractSpecifications,
}

/// Stable, machine-readable identifier for a kind of spec inconsistency.
///
/// Unlike [`SpecIssue::reason`], these variants are meant to be matched on by
/// callers: adding a new explanation or rewording an existing one never
/// changes a code. New variants may be added in the future, so matches outside
/// this crate need a wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SpecIssueCode {
    IntervalOverlap,
    IntervalGap,
    IntervalEmpty,
    ScalarRange,
    DateRange,
    TooFewOptions,
    DuplicateOption,
    ConsensusThreshold,
    TooFewSources,
    MissingResolution,
    NonFinite,
}

impl SpecIssueCode {
    /// Returns a stable snake_case name for this code.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::IntervalOverlap => "interval_overlap",
            Self::IntervalGap => "interval_gap",
            Self::IntervalEmpty => "interval_empty",
            Self::ScalarRange => "scalar_range",
            Self::DateRange => "date_range",
            Self::TooFewOptions => "too_few_options",
            Self::DuplicateOption => "duplicate_option",
            Self::ConsensusThreshold => "consensus_threshold",
            Self::TooFewSources => "too_few_sources",
            Self::MissingResolution => "missing_resolution",
            Self::NonFinite => "non_finite",
        }
    }
}

/// A single internal-consistency problem found in a surface definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecIssue {
    /// Stable, machine-readable kind of problem; match on this rather than on
    /// the human-readable [`reason`](Self::reason).
    pub code: SpecIssueCode,
    /// Field path of the offending value (for example, `intervals[0]`).
    pub field: String,
    /// One-line explanation of why the value is inconsistent.
    pub reason: String,
}

impl std::fmt::Display for SpecIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.reason)
    }
}

impl SurfaceDefinition {
    /// Checks that this definition is internally consistent, returning every
    /// problem found rather than stopping at the first one.
    ///
    /// Intervals are treated as half-open `[lower_bound, upper_bound)` ranges,
    /// so a ladder is well-formed only when its bounds are contiguous and do
    /// not overlap: one interval's `upper_bound` must equal the next one's
    /// `lower_bound`. Intervals are sorted by their bounds before the ladder
    /// is checked, so the order they were supplied in does not matter. The
    /// half-open convention also means a bound shared by two adjacent
    /// intervals pays out exactly once.
    ///
    /// Non-finite (`NaN` or infinite) `f64` bounds and thresholds are reported
    /// as [`SpecIssueCode::NonFinite`] instead of being range-compared, since
    /// comparisons involving `NaN` would otherwise pass silently.
    pub fn validate(&self) -> Result<(), Vec<SpecIssue>> {
        let mut issues = Vec::new();

        match &self.event_type {
            EventType::Binary { .. } => {}
            EventType::Scalar { min, max, .. } => {
                if !min.is_finite() {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::NonFinite,
                        field: "event_type.scalar.min".to_string(),
                        reason: format!("scalar min ({min}) must be a finite number"),
                    });
                }
                if !max.is_finite() {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::NonFinite,
                        field: "event_type.scalar.max".to_string(),
                        reason: format!("scalar max ({max}) must be a finite number"),
                    });
                }
                if min.is_finite() && max.is_finite() && min >= max {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::ScalarRange,
                        field: "event_type.scalar.min".to_string(),
                        reason: format!("min ({min}) must be strictly less than max ({max})"),
                    });
                }
            }
            EventType::DateBased { earliest, latest } => {
                if earliest >= latest {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::DateRange,
                        field: "event_type.date_based.earliest".to_string(),
                        reason: format!(
                            "earliest ({earliest}) must be strictly before latest ({latest})"
                        ),
                    });
                }
            }
            EventType::Categorical { options } => {
                if options.len() < 2 {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::TooFewOptions,
                        field: "event_type.categorical.options".to_string(),
                        reason: "at least two options are required".to_string(),
                    });
                }
                let mut duplicates: Vec<&str> = Vec::new();
                for (index, option) in options.iter().enumerate() {
                    if options[..index].contains(option) && !duplicates.contains(&option.as_str()) {
                        duplicates.push(option.as_str());
                    }
                }
                if !duplicates.is_empty() {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::DuplicateOption,
                        field: "event_type.categorical.options".to_string(),
                        reason: format!("duplicate options: {}", duplicates.join(", ")),
                    });
                }
            }
        }

        match &self.resolution_mechanism {
            ResolutionMechanism::MultiSource {
                sources,
                consensus_threshold,
            } => {
                if !consensus_threshold.is_finite() {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::NonFinite,
                        field: "resolution_mechanism.multisource.consensus_threshold".to_string(),
                        reason: format!(
                            "consensus_threshold ({consensus_threshold}) must be a finite number"
                        ),
                    });
                } else if !(*consensus_threshold > 0.5 && *consensus_threshold <= 1.0) {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::ConsensusThreshold,
                        field: "resolution_mechanism.multisource.consensus_threshold".to_string(),
                        reason: format!(
                            "consensus_threshold ({consensus_threshold}) must be in (0.5, 1.0]"
                        ),
                    });
                }
                if sources.len() < 2 {
                    issues.push(SpecIssue {
                        code: SpecIssueCode::TooFewSources,
                        field: "resolution_mechanism.multisource.sources".to_string(),
                        reason: "at least two sources are required".to_string(),
                    });
                }
            }
            ResolutionMechanism::OfficialAnnouncement { .. }
            | ResolutionMechanism::DataFeed { .. }
            | ResolutionMechanism::Oracle { .. }
            | ResolutionMechanism::Manual { .. } => {}
        }

        for (index, interval) in self.intervals.iter().enumerate() {
            if !interval.lower_bound.is_finite() {
                issues.push(SpecIssue {
                    code: SpecIssueCode::NonFinite,
                    field: format!("intervals[{index}].lower_bound"),
                    reason: format!(
                        "interval lower_bound ({}) must be a finite number",
                        interval.lower_bound
                    ),
                });
            }
            if !interval.upper_bound.is_finite() {
                issues.push(SpecIssue {
                    code: SpecIssueCode::NonFinite,
                    field: format!("intervals[{index}].upper_bound"),
                    reason: format!(
                        "interval upper_bound ({}) must be a finite number",
                        interval.upper_bound
                    ),
                });
            }
            if interval.lower_bound.is_finite()
                && interval.upper_bound.is_finite()
                && interval.lower_bound >= interval.upper_bound
            {
                issues.push(SpecIssue {
                    code: SpecIssueCode::IntervalEmpty,
                    field: format!("intervals[{index}].lower_bound"),
                    reason: format!(
                        "interval [{}, {}) has lower_bound >= upper_bound; lower_bound must be strictly less",
                        interval.lower_bound, interval.upper_bound
                    ),
                });
            }
        }

        // Sort the ladder so overlap/gap detection is independent of input order.
        let mut sorted: Vec<(usize, &IntervalDefinition)> =
            self.intervals.iter().enumerate().collect();
        sorted.sort_by(|(left_index, left), (right_index, right)| {
            left.lower_bound
                .total_cmp(&right.lower_bound)
                .then_with(|| left.upper_bound.total_cmp(&right.upper_bound))
                .then_with(|| left_index.cmp(right_index))
        });
        for pair in sorted.windows(2) {
            let previous = pair[0].1;
            let current = pair[1].1;
            if current.lower_bound < previous.upper_bound {
                issues.push(SpecIssue {
                    code: SpecIssueCode::IntervalOverlap,
                    field: "intervals".to_string(),
                    reason: format!(
                        "overlapping intervals [{}, {}) and [{}, {}): half-open bounds must be contiguous and non-overlapping",
                        previous.lower_bound,
                        previous.upper_bound,
                        current.lower_bound,
                        current.upper_bound
                    ),
                });
            } else if current.lower_bound > previous.upper_bound {
                issues.push(SpecIssue {
                    code: SpecIssueCode::IntervalGap,
                    field: "intervals".to_string(),
                    reason: format!(
                        "gap between [{}, {}) and [{}, {}): half-open bounds must be contiguous and non-overlapping",
                        previous.lower_bound,
                        previous.upper_bound,
                        current.lower_bound,
                        current.upper_bound
                    ),
                });
            }
        }

        if self.expected_resolution.is_none() {
            issues.push(SpecIssue {
                code: SpecIssueCode::MissingResolution,
                field: "expected_resolution".to_string(),
                reason: "expected_resolution is required".to_string(),
            });
        }

        if issues.is_empty() {
            Ok(())
        } else {
            Err(issues)
        }
    }
}

/// Surface category for regulatory classification
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SurfaceCategory {
    /// Regulatory approval/decision events
    Regulatory,
    /// Macroeconomic data releases
    Macro,
    /// Infrastructure and supply chain events
    Infrastructure,
    /// Commodity-related events
    Commodity,
    /// Corporate events
    Corporate,
    /// Technology/product events
    Technology,
}

impl SurfaceCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Regulatory => "REGULATORY",
            Self::Macro => "MACRO",
            Self::Infrastructure => "INFRASTRUCTURE",
            Self::Commodity => "COMMODITY",
            Self::Corporate => "CORPORATE",
            Self::Technology => "TECHNOLOGY",
        }
    }

    pub fn requires_mnpi_attestation(&self) -> bool {
        matches!(self, Self::Regulatory | Self::Corporate)
    }
}

/// Event type classification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EventType {
    /// Binary outcome (yes/no)
    Binary { description: String },
    /// Scalar outcome within a range
    Scalar { min: f64, max: f64, unit: String },
    /// Date-based outcome
    DateBased {
        earliest: DateTime<Utc>,
        latest: DateTime<Utc>,
    },
    /// Categorical outcome
    Categorical { options: Vec<String> },
}

/// Resolution mechanism for the surface
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ResolutionMechanism {
    /// Government/regulatory announcement
    OfficialAnnouncement {
        source: String,
        expected_format: String,
    },
    /// Data feed from provider
    DataFeed { provider: String, feed_id: String },
    /// Third-party oracle
    Oracle { oracle_id: String },
    /// Manual adjudication
    Manual { adjudicator: String },
    /// Multiple source consensus
    MultiSource {
        sources: Vec<String>,
        consensus_threshold: f64,
    },
}

/// Interval definition for ladder contracts
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntervalDefinition {
    pub lower_bound: f64,
    pub upper_bound: f64,
    pub label: Option<String>,
}

/// Edge strike definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeStrikeDefinition {
    pub strike_value: String,
    pub description: String,
    pub payout_condition: String,
}

/// Contract specifications
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractSpecifications {
    /// Tick size for pricing
    pub tick_size: f64,
    /// Minimum order size
    pub min_order_size: u64,
    /// Maximum order size
    pub max_order_size: u64,
    /// Position limits per hedger
    pub position_limit: u64,
    /// Daily volume limit
    pub daily_volume_limit: Option<u64>,
    /// Trading hours (if restricted)
    pub trading_hours: Option<TradingHours>,
}

impl Default for ContractSpecifications {
    fn default() -> Self {
        Self {
            tick_size: 0.01,
            min_order_size: 1,
            max_order_size: 10_000,
            position_limit: 100_000,
            daily_volume_limit: None,
            trading_hours: None,
        }
    }
}

/// Trading hours specification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradingHours {
    pub start_utc: String,         // "09:00"
    pub end_utc: String,           // "17:00"
    pub trading_days: Vec<String>, // ["Mon", "Tue", "Wed", "Thu", "Fri"]
}

/// Data source for resolution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataSource {
    /// Source identifier
    pub source_id: String,
    /// Source type
    pub source_type: DataSourceType,
    /// URL or endpoint
    pub endpoint: Option<String>,
    /// Reliability score (0-100)
    pub reliability_score: u8,
    /// Primary or backup
    pub is_primary: bool,
}

/// Data source types
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DataSourceType {
    GovernmentAPI,
    NewsWire,
    DataVendor,
    OfficialWebsite,
    Oracle,
    Manual,
}

/// Surface proposal submitted for EQC review
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfaceProposal {
    /// Unique proposal ID
    pub proposal_id: ProposalId,
    /// Who submitted the proposal
    pub proposed_by: HedgerId,
    /// The surface being proposed
    pub surface_definition: SurfaceDefinition,
    /// Hedging intent justification
    pub hedging_intent: String,
    /// Manipulation risk assessment
    pub manipulation_risk_assessment: String,
    /// Data sources for resolution
    pub data_sources: Vec<DataSource>,
    /// Supporting documentation links
    pub documentation: Vec<String>,
    /// Submission timestamp
    pub submitted_at: DateTime<Utc>,
    /// Current status
    pub status: ProposalStatus,
}

impl SurfaceProposal {
    pub fn new(
        proposed_by: &str,
        surface_definition: SurfaceDefinition,
        hedging_intent: String,
        manipulation_risk_assessment: String,
        data_sources: Vec<DataSource>,
    ) -> Self {
        Self {
            proposal_id: Uuid::new_v4().to_string(),
            proposed_by: proposed_by.to_string(),
            surface_definition,
            hedging_intent,
            manipulation_risk_assessment,
            data_sources,
            documentation: Vec::new(),
            submitted_at: Utc::now(),
            status: ProposalStatus::Submitted,
        }
    }

    pub fn with_documentation(mut self, docs: Vec<String>) -> Self {
        self.documentation = docs;
        self
    }
}

/// Proposal status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposalStatus {
    /// Initial submission
    Submitted,
    /// Under initial review
    UnderReview,
    /// Passed initial screening
    Screened,
    /// In committee evaluation
    InEvaluation,
    /// Awaiting vote
    PendingVote,
    /// Approved by committee
    Approved,
    /// Rejected by committee
    Rejected,
    /// Requires revisions
    RevisionRequired,
    /// Withdrawn by proposer
    Withdrawn,
    /// Active and trading
    Active,
    /// Suspended
    Suspended,
    /// Delisted
    Delisted,
}

impl ProposalStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Submitted => "SUBMITTED",
            Self::UnderReview => "UNDER_REVIEW",
            Self::Screened => "SCREENED",
            Self::InEvaluation => "IN_EVALUATION",
            Self::PendingVote => "PENDING_VOTE",
            Self::Approved => "APPROVED",
            Self::Rejected => "REJECTED",
            Self::RevisionRequired => "REVISION_REQUIRED",
            Self::Withdrawn => "WITHDRAWN",
            Self::Active => "ACTIVE",
            Self::Suspended => "SUSPENDED",
            Self::Delisted => "DELISTED",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Approved | Self::Rejected | Self::Withdrawn | Self::Delisted
        )
    }

    pub fn can_trade(&self) -> bool {
        matches!(self, Self::Active)
    }
}

/// EQC Committee definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EQCCommittee {
    /// Committee ID
    pub committee_id: String,
    /// Committee members
    pub members: Vec<CommitteeMember>,
    /// Quorum requirement (percentage)
    pub quorum_pct: f64,
    /// Approval threshold (percentage of votes)
    pub approval_threshold_pct: f64,
    /// Maximum days for review
    pub review_period_days: u32,
}

impl Default for EQCCommittee {
    fn default() -> Self {
        Self {
            committee_id: "EQC-DEFAULT".to_string(),
            members: Vec::new(),
            quorum_pct: 60.0,
            approval_threshold_pct: 66.7, // 2/3 majority
            review_period_days: 14,
        }
    }
}

impl EQCCommittee {
    pub fn quorum_count(&self) -> usize {
        ((self.members.len() as f64) * (self.quorum_pct / 100.0)).ceil() as usize
    }

    pub fn approval_count(&self, votes_cast: usize) -> usize {
        ((votes_cast as f64) * (self.approval_threshold_pct / 100.0)).ceil() as usize
    }
}

/// Committee member
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitteeMember {
    pub member_id: MemberId,
    pub name: String,
    pub role: CommitteeRole,
    pub expertise: Vec<SurfaceCategory>,
    pub active: bool,
}

/// Committee member roles
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommitteeRole {
    Chair,
    ViceChair,
    Member,
    Observer,
}

/// Evaluation stage in the EQC process
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluationStage {
    pub stage_type: EvaluationStageType,
    pub started_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub outcome: Option<StageOutcome>,
    pub notes: Vec<String>,
    pub reviewer: Option<MemberId>,
}

/// Types of evaluation stages
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvaluationStageType {
    /// Initial completeness check
    InitialScreening,
    /// Legal/regulatory review
    LegalReview,
    /// Manipulation risk assessment
    RiskAssessment,
    /// Data source validation
    DataSourceValidation,
    /// Resolution mechanism review
    ResolutionReview,
    /// Committee discussion
    CommitteeDiscussion,
    /// Final vote
    FinalVote,
}

impl EvaluationStageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InitialScreening => "INITIAL_SCREENING",
            Self::LegalReview => "LEGAL_REVIEW",
            Self::RiskAssessment => "RISK_ASSESSMENT",
            Self::DataSourceValidation => "DATA_SOURCE_VALIDATION",
            Self::ResolutionReview => "RESOLUTION_REVIEW",
            Self::CommitteeDiscussion => "COMMITTEE_DISCUSSION",
            Self::FinalVote => "FINAL_VOTE",
        }
    }

    pub fn next_stage(&self) -> Option<Self> {
        match self {
            Self::InitialScreening => Some(Self::LegalReview),
            Self::LegalReview => Some(Self::RiskAssessment),
            Self::RiskAssessment => Some(Self::DataSourceValidation),
            Self::DataSourceValidation => Some(Self::ResolutionReview),
            Self::ResolutionReview => Some(Self::CommitteeDiscussion),
            Self::CommitteeDiscussion => Some(Self::FinalVote),
            Self::FinalVote => None,
        }
    }
}

/// Outcome of an evaluation stage
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StageOutcome {
    Passed,
    Failed,
    ConditionalPass,
    Deferred,
}

/// Committee vote on a proposal
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitteeVote {
    pub member_id: MemberId,
    pub vote: VoteDecision,
    pub rationale: Option<String>,
    pub conditions: Vec<String>,
    pub voted_at: DateTime<Utc>,
}

/// Vote decision
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoteDecision {
    Approve,
    Reject,
    Abstain,
    ConditionalApprove,
}

/// Resolution standard for a surface
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolutionStandard {
    /// Surface this standard applies to
    pub surface_id: SurfaceId,
    /// Primary data source
    pub primary_source: DataSource,
    /// Backup data sources
    pub backup_sources: Vec<DataSource>,
    /// Resolution timing requirements
    pub timing: ResolutionTiming,
    /// Dispute window configuration
    pub dispute_window: DisputeWindowConfig,
    /// Edge cases and their handling
    pub edge_cases: Vec<EdgeCaseRule>,
}

/// Resolution timing requirements
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolutionTiming {
    /// Expected resolution time after event
    pub expected_resolution_hours: u32,
    /// Maximum wait time before escalation
    pub max_wait_hours: u32,
    /// Grace period for data availability
    pub grace_period_hours: u32,
}

impl Default for ResolutionTiming {
    fn default() -> Self {
        Self {
            expected_resolution_hours: 24,
            max_wait_hours: 72,
            grace_period_hours: 4,
        }
    }
}

/// Dispute window configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisputeWindowConfig {
    /// Hours to file initial dispute
    pub initial_dispute_hours: u32,
    /// Hours for panel review
    pub panel_review_hours: u32,
    /// Hours for arbitrator escalation
    pub arbitrator_hours: u32,
}

impl Default for DisputeWindowConfig {
    fn default() -> Self {
        Self {
            initial_dispute_hours: 24,
            panel_review_hours: 48,
            arbitrator_hours: 168, // 7 days
        }
    }
}

/// Edge case handling rule
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeCaseRule {
    pub scenario: String,
    pub handling: String,
    pub precedent: Option<String>,
}

/// EQC event for audit trail
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EQCEvent {
    pub event_id: String,
    pub proposal_id: ProposalId,
    pub event_type: EQCEventType,
    pub actor: String,
    pub details: serde_json::Value,
    pub timestamp: DateTime<Utc>,
}

/// Types of EQC events
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EQCEventType {
    ProposalSubmitted,
    StatusChanged {
        from: ProposalStatus,
        to: ProposalStatus,
    },
    StageStarted {
        stage: EvaluationStageType,
    },
    StageCompleted {
        stage: EvaluationStageType,
        outcome: StageOutcome,
    },
    VoteCast {
        decision: VoteDecision,
    },
    CommentAdded,
    DocumentUploaded,
    RevisionRequested,
    SurfaceActivated,
    SurfaceSuspended,
    SurfaceDelisted,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_surface_category() {
        assert_eq!(SurfaceCategory::Regulatory.as_str(), "REGULATORY");
        assert!(SurfaceCategory::Regulatory.requires_mnpi_attestation());
        assert!(!SurfaceCategory::Macro.requires_mnpi_attestation());
    }

    #[test]
    fn test_proposal_status() {
        assert!(!ProposalStatus::Submitted.is_terminal());
        assert!(ProposalStatus::Approved.is_terminal());
        assert!(!ProposalStatus::Approved.can_trade());
        assert!(ProposalStatus::Active.can_trade());
    }

    #[test]
    fn test_committee_quorum() {
        let committee = EQCCommittee {
            committee_id: "TEST".to_string(),
            members: vec![
                CommitteeMember {
                    member_id: "M1".to_string(),
                    name: "Member 1".to_string(),
                    role: CommitteeRole::Chair,
                    expertise: vec![SurfaceCategory::Regulatory],
                    active: true,
                },
                CommitteeMember {
                    member_id: "M2".to_string(),
                    name: "Member 2".to_string(),
                    role: CommitteeRole::Member,
                    expertise: vec![SurfaceCategory::Macro],
                    active: true,
                },
                CommitteeMember {
                    member_id: "M3".to_string(),
                    name: "Member 3".to_string(),
                    role: CommitteeRole::Member,
                    expertise: vec![SurfaceCategory::Infrastructure],
                    active: true,
                },
            ],
            quorum_pct: 60.0,
            approval_threshold_pct: 66.7,
            review_period_days: 14,
        };

        assert_eq!(committee.quorum_count(), 2); // 60% of 3 = 1.8, ceil = 2
        assert_eq!(committee.approval_count(3), 3); // 66.7% of 3 = 2.0, ceil = 3
    }

    #[test]
    fn test_evaluation_stage_progression() {
        assert_eq!(
            EvaluationStageType::InitialScreening.next_stage(),
            Some(EvaluationStageType::LegalReview)
        );
        assert_eq!(EvaluationStageType::FinalVote.next_stage(), None);
    }

    #[test]
    fn test_surface_proposal_creation() {
        let surface_def = SurfaceDefinition {
            surface_id: "FDA-APPROVAL-2025".to_string(),
            name: "FDA Drug Approval - XYZ Pharma".to_string(),
            description: "Binary outcome on FDA approval decision".to_string(),
            category: SurfaceCategory::Regulatory,
            event_type: EventType::Binary {
                description: "Approved or Not Approved".to_string(),
            },
            resolution_mechanism: ResolutionMechanism::OfficialAnnouncement {
                source: "FDA.gov".to_string(),
                expected_format: "Press Release".to_string(),
            },
            intervals: vec![],
            edge_strikes: vec![
                EdgeStrikeDefinition {
                    strike_value: "APPROVED".to_string(),
                    description: "FDA grants approval".to_string(),
                    payout_condition: "Official FDA approval announcement".to_string(),
                },
                EdgeStrikeDefinition {
                    strike_value: "NOT_APPROVED".to_string(),
                    description: "FDA rejects or delays".to_string(),
                    payout_condition: "Complete response letter or rejection".to_string(),
                },
            ],
            expected_resolution: None,
            contract_specs: ContractSpecifications::default(),
        };

        let proposal = SurfaceProposal::new(
            "HEDGER-PHARMA-001",
            surface_def,
            "Hedge pipeline revenue risk from approval uncertainty".to_string(),
            "Low manipulation risk - FDA decisions are binary and public".to_string(),
            vec![DataSource {
                source_id: "FDA-OFFICIAL".to_string(),
                source_type: DataSourceType::GovernmentAPI,
                endpoint: Some("https://www.fda.gov/drugs".to_string()),
                reliability_score: 100,
                is_primary: true,
            }],
        );

        assert_eq!(proposal.proposed_by, "HEDGER-PHARMA-001");
        assert_eq!(proposal.status, ProposalStatus::Submitted);
        assert_eq!(
            proposal.surface_definition.category,
            SurfaceCategory::Regulatory
        );
    }

    fn interval(lower_bound: f64, upper_bound: f64) -> IntervalDefinition {
        IntervalDefinition {
            lower_bound,
            upper_bound,
            label: None,
        }
    }

    fn valid_surface() -> SurfaceDefinition {
        SurfaceDefinition {
            surface_id: "TEST-SURFACE".to_string(),
            name: "Test surface".to_string(),
            description: "A well-formed test surface".to_string(),
            category: SurfaceCategory::Macro,
            event_type: EventType::Scalar {
                min: 0.0,
                max: 100.0,
                unit: "bp".to_string(),
            },
            resolution_mechanism: ResolutionMechanism::OfficialAnnouncement {
                source: "Official release".to_string(),
                expected_format: "Press release".to_string(),
            },
            intervals: vec![interval(0.0, 25.0), interval(25.0, 50.0)],
            edge_strikes: vec![],
            expected_resolution: Some(chrono::Utc::now()),
            contract_specs: ContractSpecifications::default(),
        }
    }

    fn issues(surface: &SurfaceDefinition) -> Vec<SpecIssue> {
        surface
            .validate()
            .expect_err("expected an internally inconsistent definition")
    }

    fn fields(issues: &[SpecIssue]) -> Vec<&str> {
        issues.iter().map(|issue| issue.field.as_str()).collect()
    }

    fn codes(issues: &[SpecIssue]) -> Vec<SpecIssueCode> {
        issues.iter().map(|issue| issue.code).collect()
    }

    #[test]
    fn validate_accepts_well_formed_definition() {
        assert!(valid_surface().validate().is_ok());
    }

    #[test]
    fn validate_accepts_contiguous_ladder_in_any_order() {
        let mut surface = valid_surface();
        surface.intervals = vec![
            interval(50.0, 75.0),
            interval(0.0, 25.0),
            interval(25.0, 50.0),
            interval(75.0, 100.0),
        ];

        assert!(surface.validate().is_ok());
    }

    #[test]
    fn validate_reports_overlapping_interval_bounds() {
        let mut surface = valid_surface();
        surface.intervals = vec![interval(0.0, 25.0), interval(20.0, 50.0)];

        let issues = issues(&surface);
        assert_eq!(fields(&issues), vec!["intervals"]);
        assert_eq!(codes(&issues), vec![SpecIssueCode::IntervalOverlap]);
    }

    #[test]
    fn validate_reports_gapped_interval_bounds() {
        let mut surface = valid_surface();
        surface.intervals = vec![interval(0.0, 25.0), interval(30.0, 50.0)];

        let issues = issues(&surface);
        assert_eq!(fields(&issues), vec!["intervals"]);
        assert_eq!(codes(&issues), vec![SpecIssueCode::IntervalGap]);
    }

    #[test]
    fn validate_reports_interval_with_non_increasing_bounds() {
        for (lower, upper) in [(10.0, 10.0), (20.0, 10.0)] {
            let mut surface = valid_surface();
            surface.intervals = vec![interval(lower, upper)];

            let issues = issues(&surface);
            assert_eq!(fields(&issues), vec!["intervals[0].lower_bound"]);
            assert_eq!(codes(&issues), vec![SpecIssueCode::IntervalEmpty]);
        }
    }

    #[test]
    fn validate_reports_scalar_with_min_not_below_max() {
        for (min, max) in [(50.0, 50.0), (60.0, 50.0)] {
            let mut surface = valid_surface();
            surface.event_type = EventType::Scalar {
                min,
                max,
                unit: "bp".to_string(),
            };

            let issues = issues(&surface);
            assert_eq!(fields(&issues), vec!["event_type.scalar.min"]);
            assert_eq!(codes(&issues), vec![SpecIssueCode::ScalarRange]);
        }
    }

    #[test]
    fn validate_reports_categorical_with_fewer_than_two_options() {
        let mut surface = valid_surface();
        surface.event_type = EventType::Categorical {
            options: vec!["only".to_string()],
        };

        let issues = issues(&surface);
        assert_eq!(fields(&issues), vec!["event_type.categorical.options"]);
        assert_eq!(codes(&issues), vec![SpecIssueCode::TooFewOptions]);
    }

    #[test]
    fn validate_reports_duplicate_categorical_options() {
        let mut surface = valid_surface();
        surface.event_type = EventType::Categorical {
            options: vec!["up".to_string(), "down".to_string(), "up".to_string()],
        };

        let issues = issues(&surface);
        assert_eq!(fields(&issues), vec!["event_type.categorical.options"]);
        assert_eq!(codes(&issues), vec![SpecIssueCode::DuplicateOption]);
    }

    #[test]
    fn validate_reports_consensus_threshold_outside_range() {
        for threshold in [0.0, 0.5, 1.01] {
            let mut surface = valid_surface();
            surface.resolution_mechanism = ResolutionMechanism::MultiSource {
                sources: vec!["A".to_string(), "B".to_string()],
                consensus_threshold: threshold,
            };

            let issues = issues(&surface);
            assert_eq!(
                fields(&issues),
                vec!["resolution_mechanism.multisource.consensus_threshold"]
            );
            assert_eq!(codes(&issues), vec![SpecIssueCode::ConsensusThreshold]);
        }
    }

    #[test]
    fn validate_accepts_upper_consensus_threshold_boundary() {
        let mut surface = valid_surface();
        surface.resolution_mechanism = ResolutionMechanism::MultiSource {
            sources: vec!["A".to_string(), "B".to_string()],
            consensus_threshold: 1.0,
        };

        assert!(surface.validate().is_ok());
    }

    #[test]
    fn validate_reports_multisource_with_fewer_than_two_sources() {
        let mut surface = valid_surface();
        surface.resolution_mechanism = ResolutionMechanism::MultiSource {
            sources: vec!["only".to_string()],
            consensus_threshold: 0.75,
        };

        let issues = issues(&surface);
        assert_eq!(
            fields(&issues),
            vec!["resolution_mechanism.multisource.sources"]
        );
        assert_eq!(codes(&issues), vec![SpecIssueCode::TooFewSources]);
    }

    #[test]
    fn validate_reports_date_based_with_earliest_not_before_latest() {
        let latest = chrono::Utc::now();
        let earliest = latest + chrono::Duration::days(1);
        for (earliest, latest) in [(latest, latest), (earliest, latest)] {
            let mut surface = valid_surface();
            surface.event_type = EventType::DateBased { earliest, latest };

            let issues = issues(&surface);
            assert_eq!(fields(&issues), vec!["event_type.date_based.earliest"]);
            assert_eq!(codes(&issues), vec![SpecIssueCode::DateRange]);
        }
    }

    #[test]
    fn validate_reports_missing_expected_resolution() {
        let mut surface = valid_surface();
        surface.expected_resolution = None;

        let issues = issues(&surface);
        assert_eq!(fields(&issues), vec!["expected_resolution"]);
        assert_eq!(codes(&issues), vec![SpecIssueCode::MissingResolution]);
    }

    #[test]
    fn validate_accepts_valid_categorical_date_based_and_multisource_definitions() {
        let mut surface = valid_surface();
        surface.event_type = EventType::Categorical {
            options: vec!["up".to_string(), "down".to_string()],
        };
        surface.resolution_mechanism = ResolutionMechanism::MultiSource {
            sources: vec!["A".to_string(), "B".to_string()],
            consensus_threshold: 0.75,
        };
        assert!(surface.validate().is_ok());

        let later = chrono::Utc::now() + chrono::Duration::days(1);
        surface.event_type = EventType::DateBased {
            earliest: chrono::Utc::now(),
            latest: later,
        };
        assert!(surface.validate().is_ok());
    }

    #[test]
    fn validate_reports_every_problem_not_just_the_first() {
        let mut surface = valid_surface();
        surface.event_type = EventType::Scalar {
            min: 60.0,
            max: 50.0,
            unit: "bp".to_string(),
        };
        surface.resolution_mechanism = ResolutionMechanism::MultiSource {
            sources: vec!["only".to_string()],
            consensus_threshold: 0.25,
        };
        surface.intervals = vec![interval(20.0, 10.0)];
        surface.expected_resolution = None;

        let issues = issues(&surface);
        assert_eq!(issues.len(), 5);
        assert_eq!(
            fields(&issues),
            vec![
                "event_type.scalar.min",
                "resolution_mechanism.multisource.consensus_threshold",
                "resolution_mechanism.multisource.sources",
                "intervals[0].lower_bound",
                "expected_resolution",
            ]
        );
        assert_eq!(
            codes(&issues),
            vec![
                SpecIssueCode::ScalarRange,
                SpecIssueCode::ConsensusThreshold,
                SpecIssueCode::TooFewSources,
                SpecIssueCode::IntervalEmpty,
                SpecIssueCode::MissingResolution,
            ]
        );
    }

    #[test]
    fn spec_issue_codes_have_stable_snake_case_names() {
        for (code, expected) in [
            (SpecIssueCode::IntervalOverlap, "interval_overlap"),
            (SpecIssueCode::IntervalGap, "interval_gap"),
            (SpecIssueCode::IntervalEmpty, "interval_empty"),
            (SpecIssueCode::ScalarRange, "scalar_range"),
            (SpecIssueCode::DateRange, "date_range"),
            (SpecIssueCode::TooFewOptions, "too_few_options"),
            (SpecIssueCode::DuplicateOption, "duplicate_option"),
            (SpecIssueCode::ConsensusThreshold, "consensus_threshold"),
            (SpecIssueCode::TooFewSources, "too_few_sources"),
            (SpecIssueCode::MissingResolution, "missing_resolution"),
            (SpecIssueCode::NonFinite, "non_finite"),
        ] {
            assert_eq!(code.as_str(), expected);
        }
    }

    #[test]
    fn validate_rejects_non_finite_scalar_bounds() {
        for (min, max, field) in [
            (f64::NAN, 100.0, "event_type.scalar.min"),
            (0.0, f64::NAN, "event_type.scalar.max"),
            (f64::INFINITY, 100.0, "event_type.scalar.min"),
            (0.0, f64::NEG_INFINITY, "event_type.scalar.max"),
        ] {
            let mut surface = valid_surface();
            surface.event_type = EventType::Scalar {
                min,
                max,
                unit: "bp".to_string(),
            };

            let issues = issues(&surface);
            assert_eq!(fields(&issues), vec![field]);
            assert_eq!(codes(&issues), vec![SpecIssueCode::NonFinite]);
        }
    }

    #[test]
    fn validate_rejects_non_finite_interval_bounds() {
        for (lower, upper, field) in [
            (f64::NAN, 25.0, "intervals[0].lower_bound"),
            (0.0, f64::NAN, "intervals[0].upper_bound"),
            (f64::INFINITY, 25.0, "intervals[0].lower_bound"),
            (0.0, f64::NEG_INFINITY, "intervals[0].upper_bound"),
        ] {
            let mut surface = valid_surface();
            surface.intervals = vec![interval(lower, upper)];

            let issues = issues(&surface);
            assert_eq!(fields(&issues), vec![field]);
            assert_eq!(codes(&issues), vec![SpecIssueCode::NonFinite]);
        }
    }

    #[test]
    fn validate_rejects_non_finite_consensus_threshold() {
        for threshold in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut surface = valid_surface();
            surface.resolution_mechanism = ResolutionMechanism::MultiSource {
                sources: vec!["A".to_string(), "B".to_string()],
                consensus_threshold: threshold,
            };

            let issues = issues(&surface);
            assert_eq!(
                fields(&issues),
                vec!["resolution_mechanism.multisource.consensus_threshold"]
            );
            assert_eq!(codes(&issues), vec![SpecIssueCode::NonFinite]);
        }
    }
}

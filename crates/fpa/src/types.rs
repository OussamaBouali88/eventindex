//! FP&A Integration Types
//!
//! Core data structures for forecasting, planning, and analysis integration.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A forecasting scenario for budget analysis
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForecastingScenario {
    /// Unique scenario identifier
    pub scenario_id: Uuid,
    /// Scenario name
    pub name: String,
    /// Description
    pub description: String,
    /// Budget assumptions
    pub budget_assumptions: BudgetAssumptions,
    /// Risk factors to model
    pub risk_factors: Vec<RiskFactor>,
    /// Timeline expectations
    pub timeline_expectations: TimelineExpectations,
    /// Proposed hedging strategy
    pub hedging_strategy: HedgingStrategy,
    /// Creation timestamp
    pub created_at: DateTime<Utc>,
    /// Last modified
    pub updated_at: DateTime<Utc>,
}

/// Budget assumptions for scenario modeling
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetAssumptions {
    /// Fiscal year
    pub fiscal_year: i32,
    /// Base revenue projection
    pub base_revenue: f64,
    /// Base cost projection
    pub base_costs: f64,
    /// Expected margin
    pub expected_margin: f64,
    /// Currency (USD, EUR, etc.)
    pub currency: String,
    /// Key assumptions
    pub assumptions: Vec<Assumption>,
}

impl BudgetAssumptions {
    /// Budgeted outcome for the period: `base_revenue - base_costs`.
    ///
    /// This is the threshold `ScenarioResult::prob_miss_budget` is measured
    /// against, for both the hedged and the unhedged case. It can be negative
    /// (a budgeted loss).
    pub fn budget(&self) -> f64 {
        self.base_revenue - self.base_costs
    }
}

/// A single budget assumption
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Assumption {
    /// Assumption name
    pub name: String,
    /// Assumption category
    pub category: AssumptionCategory,
    /// Base value
    pub base_value: f64,
    /// Optimistic value
    pub optimistic_value: f64,
    /// Pessimistic value
    pub pessimistic_value: f64,
    /// Probability distribution
    pub distribution: Distribution,
}

/// Assumption categories
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssumptionCategory {
    Revenue,
    Cost,
    Volume,
    Price,
    Timing,
    Regulatory,
    Market,
}

/// Probability distribution for Monte Carlo
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Distribution {
    /// Normal distribution with mean and std dev
    Normal { mean: f64, std_dev: f64 },
    /// Triangular distribution (min, mode, max)
    Triangular { min: f64, mode: f64, max: f64 },
    /// Uniform distribution
    Uniform { min: f64, max: f64 },
    /// Log-normal distribution
    LogNormal { mean: f64, std_dev: f64 },
    /// Beta distribution (for probabilities)
    Beta { alpha: f64, beta: f64 },
    /// Fixed value (no uncertainty)
    Fixed { value: f64 },
}

/// Risk factor for scenario modeling
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskFactor {
    /// Risk factor ID
    pub id: Uuid,
    /// Risk factor name
    pub name: String,
    /// Risk category
    pub category: RiskCategory,
    /// Associated surface (if any)
    pub surface_id: Option<String>,
    /// Base probability of occurrence
    pub probability: f64,
    /// Impact if occurs (in budget currency)
    pub impact: f64,
    /// Impact distribution
    pub impact_distribution: Distribution,
    /// Correlation with other factors
    pub correlations: Vec<RiskCorrelation>,
    /// Can be hedged via EventIndex
    pub hedgeable: bool,
    /// Hedge effectiveness if hedged
    pub hedge_effectiveness: Option<f64>,
}

/// Risk categories
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskCategory {
    Regulatory,
    Market,
    Operational,
    Financial,
    Strategic,
    Compliance,
    Technology,
    Weather,
    Geopolitical,
}

/// Correlation between risk factors
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskCorrelation {
    /// Other risk factor ID
    pub other_factor_id: Uuid,
    /// Correlation coefficient (-1 to 1)
    pub correlation: f64,
}

/// Timeline expectations for planning
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineExpectations {
    /// Key milestones
    pub milestones: Vec<Milestone>,
    /// Expected event dates
    pub expected_events: Vec<ExpectedEvent>,
    /// Planning horizon (months)
    pub planning_horizon_months: i32,
}

/// A planning milestone
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Milestone {
    /// Milestone ID
    pub id: Uuid,
    /// Name
    pub name: String,
    /// Expected date
    pub expected_date: DateTime<Utc>,
    /// Date variance (days, 95% confidence)
    pub date_variance_days: i32,
    /// Budget impact if delayed
    pub delay_impact_per_day: f64,
    /// Associated surface
    pub surface_id: Option<String>,
}

/// An expected event for planning
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpectedEvent {
    /// Event ID
    pub id: Uuid,
    /// Event name
    pub name: String,
    /// Event type
    pub event_type: EventType,
    /// Expected date
    pub expected_date: DateTime<Utc>,
    /// Probability of occurring on time
    pub on_time_probability: f64,
    /// Budget impact
    pub budget_impact: f64,
    /// Associated surface
    pub surface_id: Option<String>,
}

/// Event types for planning
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventType {
    RegulatoryDecision,
    ProductLaunch,
    ContractRenewal,
    InfrastructureProject,
    MacroDataRelease,
    CompetitorAction,
    PolicyChange,
}

/// Hedging strategy for a scenario
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgingStrategy {
    /// Strategy name
    pub name: String,
    /// Target hedge ratio
    pub target_hedge_ratio: f64,
    /// Maximum hedge cost (as % of exposure)
    pub max_hedge_cost_pct: f64,
    /// Hedge positions
    pub positions: Vec<HedgePosition>,
    /// Rebalancing frequency
    pub rebalance_frequency: RebalanceFrequency,
}

/// A hedge position in the strategy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgePosition {
    /// Surface ID
    pub surface_id: String,
    /// Target position size
    pub target_size: i64,
    /// Risk factor being hedged
    pub hedged_risk_factor_id: Uuid,
    /// Expected hedge effectiveness
    pub effectiveness: f64,
    /// Estimated cost
    pub estimated_cost: f64,
}

/// Rebalancing frequency
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RebalanceFrequency {
    Daily,
    Weekly,
    Monthly,
    Quarterly,
    EventDriven,
}

/// Result of scenario analysis
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioAnalysis {
    /// Scenario ID
    pub scenario_id: Uuid,
    /// Base case (unhedged) result
    pub base_case: ScenarioResult,
    /// Hedged case result
    pub hedged_case: ScenarioResult,
    /// Variance reduction achieved
    pub variance_reduction: f64,
    /// Cost-benefit analysis
    pub cost_benefit: CostBenefitAnalysis,
    /// Monte Carlo statistics
    pub monte_carlo_stats: MonteCarloStats,
    /// Calculation timestamp
    pub calculated_at: DateTime<Utc>,
}

/// Result of a single scenario run
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioResult {
    /// Expected value
    pub expected_value: f64,
    /// Standard deviation
    pub std_deviation: f64,
    /// 5th percentile (downside risk)
    pub percentile_5: f64,
    /// 25th percentile
    pub percentile_25: f64,
    /// Median (50th percentile)
    pub median: f64,
    /// 75th percentile
    pub percentile_75: f64,
    /// 95th percentile
    pub percentile_95: f64,
    /// Value at Risk (95%), measured from this case's own expected value:
    /// `expected_value - percentile_5`.
    pub var_95: f64,
    /// Conditional VaR (expected shortfall, 95%), measured from this case's own
    /// expected value: `expected_value` minus the mean of the worst 5% of paths.
    pub cvar_95: f64,
    /// Probability of missing budget: the share of paths strictly below the
    /// budget, `base_revenue - base_costs` (see [`BudgetAssumptions::budget`]).
    /// The hedged and unhedged cases use the same threshold.
    pub prob_miss_budget: f64,
}

/// Cost-benefit analysis for hedging
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostBenefitAnalysis {
    /// Total hedge cost
    pub total_hedge_cost: f64,
    /// Expected loss reduction
    pub expected_loss_reduction: f64,
    /// VaR reduction
    pub var_reduction: f64,
    /// Net benefit (loss reduction - cost)
    pub net_benefit: f64,
    /// Cost per unit of risk reduction
    pub cost_per_risk_unit: f64,
    /// Return on hedge (benefit / cost)
    pub return_on_hedge: f64,
    /// Break-even probability
    pub break_even_probability: f64,
}

/// Monte Carlo simulation statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonteCarloStats {
    /// Number of simulations run
    pub num_simulations: u32,
    /// Convergence achieved
    pub converged: bool,
    /// Standard error of mean
    pub std_error: f64,
    /// Execution time (milliseconds)
    pub execution_time_ms: u64,
}

/// What-if analysis request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatIfRequest {
    /// Base scenario ID
    pub base_scenario_id: Uuid,
    /// Parameter changes
    pub parameter_changes: Vec<ParameterChange>,
}

/// A parameter change for what-if analysis
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterChange {
    /// Parameter path (e.g., "risk_factors.0.probability")
    pub path: String,
    /// New value
    pub new_value: f64,
}

/// What-if analysis result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatIfResult {
    /// Request that generated this result
    pub request: WhatIfRequest,
    /// Original scenario result
    pub original: ScenarioAnalysis,
    /// Modified scenario result
    pub modified: ScenarioAnalysis,
    /// Sensitivity (change in output / change in input)
    pub sensitivity: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_distribution_serialization() {
        let dist = Distribution::Normal {
            mean: 100.0,
            std_dev: 15.0,
        };
        let json = serde_json::to_string(&dist).unwrap();
        assert!(json.contains("Normal"));

        let parsed: Distribution = serde_json::from_str(&json).unwrap();
        match parsed {
            Distribution::Normal { mean, std_dev } => {
                assert_eq!(mean, 100.0);
                assert_eq!(std_dev, 15.0);
            }
            _ => panic!("Wrong distribution type"),
        }
    }

    #[test]
    fn test_risk_category() {
        let cat = RiskCategory::Regulatory;
        let json = serde_json::to_string(&cat).unwrap();
        assert_eq!(json, "\"Regulatory\"");
    }

    #[test]
    fn test_scenario_result_creation() {
        let result = ScenarioResult {
            expected_value: 1_000_000.0,
            std_deviation: 150_000.0,
            percentile_5: 700_000.0,
            percentile_25: 850_000.0,
            median: 1_000_000.0,
            percentile_75: 1_150_000.0,
            percentile_95: 1_300_000.0,
            var_95: 300_000.0,
            cvar_95: 350_000.0,
            prob_miss_budget: 0.15,
        };

        assert!(result.var_95 > 0.0);
        assert!(result.prob_miss_budget < 1.0);
    }
}

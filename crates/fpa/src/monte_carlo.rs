//! Monte Carlo Simulation Engine
//!
//! Provides Monte Carlo simulation for scenario analysis and risk modeling.

use chrono::Utc;
use rand::distributions::{Distribution as RandDist, Uniform};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::time::Instant;

use crate::types::*;

/// Monte Carlo simulation engine
pub struct MonteCarloEngine {
    /// Number of simulations to run
    num_simulations: u32,
    /// Random seed (for reproducibility)
    seed: Option<u64>,
    /// Convergence threshold
    convergence_threshold: f64,
}

impl Default for MonteCarloEngine {
    fn default() -> Self {
        Self {
            num_simulations: 10_000,
            seed: None,
            convergence_threshold: 0.001,
        }
    }
}

impl MonteCarloEngine {
    /// Create a new engine with custom settings
    pub fn new(num_simulations: u32) -> Self {
        Self {
            num_simulations,
            ..Default::default()
        }
    }

    /// Set seed for reproducibility
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = Some(seed);
        self
    }

    /// Set convergence threshold
    pub fn with_convergence_threshold(mut self, threshold: f64) -> Self {
        self.convergence_threshold = threshold;
        self
    }

    /// Run simulation for a scenario
    pub fn simulate(&self, scenario: &ForecastingScenario) -> ScenarioAnalysis {
        let start = Instant::now();

        // Both cases are measured against the same budget threshold.
        let budget = scenario.budget_assumptions.budget();

        // Run unhedged simulation
        let base_outcomes = self.run_simulation(scenario, false);
        let base_case = self.compute_result(&base_outcomes, budget);

        // Run hedged simulation
        let hedged_outcomes = self.run_simulation(scenario, true);
        let hedged_case = self.compute_result(&hedged_outcomes, budget);

        // Calculate variance reduction
        let variance_reduction = if base_case.std_deviation > 0.0 {
            1.0 - (hedged_case.std_deviation / base_case.std_deviation)
        } else {
            0.0
        };

        // Cost-benefit analysis
        let cost_benefit = self.calculate_cost_benefit(scenario, &base_case, &hedged_case);

        let execution_time_ms = start.elapsed().as_millis() as u64;
        let converged = self.check_convergence(&base_outcomes);

        ScenarioAnalysis {
            scenario_id: scenario.scenario_id,
            base_case,
            hedged_case,
            variance_reduction,
            cost_benefit,
            monte_carlo_stats: MonteCarloStats {
                num_simulations: self.num_simulations,
                converged,
                std_error: self.calculate_std_error(&base_outcomes),
                execution_time_ms,
            },
            calculated_at: Utc::now(),
        }
    }

    /// Run the simulation iterations
    fn run_simulation(&self, scenario: &ForecastingScenario, apply_hedges: bool) -> Vec<f64> {
        let mut rng = match self.seed {
            Some(seed) => StdRng::seed_from_u64(seed),
            None => StdRng::from_entropy(),
        };

        let mut outcomes = Vec::with_capacity(self.num_simulations as usize);

        for _ in 0..self.num_simulations {
            let outcome = self.simulate_single_path(scenario, apply_hedges, &mut rng);
            outcomes.push(outcome);
        }

        outcomes
    }

    /// Simulate a single path through the scenario
    fn simulate_single_path(
        &self,
        scenario: &ForecastingScenario,
        apply_hedges: bool,
        rng: &mut StdRng,
    ) -> f64 {
        let assumptions = &scenario.budget_assumptions;

        // Start with base case
        let mut total_value = assumptions.base_revenue - assumptions.base_costs;

        // Apply assumption variations
        for assumption in &assumptions.assumptions {
            let variation = self.sample_distribution(&assumption.distribution, rng);
            let impact = match assumption.category {
                AssumptionCategory::Revenue => variation - assumption.base_value,
                AssumptionCategory::Cost => assumption.base_value - variation,
                AssumptionCategory::Volume => {
                    (variation / assumption.base_value - 1.0) * assumptions.base_revenue * 0.5
                }
                AssumptionCategory::Price => {
                    (variation / assumption.base_value - 1.0) * assumptions.base_revenue * 0.3
                }
                _ => (variation - assumption.base_value) * 1000.0, // Generic scaling
            };
            total_value += impact;
        }

        // Apply risk factors
        for risk in &scenario.risk_factors {
            // Determine if risk occurs
            let occurs = rng.gen::<f64>() < risk.probability;

            if occurs {
                // Sample impact from distribution
                let impact = self.sample_distribution(&risk.impact_distribution, rng);

                if apply_hedges && risk.hedgeable {
                    // Apply hedge effectiveness
                    let hedge_effectiveness = risk.hedge_effectiveness.unwrap_or(0.8);
                    let hedged_impact = impact * (1.0 - hedge_effectiveness);
                    total_value -= hedged_impact;
                } else {
                    total_value -= impact;
                }
            }
        }

        // Apply timing variations from milestones
        for milestone in &scenario.timeline_expectations.milestones {
            // Sample delay in days
            let delay_days = self.sample_delay(milestone.date_variance_days, rng);
            if delay_days > 0 {
                let delay_cost = delay_days as f64 * milestone.delay_impact_per_day;
                total_value -= delay_cost;
            }
        }

        total_value
    }

    /// Sample from a distribution
    fn sample_distribution(&self, dist: &Distribution, rng: &mut StdRng) -> f64 {
        match dist {
            Distribution::Normal { mean, std_dev } => {
                // Box-Muller transform for normal distribution
                let u1: f64 = rng.gen();
                let u2: f64 = rng.gen();
                let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                mean + std_dev * z
            }
            Distribution::Triangular { min, mode, max } => {
                let u: f64 = rng.gen();
                let fc = (mode - min) / (max - min);
                if u < fc {
                    min + ((u * (max - min) * (mode - min)).sqrt())
                } else {
                    max - (((1.0 - u) * (max - min) * (max - mode)).sqrt())
                }
            }
            Distribution::Uniform { min, max } => {
                let uniform = Uniform::new(*min, *max);
                uniform.sample(rng)
            }
            Distribution::LogNormal { mean, std_dev } => {
                // Sample from normal, then exponentiate
                let u1: f64 = rng.gen();
                let u2: f64 = rng.gen();
                let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
                (mean + std_dev * z).exp()
            }
            Distribution::Beta { alpha, beta } => {
                // Simple beta sampling using gamma ratio
                self.sample_beta(*alpha, *beta, rng)
            }
            Distribution::Fixed { value } => *value,
        }
    }

    /// Sample from beta distribution using gamma ratio method
    fn sample_beta(&self, alpha: f64, beta: f64, rng: &mut StdRng) -> f64 {
        let x = self.sample_gamma(alpha, rng);
        let y = self.sample_gamma(beta, rng);
        x / (x + y)
    }

    /// Sample from gamma distribution (simplified)
    fn sample_gamma(&self, shape: f64, rng: &mut StdRng) -> f64 {
        if shape < 1.0 {
            // Ahrens-Dieter method for shape < 1
            let u: f64 = rng.gen();
            self.sample_gamma(1.0 + shape, rng) * u.powf(1.0 / shape)
        } else {
            // Marsaglia and Tsang's method
            let d = shape - 1.0 / 3.0;
            let c = 1.0 / (9.0 * d).sqrt();
            loop {
                let x: f64 = {
                    let u1: f64 = rng.gen();
                    let u2: f64 = rng.gen();
                    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
                };
                let v = (1.0 + c * x).powi(3);
                if v > 0.0 {
                    let u: f64 = rng.gen();
                    if u < 1.0 - 0.0331 * x.powi(4)
                        || u.ln() < 0.5 * x.powi(2) + d * (1.0 - v + v.ln())
                    {
                        return d * v;
                    }
                }
            }
        }
    }

    /// Sample delay in days (truncated normal)
    fn sample_delay(&self, variance_days: i32, rng: &mut StdRng) -> i32 {
        let u1: f64 = rng.gen();
        let u2: f64 = rng.gen();
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
        let delay = z * (variance_days as f64 / 2.0); // 95% within variance
        delay.max(0.0) as i32
    }

    /// Compute result statistics from outcomes.
    ///
    /// `var_95` and `cvar_95` are measured from the mean of `outcomes`;
    /// `prob_miss_budget` is the share of outcomes strictly below `budget`.
    fn compute_result(&self, outcomes: &[f64], budget: f64) -> ScenarioResult {
        let n = outcomes.len() as f64;
        if n == 0.0 {
            return ScenarioResult {
                expected_value: 0.0,
                std_deviation: 0.0,
                percentile_5: 0.0,
                percentile_25: 0.0,
                median: 0.0,
                percentile_75: 0.0,
                percentile_95: 0.0,
                var_95: 0.0,
                cvar_95: 0.0,
                prob_miss_budget: 0.0,
            };
        }

        let mut sorted = outcomes.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

        let mean: f64 = outcomes.iter().sum::<f64>() / n;
        let variance: f64 = outcomes.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
        let std_dev = variance.sqrt();

        let percentile = |p: f64| -> f64 {
            let idx = ((n - 1.0) * p) as usize;
            sorted[idx.min(sorted.len() - 1)]
        };

        let p5 = percentile(0.05);
        let p25 = percentile(0.25);
        let p50 = percentile(0.50);
        let p75 = percentile(0.75);
        let p95 = percentile(0.95);

        // VaR at 95% (loss that is exceeded 5% of the time)
        let var_95 = mean - p5;

        // CVaR (expected shortfall) - average of worst 5%
        let cutoff_idx = (n * 0.05) as usize;
        let cvar_95 = if cutoff_idx > 0 {
            mean - sorted[..cutoff_idx].iter().sum::<f64>() / cutoff_idx as f64
        } else {
            var_95
        };

        // Probability of missing budget: share of paths strictly below the budget.
        let prob_miss = outcomes.iter().filter(|&&x| x < budget).count() as f64 / n;

        ScenarioResult {
            expected_value: mean,
            std_deviation: std_dev,
            percentile_5: p5,
            percentile_25: p25,
            median: p50,
            percentile_75: p75,
            percentile_95: p95,
            var_95,
            cvar_95,
            prob_miss_budget: prob_miss,
        }
    }

    /// Calculate cost-benefit analysis
    fn calculate_cost_benefit(
        &self,
        scenario: &ForecastingScenario,
        base_case: &ScenarioResult,
        hedged_case: &ScenarioResult,
    ) -> CostBenefitAnalysis {
        // Calculate total hedge cost
        let total_hedge_cost: f64 = scenario
            .hedging_strategy
            .positions
            .iter()
            .map(|p| p.estimated_cost)
            .sum();

        // Expected loss reduction (improvement in expected value)
        let expected_loss_reduction = hedged_case.expected_value - base_case.expected_value;

        // VaR reduction
        let var_reduction = base_case.var_95 - hedged_case.var_95;

        // Net benefit
        let net_benefit = expected_loss_reduction - total_hedge_cost;

        // Cost per unit of risk reduction
        let risk_reduction = base_case.std_deviation - hedged_case.std_deviation;
        let cost_per_risk_unit = if risk_reduction > 0.0 {
            total_hedge_cost / risk_reduction
        } else {
            f64::INFINITY
        };

        // Return on hedge
        let return_on_hedge = if total_hedge_cost > 0.0 {
            net_benefit / total_hedge_cost
        } else {
            f64::INFINITY
        };

        // Break-even probability (probability at which hedging pays off)
        let avg_impact: f64 = scenario
            .risk_factors
            .iter()
            .filter(|r| r.hedgeable)
            .map(|r| r.impact * r.hedge_effectiveness.unwrap_or(0.8))
            .sum();

        let break_even_probability = if avg_impact > 0.0 {
            total_hedge_cost / avg_impact
        } else {
            1.0
        };

        CostBenefitAnalysis {
            total_hedge_cost,
            expected_loss_reduction,
            var_reduction,
            net_benefit,
            cost_per_risk_unit,
            return_on_hedge,
            break_even_probability: break_even_probability.min(1.0),
        }
    }

    /// Check if simulation has converged
    fn check_convergence(&self, outcomes: &[f64]) -> bool {
        if outcomes.len() < 1000 {
            return false;
        }

        // Check if running mean is stable
        let n = outcomes.len();
        let last_quarter = &outcomes[n * 3 / 4..];
        let first_quarter = &outcomes[..n / 4];

        let mean_last: f64 = last_quarter.iter().sum::<f64>() / last_quarter.len() as f64;
        let mean_first: f64 = first_quarter.iter().sum::<f64>() / first_quarter.len() as f64;

        let overall_mean: f64 = outcomes.iter().sum::<f64>() / n as f64;

        let relative_diff = ((mean_last - mean_first) / overall_mean).abs();
        relative_diff < self.convergence_threshold
    }

    /// Calculate standard error of the mean
    fn calculate_std_error(&self, outcomes: &[f64]) -> f64 {
        let n = outcomes.len() as f64;
        if n < 2.0 {
            return 0.0;
        }

        let mean: f64 = outcomes.iter().sum::<f64>() / n;
        let variance: f64 = outcomes.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);

        variance.sqrt() / n.sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn create_test_scenario() -> ForecastingScenario {
        ForecastingScenario {
            scenario_id: Uuid::new_v4(),
            name: "Test Scenario".to_string(),
            description: "Test scenario for Monte Carlo".to_string(),
            budget_assumptions: BudgetAssumptions {
                fiscal_year: 2024,
                base_revenue: 10_000_000.0,
                base_costs: 8_000_000.0,
                expected_margin: 0.20,
                currency: "USD".to_string(),
                assumptions: vec![Assumption {
                    name: "Revenue Growth".to_string(),
                    category: AssumptionCategory::Revenue,
                    base_value: 10_000_000.0,
                    optimistic_value: 11_000_000.0,
                    pessimistic_value: 9_000_000.0,
                    distribution: Distribution::Normal {
                        mean: 10_000_000.0,
                        std_dev: 500_000.0,
                    },
                }],
            },
            risk_factors: vec![RiskFactor {
                id: Uuid::new_v4(),
                name: "Regulatory Delay".to_string(),
                category: RiskCategory::Regulatory,
                surface_id: Some("FDA-DRUG-001".to_string()),
                probability: 0.3,
                impact: 500_000.0,
                impact_distribution: Distribution::Triangular {
                    min: 200_000.0,
                    mode: 500_000.0,
                    max: 1_000_000.0,
                },
                correlations: vec![],
                hedgeable: true,
                hedge_effectiveness: Some(0.8),
            }],
            timeline_expectations: TimelineExpectations {
                milestones: vec![Milestone {
                    id: Uuid::new_v4(),
                    name: "Product Launch".to_string(),
                    expected_date: Utc::now(),
                    date_variance_days: 30,
                    delay_impact_per_day: 10_000.0,
                    surface_id: None,
                }],
                expected_events: vec![],
                planning_horizon_months: 12,
            },
            hedging_strategy: HedgingStrategy {
                name: "Full Hedge".to_string(),
                target_hedge_ratio: 0.8,
                max_hedge_cost_pct: 0.05,
                positions: vec![HedgePosition {
                    surface_id: "FDA-DRUG-001".to_string(),
                    target_size: 1000,
                    hedged_risk_factor_id: Uuid::new_v4(),
                    effectiveness: 0.8,
                    estimated_cost: 50_000.0,
                }],
                rebalance_frequency: RebalanceFrequency::Monthly,
            },
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn test_monte_carlo_simulation() {
        let engine = MonteCarloEngine::new(1000).with_seed(42);
        let scenario = create_test_scenario();

        let analysis = engine.simulate(&scenario);

        assert_eq!(analysis.scenario_id, scenario.scenario_id);
        assert!(analysis.base_case.expected_value > 0.0);
        assert!(analysis.hedged_case.expected_value > 0.0);
        assert!(analysis.monte_carlo_stats.num_simulations == 1000);
    }

    #[test]
    fn test_variance_reduction() {
        let engine = MonteCarloEngine::new(5000).with_seed(42);
        let scenario = create_test_scenario();

        let analysis = engine.simulate(&scenario);

        // Hedging should reduce variance
        assert!(analysis.hedged_case.std_deviation <= analysis.base_case.std_deviation);
        assert!(analysis.variance_reduction >= 0.0);
    }

    #[test]
    fn test_distribution_sampling() {
        let engine = MonteCarloEngine::default();
        let mut rng = StdRng::seed_from_u64(42);

        // Normal distribution
        let normal = Distribution::Normal {
            mean: 100.0,
            std_dev: 10.0,
        };
        let samples: Vec<f64> = (0..1000)
            .map(|_| engine.sample_distribution(&normal, &mut rng))
            .collect();
        let mean: f64 = samples.iter().sum::<f64>() / 1000.0;
        assert!((mean - 100.0).abs() < 2.0); // Within 2 std errors

        // Uniform distribution
        let uniform = Distribution::Uniform {
            min: 0.0,
            max: 100.0,
        };
        let samples: Vec<f64> = (0..1000)
            .map(|_| engine.sample_distribution(&uniform, &mut rng))
            .collect();
        assert!(samples.iter().all(|&x| (0.0..=100.0).contains(&x)));

        // Fixed distribution
        let fixed = Distribution::Fixed { value: 42.0 };
        let sample = engine.sample_distribution(&fixed, &mut rng);
        assert_eq!(sample, 42.0);
    }

    #[test]
    fn test_cost_benefit_analysis() {
        let engine = MonteCarloEngine::new(1000).with_seed(42);
        let scenario = create_test_scenario();

        let analysis = engine.simulate(&scenario);

        assert!(analysis.cost_benefit.total_hedge_cost > 0.0);
        assert!(analysis.cost_benefit.break_even_probability <= 1.0);
        assert!(analysis.cost_benefit.break_even_probability >= 0.0);
    }

    #[test]
    fn test_reproducibility_with_seed() {
        let scenario = create_test_scenario();

        let engine1 = MonteCarloEngine::new(1000).with_seed(12345);
        let analysis1 = engine1.simulate(&scenario);

        let engine2 = MonteCarloEngine::new(1000).with_seed(12345);
        let analysis2 = engine2.simulate(&scenario);

        assert_eq!(
            analysis1.base_case.expected_value,
            analysis2.base_case.expected_value
        );
        assert_eq!(
            analysis1.hedged_case.expected_value,
            analysis2.hedged_case.expected_value
        );
    }

    /// Scenario with no assumptions or milestones and fixed-impact event risks,
    /// so every path is the budget minus the events that occurred.
    fn event_scenario(
        base_revenue: f64,
        base_costs: f64,
        risks: &[(f64, f64, Option<f64>)],
    ) -> ForecastingScenario {
        let mut scenario = create_test_scenario();
        scenario.budget_assumptions.base_revenue = base_revenue;
        scenario.budget_assumptions.base_costs = base_costs;
        scenario.budget_assumptions.assumptions = vec![];
        scenario.timeline_expectations.milestones = vec![];
        scenario.risk_factors = risks
            .iter()
            .map(|&(probability, impact, hedge_effectiveness)| RiskFactor {
                id: Uuid::new_v4(),
                name: "Event".to_string(),
                category: RiskCategory::Regulatory,
                surface_id: None,
                probability,
                impact,
                impact_distribution: Distribution::Fixed { value: impact },
                correlations: vec![],
                hedgeable: hedge_effectiveness.is_some(),
                hedge_effectiveness,
            })
            .collect();
        scenario
    }

    #[test]
    fn test_prob_miss_budget_is_measured_against_budget() {
        // Budget 20M; a 0.5 chance of a 1M shortfall puts about half the paths below
        // it, even though every path is within 10% of the mean.
        let scenario = event_scenario(120_000_000.0, 100_000_000.0, &[(0.5, 1_000_000.0, None)]);
        let analysis = MonteCarloEngine::new(10_000)
            .with_seed(42)
            .simulate(&scenario);

        let base = &analysis.base_case;
        assert!((base.prob_miss_budget - 0.5).abs() < 0.03, "{base:?}");
        // With no hedges both cases are identical, threshold included.
        assert_eq!(base.prob_miss_budget, analysis.hedged_case.prob_miss_budget);
    }

    #[test]
    fn test_effective_hedge_never_increases_prob_miss_budget() {
        // Inputs from the documented MCP example where the old per-case
        // threshold made the hedged case look worse (#6).
        let documented = event_scenario(
            120_000_000.0,
            100_000_000.0,
            &[(0.4, 5_000_000.0, None), (0.6, 2_500_000.0, Some(0.8))],
        );
        // A full hedge of the only risk: every hedged path meets the budget.
        let full = event_scenario(
            120_000_000.0,
            100_000_000.0,
            &[(0.6, 2_500_000.0, Some(1.0))],
        );

        for scenario in [create_test_scenario(), documented, full.clone()] {
            for seed in [1, 7, 42, 12345] {
                let analysis = MonteCarloEngine::new(5_000)
                    .with_seed(seed)
                    .simulate(&scenario);
                assert!(
                    analysis.hedged_case.prob_miss_budget <= analysis.base_case.prob_miss_budget,
                    "seed {seed}: hedged {} > unhedged {}",
                    analysis.hedged_case.prob_miss_budget,
                    analysis.base_case.prob_miss_budget
                );
            }
        }

        let analysis = MonteCarloEngine::new(5_000).with_seed(42).simulate(&full);
        assert_eq!(analysis.hedged_case.prob_miss_budget, 0.0);
        assert!((analysis.base_case.prob_miss_budget - 0.6).abs() < 0.03);
    }

    #[test]
    fn test_prob_miss_budget_with_negative_budgeted_margin() {
        // Budgeted loss of 500k; a 0.5 chance of a further 200k loss, fully hedged.
        let scenario = event_scenario(1_000_000.0, 1_500_000.0, &[(0.5, 200_000.0, Some(1.0))]);
        assert_eq!(scenario.budget_assumptions.budget(), -500_000.0);

        let analysis = MonteCarloEngine::new(10_000)
            .with_seed(42)
            .simulate(&scenario);

        // Unhedged: only paths where the event occurs fall below the budget.
        assert!(
            (analysis.base_case.prob_miss_budget - 0.5).abs() < 0.03,
            "{:?}",
            analysis.base_case
        );
        // Hedged: every path lands exactly on the budget, which is not a miss.
        // (The old `x < mean * 0.9` rule counted all of them as misses.)
        assert_eq!(analysis.hedged_case.prob_miss_budget, 0.0);
    }
}

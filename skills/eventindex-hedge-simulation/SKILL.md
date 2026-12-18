---
name: eventindex-hedge-simulation
description: Simulate a hedge with EventIndex's Monte Carlo engine and compare budget-at-risk hedged vs unhedged. Use when the user asks whether a hedge is worth its cost, how much budget is at risk from an event, the probability of missing budget, VaR or CVaR for event risks, or to size or compare hedges. Calls simulate_hedge_scenario and reports its figures with every input.
---

# Simulate a hedge

`simulate_hedge_scenario` draws each risk as Bernoulli(probability) x Triangular(min, mode, max), with and without the hedge, and returns expected value, percentiles, VaR/CVaR 95, the probability of missing budget, variance reduction and hedge cost-benefit. Report its output; do not compute your own distribution figures.

## Before you start

- You need the eventindex MCP tools (`simulate_hedge_scenario`, `get_unhedged_exposures`, `get_market_snapshot`). If they are missing, run `eventindex-mcp --version`; if that fails, tell the user to install it with `cargo install --locked --git https://github.com/esploro-group/eventindex eventindex-mcp` and stop.
- **What each figure is measured against.** `prob_miss_budget` is the share of paths below the budget, `base_revenue - base_costs`, with the same threshold for the hedged and unhedged cases. `var_95` and `cvar_95` are measured from each case's own expected value, not from the budget.
- The hedge cost is reported in `cost_benefit`; it is not subtracted from the simulated outcomes, so compare `net_benefit`, not the two expected values, when you judge whether a hedge pays.
- The simulation runs on whatever you pass. Its result is only as good as the inputs, so every input must come from the user or from a tool result, and the report must say which.

## Workflow

1. **Budget.** Get `base_revenue`, `base_costs` and `currency` from the user. They are not in EventIndex; never assume them.
2. **Risks.** For each event risk, fill `name`, `probability`, `impact_min`, `impact_mode`, `impact_max`:
   - from `get_unhedged_exposures` when the risk is one of the hedger's exposures (portfolio data is the demo dataset today, [#16](https://github.com/esploro-group/eventindex/issues/16));
   - otherwise from the user.
   If you only have a point estimate of impact, ask for a range. If you must use one, set min, mode and max to the same value and say so.
3. **Hedge.** For each hedged risk set `hedge_effectiveness` (0 to 1) and `hedge_cost`, and `surface_id` if a surface carries it. Take the cost from the user or from `get_market_snapshot` with the quantity stated. Leave `hedge_effectiveness` out for unhedged risks.
4. **Run.** Call `simulate_hedge_scenario`. Pass `seed` (the default is 42) and keep `num_simulations` at the default 10000 unless the user asks; both go in the report so the run can be repeated.
5. **Compare.** If the user is choosing between hedges, run one scenario per option with the same seed and the same risks, and change only the hedge.
6. **Before acting,** a hedge that looks worth it still needs a compliance pre-check: use the `eventindex-hedge-compliance` skill.

## Report template

```text
Scenario:   <name>, <currency>, budget revenue <r>, costs <c>            (source: user)
Risks:      <name>: p <p>, impact <min>/<mode>/<max>, hedge <eff> at cost <k>  (source: <tool or user>)
Run:        <num_simulations> paths, seed <s>                             [simulate_hedge_scenario]
Unhedged:   expected <e>, VaR95 <v>, CVaR95 <cv>, P(miss budget) <m>
Hedged:     expected <e>, VaR95 <v>, CVaR95 <cv>, P(miss budget) <m>
            (P(miss budget) is against budget <r - c>; VaR/CVaR from each case's own expected value)
Hedge:      cost <k>, net benefit <nb>, variance reduction <x>
Reading:    <one or two plain sentences; say what the result depends on most>
```

Say that this is a model of the inputs above, not a forecast, and not investment advice.

## More

- Tool reference: https://github.com/esploro-group/eventindex/blob/main/documentation/docs/integrations/mcp.md

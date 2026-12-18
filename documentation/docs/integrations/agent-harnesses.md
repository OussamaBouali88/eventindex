# Coding agents (Claude Code, Codex, Cursor, Gemini)

Install `eventindex-mcp` once, connect it to your coding agent, then ask the agent about a
hedger's event risk. The agent reads the exposure from the MCP tools, pre-checks a hedge order
against the compliance policy and simulates budget-at-risk with and without the hedge, and it
quotes the tool output instead of making numbers up. The plugin's skills tell it how.

Every eventindex tool is read-only. None of them places, routes or cancels an order.

!!! warning "Demo data"
    The portfolio and market tools (`list_hedgers`, `get_portfolio`, `get_portfolio_summary`,
    `get_unhedged_exposures`, `list_surfaces`, `get_market_snapshot`) serve the bundled demo
    dataset today, not your own book. Serving portfolios from storage is
    [#16](https://github.com/esploro-group/eventindex/issues/16). The compliance check and the
    simulation run the production code paths on whatever inputs you pass.

## What you get

| Harness | What you get | Setup |
|---|---|---|
| Claude Code | MCP server, three skills, `/eventindex:doctor` | [Plugin](#claude-code) |
| OpenAI Codex CLI | MCP server and the same skills | [Plugin or `config.toml`](#codex) |
| Cursor | MCP server | [`.cursor/mcp.json`](#cursor) |
| Gemini CLI, Antigravity CLI | MCP server | [`gemini mcp add`](#gemini-cli) |

The skills:

| Skill | Use |
|---|---|
| `eventindex-exposure` | A hedger's event-risk exposure: summary, unhedged exposures, positions, the surfaces that would hedge them |
| `eventindex-hedge-compliance` | Pre-check a hedge order with `check_order_compliance`, with the taxonomy and existing position looked up rather than guessed |
| `eventindex-hedge-simulation` | Monte Carlo budget-at-risk, hedged vs unhedged, with every input sourced and the seed reported |

All three follow the same rules: use the eventindex tools first, never invent a number, and
name the tool each figure came from. Harnesses without skills get a short form of these rules
from the MCP server's instructions; you can also paste the
[project snippet](#a-snippet-for-your-projects-agentsmd) into your project.

## Install eventindex-mcp

The plugin and the configurations below run the `eventindex-mcp` on your `PATH`; they do not
download anything. EventIndex is not published to crates.io or any registry, so build it from
GitHub:

```bash
cargo install --locked --git https://github.com/esploro-group/eventindex eventindex-mcp
eventindex-mcp --version
```

This needs Rust 1.89 or later and a C/C++ toolchain. The MCP server does not link DuckDB, so it
builds in a few minutes and puts `eventindex-mcp` in `~/.cargo/bin`. From a clone,
`cargo install --locked --path crates/mcp-server` does the same.

If `eventindex-mcp` is missing, the plugin's MCP server stops with a message that says how to
install it, and `/eventindex:doctor` (Claude Code) tells you the same. If it is installed
somewhere that is not on the agent's `PATH`, set `EVENTINDEX_MCP_BIN` to its full path.

To add your own blocked taxonomies, set `EVENTINDEX_CONFIG=/path/to/eventindex.toml` in the
environment the agent starts from (or pass `--config` in a manual configuration). The server
reads `[modules.compliance_router].blocked_taxonomies` from it. It does **not** read
`blocked_jurisdictions` yet ([#3](https://github.com/esploro-group/eventindex/issues/3)), so a
retail order in a jurisdiction your config blocks can still be approved. The same issue tracks
`EU` covering only 13 of the 27 member states.

## Claude Code

From your shell:

```bash
claude plugin marketplace add esploro-group/eventindex
claude plugin install eventindex@eventindex
```

or inside a session:

```text
/plugin marketplace add esploro-group/eventindex
/plugin install eventindex@eventindex
```

The marketplace is the eventindex repository itself (`.claude-plugin/marketplace.json`); nothing
is fetched from anywhere else. Start a new session, then run `/eventindex:doctor` to check the
setup.

The plugin provides:

| Component | Name | Use |
|---|---|---|
| MCP server | `eventindex` | `eventindex-mcp` over stdio, nine read-only tools |
| Skill | `eventindex-exposure` | Event-risk exposure for a portfolio |
| Skill | `eventindex-hedge-compliance` | Check a hedge order against the compliance policy |
| Skill | `eventindex-hedge-simulation` | Simulate a hedge: budget-at-risk, hedged vs unhedged |
| Command | `/eventindex:doctor` | Check that `eventindex-mcp` and its tools work |

Claude loads a skill when a request matches it, so "what is HEDGE-PHARMA-001's unhedged event
risk?" is enough.

To try a local checkout of the plugin without installing it: `claude --plugin-dir /path/to/eventindex`.
To add only the MCP server, without skills: `claude mcp add eventindex -- eventindex-mcp`.

## Codex

### Plugin (MCP server and skills)

Codex reads the same marketplace file:

```bash
codex plugin marketplace add esploro-group/eventindex
codex plugin add eventindex@eventindex
```

This installs the `eventindex` MCP server and the three skills (listed as
`eventindex:eventindex-exposure` and so on). Pick one from `/skills` or by typing `$`, or just
describe the task and let Codex choose.

Codex starts MCP servers with a reduced environment, so `EVENTINDEX_MCP_BIN` and
`EVENTINDEX_CONFIG` from your shell do not reach the plugin's server. Make sure
`eventindex-mcp` is on the `PATH` Codex sees (`~/.cargo/bin` after `cargo install`). To use a
config file, add the server with `config.toml` as below instead.

### MCP server only

```bash
codex mcp add eventindex -- eventindex-mcp
```

or add this to `~/.codex/config.toml` (or `.codex/config.toml` in a trusted project):

```toml
[mcp_servers.eventindex]
command = "eventindex-mcp"
args = []
# Optional: add blocked taxonomies from your config (blocked_jurisdictions is not read yet, #3).
# args = ["--config", "/path/to/eventindex.toml"]
startup_timeout_sec = 20
```

To add the skills without the plugin, copy them into your user skills folder:

```bash
git clone --depth 1 https://github.com/esploro-group/eventindex /tmp/eventindex-src
mkdir -p ~/.agents/skills && cp -R /tmp/eventindex-src/skills/eventindex-* ~/.agents/skills/
```

### AGENTS.md is for contributors

The `AGENTS.md` at the root of the eventindex repository tells agents how to build and test
EventIndex itself. It is not a guide to using it. For that, use the skills above, or paste the
snippet below into your own project's `AGENTS.md`.

### A snippet for your project's AGENTS.md

```markdown
## Event-risk questions with EventIndex

Use the eventindex MCP tools. Every number you report must come from a tool result; name the tool.

1. Exposure: `list_hedgers`, then `get_portfolio_summary` and `get_unhedged_exposures`;
   `get_market_snapshot` for a suggested surface. Say that portfolio data is the demo dataset (#16).
2. Compliance: before proposing any hedge, call `check_order_compliance`. Take `taxonomy` from the
   surface's category in `list_surfaces` and `existing_position` from `get_portfolio`; ask the user
   for jurisdiction (ISO alpha-2), tier and retail status. Quote `decision`, `violations` and
   `warnings`. If `jurisdiction_rule_found` is false, the order is blocked because the policy has no
   rule for that code; check the code with the user.
   Config `blocked_jurisdictions` are not applied by the MCP server yet (#3).
3. Simulation: `simulate_hedge_scenario` with the budget from the user and risks from
   `get_unhedged_exposures` or the user. Report the seed and every input's source.
4. All tools are read-only. Never say an order was placed. This is not investment advice.
```

## Cursor

`.cursor/mcp.json` in your project (or `~/.cursor/mcp.json` for every project):

```json
{
  "mcpServers": {
    "eventindex": {
      "type": "stdio",
      "command": "eventindex-mcp",
      "args": []
    }
  }
}
```

Cursor has no eventindex rules file; add the [project snippet](#a-snippet-for-your-projects-agentsmd)
to your project's rules or `AGENTS.md`.

## Gemini CLI

Gemini CLI (user scope; omit `-s user` to add it to the project's `.gemini/settings.json`):

```bash
gemini mcp add -s user eventindex eventindex-mcp
```

or in `~/.gemini/settings.json`:

```json
{
  "mcpServers": {
    "eventindex": {
      "command": "eventindex-mcp",
      "args": []
    }
  }
}
```

Google has replaced Gemini CLI with Antigravity CLI for most accounts. Antigravity keeps MCP
servers in `~/.gemini/config/mcp_config.json` (or `.agents/mcp_config.json` in a workspace), with
the same `mcpServers` shape, and `agy mcp add eventindex eventindex-mcp` adds it from the shell.
See the [Antigravity MCP docs](https://antigravity.google/docs/mcp/).

## Worked example

These are real transcripts from the verification run for this page (eventindex-mcp 0.1.0 on
the demo dataset, December 2026), shortened only where marked. Timestamps and the dates the
demo dataset generates will differ on your machine.

### Exposure, in Claude Code

`claude -p` with the plugin loaded, asked *"What is HEDGE-PHARMA-001's unhedged event risk?
Keep the answer short."* Claude loaded the `eventindex-exposure` skill and made these calls:

```text
list_hedgers {}
-> {"hedgers": ["HEDGE-PHARMA-001"]}

get_portfolio_summary {"hedger_id": "HEDGE-PHARMA-001"}
-> {"crr": 0.2929, "total_notional": 10280, "total_pnl": 1120, "total_positions": 3,
    "unhedged_count": 2, "unhedged_value": 3500000}

get_unhedged_exposures {"hedger_id": "HEDGE-PHARMA-001"}
-> EXP-001 "Q2 FDA approval dependency for Drug ABC": impact 5000000, probability 0.4,
           priority High, recommended_surface null
   EXP-002 "Interest rate sensitivity on floating debt": impact 2500000, probability 0.6,
           priority Medium, recommended_surface FED-RATE-MAR-2025

get_market_snapshot {"surface_id": "FED-RATE-MAR-2025"}
-> best_bid 0.45, best_ask 0.48, implied_probability 0.46, volume_24h 500000

list_surfaces {}
-> five surfaces; FED-RATE-MAR-2025 is Macro, Active
```

and answered (abridged):

> HEDGE-PHARMA-001 (demo dataset) has **$3.5M of probability-weighted unhedged event risk**
> across 2 exposures (`get_portfolio_summary`). [...] The Drug ABC FDA risk, which is high
> priority, has no suggested surface. [...] The FED-RATE-MAR-2025 market prices the event at
> 0.46 (`get_market_snapshot`), while the exposure itself assumes 0.60. [...] All the tools are
> read-only, so no orders were placed, and this isn't trading advice.

### Compliance pre-check, in Codex

`codex exec` with the plugin installed through `codex plugin marketplace add` (from a local
checkout) and `codex plugin add eventindex@eventindex`, asked *"Would a buy of 500
contracts (notional 230000 USD) on FED-RATE-MAR-2025 for hedger HEDGE-PHARMA-001, a US tier1
institutional account, pass compliance?"* Codex opened the `eventindex-hedge-compliance` skill,
looked up the taxonomy (`list_surfaces`) and the existing position (`get_portfolio`) instead of
guessing them, and then called:

```text
check_order_compliance {"hedger_id": "HEDGE-PHARMA-001", "jurisdiction": "US",
  "surface_id": "FED-RATE-MAR-2025", "taxonomy": "Macro", "side": "buy", "quantity": 500,
  "notional_usd": 230000, "tier": "tier1", "is_retail": false, "existing_position": -5000}
-> {"approved": true, "decision": "Approved", "jurisdiction_rule_found": true,
    "violations": [], "required_attestations": [],
    "warnings": ["Required disclosure: CFTC_RISK_DISCLOSURE",
                 "Required disclosure: HEDGER_CERTIFICATION"]}
```

> **EventIndex returned "Approved"** with no violations or required attestations. It flagged
> two required disclosures: CFTC risk disclosure and hedger certification. The check used the
> demo portfolio's existing short position of 5,000 contracts. Roles, EQC approval and MNPI
> attestation status were not supplied, so confirm those inputs before relying on the pre-check.

### Simulation

Called directly over MCP with the official Python SDK, no agent involved: hedge EXP-002 at 80% effectiveness for
230,000, against a budget of 120M revenue and 100M costs that the user supplies.

```text
simulate_hedge_scenario {"base_revenue": 120000000, "base_costs": 100000000, "seed": 42,
  "risk_events": [
    {"name": "EXP-001", "probability": 0.4, "impact_min": 5000000, "impact_mode": 5000000, "impact_max": 5000000},
    {"name": "EXP-002", "probability": 0.6, "impact_min": 2500000, "impact_mode": 2500000, "impact_max": 2500000,
     "hedge_effectiveness": 0.8, "hedge_cost": 230000, "surface_id": "FED-RATE-MAR-2025"}]}
-> base_case:   expected_value 16507250, var_95 4007250, cvar_95 4007250, prob_miss_budget 0.7582
   hedged_case: expected_value 17714650, var_95 3214650, cvar_95 3214650, prob_miss_budget 0.7582
   cost_benefit: total_hedge_cost 230000, expected_loss_reduction 1207400, net_benefit 977400
   variance_reduction 0.104, num_simulations 10000
```

The hedge lowers VaR and CVaR and has a positive net benefit. `prob_miss_budget`
is the share of paths below the 20M budget (revenue minus costs), the same
threshold for both cases. It does not move here: any path where either event
occurs still lands below budget, because the hedge covers only 80% of EXP-002.
VaR and CVaR are measured from each case's own expected value.

## Troubleshooting

| Symptom | Fix |
|---|---|
| The `eventindex` MCP server shows as failed | Run `eventindex-mcp --version` in a new shell. If it is missing, install it (see [Install eventindex-mcp](#install-eventindex-mcp)). GUI apps may not see your shell's `PATH`: set `EVENTINDEX_MCP_BIN` (plugin) or use the absolute path from `which eventindex-mcp` as `command`. |
| `cargo install` fails building a C/C++ dependency | Install a C/C++ toolchain (`build-essential` on Debian and Ubuntu, Xcode command-line tools on macOS) and retry. |
| `get_portfolio` says the hedger was not found | Only the demo hedgers exist ([#16](https://github.com/esploro-group/eventindex/issues/16)); call `list_hedgers`. |
| `check_order_compliance` approves with `jurisdiction_rule_found: false` | No rule exists for that code, so jurisdiction and retail checks were skipped. Use ISO 3166-1 alpha-2 codes (`GB`, not `UK`). |
| A jurisdiction blocked in my `eventindex.toml` is approved | `eventindex-mcp` does not read `blocked_jurisdictions` yet ([#3](https://github.com/esploro-group/eventindex/issues/3)). |
| Codex: the plugin's server fails although `EVENTINDEX_MCP_BIN` is set | Codex does not pass that variable to MCP servers. Put `eventindex-mcp` on `PATH`, or use the [`config.toml` block](#mcp-server-only) with the full path as `command`. |
| Server logs | The server logs to stderr; set `RUST_LOG=info` or `debug` in its environment. |

See also the [MCP server reference](mcp.md) for the full tool list and other clients.

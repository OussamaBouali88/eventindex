# EventIndex MCP server

`eventindex-mcp` exposes EventIndex to any [Model Context Protocol](https://modelcontextprotocol.io)
client over stdio. It is written in Rust on the official [`rmcp`](https://crates.io/crates/rmcp)
SDK and links the EventIndex crates directly, so there is no HTTP hop and no
separate service to run.

- Registry name: `io.github.esploro-group/eventindex`
- Source: [`crates/mcp-server`](https://github.com/esploro-group/eventindex/blob/main/crates/mcp-server)
- Registry manifest: [`mcp/server.json`](https://github.com/esploro-group/eventindex/blob/main/mcp/server.json)

## Tools

All tools are annotated `readOnlyHint: true`. None of them places, routes or
cancels an order.

| Tool | What it does | Backed by |
|---|---|---|
| `list_surfaces` | Event-risk surfaces with category, status, expected resolution | `api_gateway::PortfolioService` |
| `get_market_snapshot` | Best bid/ask, last, 24h volume, implied probability for a surface | `api_gateway::PortfolioService` |
| `list_hedgers` | Hedger portfolio ids | `api_gateway::PortfolioService` |
| `get_portfolio` | Positions, CRR dashboard, unhedged exposures, routing controls | `api_gateway::PortfolioService` |
| `get_portfolio_summary` | Position count, notional, P&L, CRR, probability-weighted unhedged exposure | `api_gateway::PortfolioService` |
| `get_unhedged_exposures` | Exposures with impact, probability, risk date, priority, suggested surface | `api_gateway::PortfolioService` |
| `get_compliance_policy` | Blocked taxonomies, jurisdiction rules, position limits, MNPI settings | `compliance_router::PolicyGraph` |
| `check_order_compliance` | Pre-trade check: taxonomy, jurisdiction, retail, tier, EQC approval, limits, MNPI | `compliance_router::ComplianceChecker` |
| `simulate_hedge_scenario` | Monte Carlo budget-at-risk, hedged vs unhedged (VaR/CVaR95 from each case's mean, P(miss budget) against revenue minus costs) | `fpa::MonteCarloEngine` |

In `simulate_hedge_scenario`, `var_95` is each case's expected value minus its
5th percentile and `cvar_95` is its expected value minus the mean of its worst 5%
of paths. `prob_miss_budget` is the share of paths strictly below the budget,
`base_revenue - base_costs`; the hedged and unhedged cases use the same budget.

Portfolio and market data come from the bundled demo dataset (the same one the
REST API serves). Compliance and simulation tools run the production code paths
on whatever inputs you pass.

## Install

```sh
cargo install --locked --path crates/mcp-server     # puts eventindex-mcp on PATH
eventindex-mcp --list-tools | head                   # sanity check
```

Optional: `eventindex-mcp --config eventindex.toml` (or
`EVENTINDEX_CONFIG=eventindex.toml`) adds
`[modules.compliance_router].blocked_taxonomies` from your config to the
default compliance policy. Logs go to stderr; set the level with `RUST_LOG`
(default `warn`).

## Client configuration

### Claude Code

```sh
claude mcp add eventindex -- eventindex-mcp
```

For the plugin, which adds treasury and risk skills and works in Codex too, see
[Coding agents](agent-harnesses.md).

### Claude Desktop

`~/Library/Application Support/Claude/claude_desktop_config.json` (macOS) or
`%APPDATA%\Claude\claude_desktop_config.json` (Windows):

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

Claude Desktop does not inherit your shell `PATH` on macOS; use the absolute
path from `which eventindex-mcp` if it fails to start.

### Cursor

`.cursor/mcp.json` in your project (or `~/.cursor/mcp.json`):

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

### VS Code

`.vscode/mcp.json`:

```json
{
  "servers": {
    "eventindex": {
      "type": "stdio",
      "command": "eventindex-mcp",
      "args": []
    }
  }
}
```

### Docker

CI publishes `ghcr.io/esploro-group/eventindex-mcp` from `main` (see
`.github/workflows/ci.yml`). The package is not public yet; until it is, build
it from a clone with `docker build --target mcp -t eventindex-mcp .` and use
`eventindex-mcp` as the image name. Any of the configs above can then use:

```json
{ "command": "docker", "args": ["run", "-i", "--rm", "ghcr.io/esploro-group/eventindex-mcp:latest"] }
```

## Agent frameworks

| Framework | Example | Runs without an API key |
|---|---|---|
| Official MCP Python SDK | [`examples/mcp/smoke.py`](https://github.com/esploro-group/eventindex/blob/main/examples/mcp/smoke.py) | yes |
| LangChain / LangGraph | [`examples/mcp/langchain_agent.py`](https://github.com/esploro-group/eventindex/blob/main/examples/mcp/langchain_agent.py) | yes (tool calls); `--agent` needs a model key |
| OpenAI Agents SDK | [`examples/mcp/openai_agents.py`](https://github.com/esploro-group/eventindex/blob/main/examples/mcp/openai_agents.py) | yes (tool calls); `--agent` needs `OPENAI_API_KEY` |

## Publishing to the MCP registry

1. Push a `v*` tag so CI publishes `ghcr.io/esploro-group/eventindex-mcp:<version>`
   (the image carries the `io.modelcontextprotocol.server.name` label the registry checks).
2. Make sure `version` and the image tag in `server.json` match.
3. `mcp-publisher login github && mcp-publisher publish mcp/server.json`.

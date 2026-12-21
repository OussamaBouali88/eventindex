<p align="center">
  <img src="https://raw.githubusercontent.com/esploro-group/.github/main/profile/assets/logo.svg" width="88" alt="Esploro logo" />
</p>

<h1 align="center">EventIndex</h1>

<p align="center"><strong>Event-risk hedging infrastructure for treasury and risk teams, in Rust.</strong><br/>
Turn calendar risks (an FDA decision window, a CPI print, an FAA certification) into measured, compliance-checked, auditable hedges.</p>

<p align="center">
  <a href="https://github.com/esploro-group/eventindex/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/esploro-group/eventindex/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-14324f.svg"></a>
  <a href="documentation/docs/index.md"><img alt="Docs" src="https://img.shields.io/badge/docs-MkDocs-b79b52.svg"></a>
  <a href="mcp/server.json"><img alt="MCP server" src="https://img.shields.io/badge/MCP-server-14324f.svg"></a>
  <img alt="Rust 1.89+" src="https://img.shields.io/badge/rust-1.89%2B-14324f.svg">
  <img alt="Status: pre-1.0" src="https://img.shields.io/badge/status-pre--1.0-b79b52.svg">
</p>

<p align="center">
  <img src="docs/assets/screenshots/quickstart.png" width="820" alt="Terminal: eventindex-api serving the HEDGE-PHARMA-001 portfolio summary and unhedged exposures over REST" />
</p>

---

EventIndex gives a CFO or CRO a single view of event-driven budget risk:
which dated events (regulatory decisions, macro prints, infrastructure
outages) can move the plan, how much is already hedged, what is left, and
whether a proposed hedge would clear compliance. It is a Cargo workspace of
focused crates (matching, compliance routing, oracle resolution with a
dispute ladder, Ed25519-signed audit ledger, FP&A Monte Carlo, Parquet/DuckDB
analytics) plus three binaries: an orchestrator, a terminal REST API and an
MCP server for AI agents.

> **Status: pre-1.0.** The crates are libraries with unit and integration
> tests. The terminal API and MCP server run on an in-memory demo dataset;
> its prices come from a simulated sample venue (`sim-venue`), not a live
> exchange. Venue connectivity (FIX/REST adapters) is simulated and the order
> endpoints only acknowledge requests: nothing in this repository sends
> orders to a real venue, and nothing here has been reviewed or approved by
> a regulator.

## Contents

[Quickstart](#quickstart) · [What's inside](#whats-inside) · [MCP server](#mcp-server) · [Claude Code or Codex](#use-it-from-claude-code-or-codex) · [Integrations](#integrations) · [Architecture](#architecture) · [Configuration](#configuration) · [Positioning](#positioning) · [Development](#development)

## Quickstart

Needs Rust 1.89+ and a C/C++ toolchain with `cmake`. The first build compiles
every dependency (including DuckDB) and takes several minutes; after that each
step below runs in seconds.

```sh
git clone https://github.com/esploro-group/eventindex.git && cd eventindex
cargo build --bin eventindex-api --bin eventindex-mcp

# 1. Start the terminal REST API on the demo dataset (127.0.0.1:8080)
./target/debug/eventindex-api &

# 2. Ask for the demo hedger's portfolio summary
curl -s localhost:8080/api/v1/portfolio/HEDGE-PHARMA-001/summary

# 3. Give Claude Code the MCP tools
claude mcp add eventindex -- "$PWD/target/debug/eventindex-mcp"
```

Step 2 returns 3 positions and 2 unhedged exposures for `HEDGE-PHARMA-001`.
In Claude Code, ask *"Would a 500-contract buy on FDA-APPROVAL-XYZ-2025 for
HEDGE-PHARMA-001 in the US pass compliance?"* to have it call
`check_order_compliance`. Stop the API with `kill %1`.

## What's inside

| Capability | What it does today | Crate |
|---|---|---|
| Terminal API | Portfolio view, CRR (calendar-risk reduction) dashboard, positions, unhedged exposures, routing controls, order tickets, price analytics over REST | [`api-gateway`](crates/api-gateway) |
| Compliance router | Policy graph: blocked taxonomies, per-jurisdiction retail/institutional rules and disclosures, hedger tiers, EQC approval, position and notional limits, MNPI attestation; hot-swappable policy | [`compliance-router`](crates/compliance-router) |
| Event Qualification Committee | Surface proposal workflow: staged review, committee votes with quorum, resolution standards, activate/suspend/delist | [`eqc`](crates/eqc) |
| Market engine | Order book and matching for interval and edge-strike claims, sled-backed storage | [`market-engine`](crates/market-engine) |
| Oracle and disputes | Signed feed aggregation, automated resolution, dispute ladder (panel, arbitrator) with time windows | [`oracle`](crates/oracle) |
| Audit ledger | Append-only, sequence-numbered audit events in sled: SHA-256 hash chain, Ed25519 signatures verified against trusted keys ([what verification proves](documentation/docs/features/audit.md)) | [`audit`](crates/audit) |
| FP&A | Monte Carlo budget-at-risk (VaR/CVaR, probability of missing budget), hedge optimiser, what-if analysis | [`fpa`](crates/fpa) |
| Analytics | Implied probability curves, delta-of-delay heatmaps, OHLCV/TWAP/VWAP, correlations; in-memory and DuckDB stores | [`analytics`](crates/analytics) |
| Data engine | Parquet export, DuckDB queries over exports, rkyv snapshots | [`data-engine`](crates/data-engine) |
| Regulatory reporting | Postgres (sqlx) schemas and queries for activity, position-concentration and large-trader reports | [`reporting`](crates/reporting) |
| Liquidity and MM program | Quote validation, Lua-scripted quoting, MM tiers, quote bands, inventory limits, rebates | [`liquidity`](crates/liquidity), [`mm-capital`](crates/mm-capital) |
| Parametric triggers | Weather, grid and port-congestion trigger conditions for RWA/insurance use cases (feeds are stubbed) | [`rwa-insurance`](crates/rwa-insurance) |
| Venue gateway | Adapter pattern (FIX, REST), smart order routing with compliance checks; connections are simulated | [`venue-gateway`](crates/venue-gateway) |
| Messaging and orchestration | NNG req/rep and pub/sub fabric, module registry, feature-flagged module loader | [`messaging`](crates/messaging), [`eventindex-core`](crates/eventindex-core) |
| MCP server | Nine read-only tools for agents (below) | [`mcp-server`](crates/mcp-server) |

## MCP server

`eventindex-mcp` is a stdio MCP server built on the official Rust SDK
([`rmcp`](https://crates.io/crates/rmcp)). It links the EventIndex crates
directly, so there is no extra service to run. Every tool is annotated
read-only; none places, routes or cancels an order.

| Tool | Returns |
|---|---|
| `list_surfaces` | Event-risk surfaces with category, status, expected resolution |
| `get_market_snapshot` | Bid/ask, last, 24h volume, implied probability for a surface |
| `list_hedgers` | Hedger portfolio ids |
| `get_portfolio` | Positions, CRR dashboard, unhedged exposures, routing controls |
| `get_portfolio_summary` | Position count, notional, P&L, CRR, probability-weighted unhedged exposure |
| `get_unhedged_exposures` | Exposures with impact, probability, risk date, priority, suggested surface |
| `get_compliance_policy` | Blocked taxonomies, jurisdiction rules, position limits, MNPI settings |
| `check_order_compliance` | Pre-trade decision, violations, warnings and required attestations for a proposed order |
| `simulate_hedge_scenario` | Monte Carlo budget-at-risk, hedged vs unhedged: VaR/CVaR 95 (from each case's mean), P(miss budget) against revenue minus costs, variance reduction, hedge cost-benefit |

<p align="center">
  <img src="docs/assets/screenshots/compliance.png" width="820" alt="check_order_compliance results for five proposed orders and a hedged vs unhedged Monte Carlo comparison, called over MCP" />
</p>

**Install**

```sh
cargo install --locked --path crates/mcp-server   # puts eventindex-mcp on PATH
```

**Claude Code**

```sh
claude mcp add eventindex -- eventindex-mcp
```

**Claude Desktop** (`claude_desktop_config.json`) and **Cursor** (`.cursor/mcp.json`)

```json
{
  "mcpServers": {
    "eventindex": { "command": "eventindex-mcp", "args": [] }
  }
}
```

**VS Code** (`.vscode/mcp.json`)

```json
{
  "servers": {
    "eventindex": { "type": "stdio", "command": "eventindex-mcp", "args": [] }
  }
}
```

Use the absolute path from `which eventindex-mcp` if a GUI client does not
inherit your shell `PATH`. Registry manifest: [`mcp/server.json`](mcp/server.json)
(`io.github.esploro-group/eventindex`). More in [`mcp/README.md`](mcp/README.md).

## Use it from Claude Code or Codex

Install the MCP server, add the plugin, and ask your agent about a hedger's event risk. The
plugin's three skills cover the treasury workflow: event-risk exposure for a portfolio, a
compliance pre-check of a hedge order, and a hedged vs unhedged budget-at-risk simulation. They
make the agent quote the tool output rather than invent figures.

```sh
cargo install --locked --git https://github.com/esploro-group/eventindex eventindex-mcp   # Rust 1.89+; no registry releases

# Claude Code
claude plugin marketplace add esploro-group/eventindex
claude plugin install eventindex@eventindex

# OpenAI Codex CLI
codex plugin marketplace add esploro-group/eventindex
codex plugin add eventindex@eventindex
```

The portfolio tools serve the demo dataset today ([#16](https://github.com/esploro-group/eventindex/issues/16)),
and `eventindex-mcp` does not yet apply `blocked_jurisdictions` from your config
([#3](https://github.com/esploro-group/eventindex/issues/3)). Cursor, Gemini CLI, the
`config.toml` block for Codex and a worked session are in
[Coding agents](documentation/docs/integrations/agent-harnesses.md).

## Integrations

| Integration | For | Where | Verified by |
|---|---|---|---|
| **MCP server** | Claude Code, Claude Desktop, Cursor, VS Code, any MCP client | [`crates/mcp-server`](crates/mcp-server), [`mcp/`](mcp) | Rust protocol tests over an in-memory transport |
| **Python SDK** (`eventindex-client`) | Treasury analysts, notebooks, internal tools | [`sdk/python`](sdk/python) | pytest against a live `eventindex-api` process |
| **DuckDB / Parquet export** | FP&A and risk analytics, BI tools | [`eventindex_client.export`](sdk/python/src/eventindex_client/export.py), Rust [`data-engine`](crates/data-engine) | pytest; `examples/python/treasury_report.py` |
| **OpenAPI 3.1 spec** | Client generation in any language, API gateways | [`openapi/eventindex.openapi.yaml`](openapi/eventindex.openapi.yaml) | Contract test: spec paths == router paths |
| **LangChain / LangGraph** | Agent builders | [`examples/mcp/langchain_agent.py`](examples/mcp/langchain_agent.py) | Smoke run: tool loading and a direct tool call |
| **OpenAI Agents SDK** | Agent builders | [`examples/mcp/openai_agents.py`](examples/mcp/openai_agents.py) | Smoke run: tool listing and a direct tool call |
| **Container images** | Deployment | [`Dockerfile`](Dockerfile): `ghcr.io/esploro-group/eventindex`, `ghcr.io/esploro-group/eventindex-mcp` | Built and pushed by CI on `main` |

```python
from eventindex_client import EventIndexClient
from eventindex_client.export import to_duckdb

client = EventIndexClient("http://127.0.0.1:8080")
con = to_duckdb(client)   # tables: surfaces, market_snapshots, positions, exposures
con.sql("SELECT priority, sum(estimated_impact * probability) AS expected FROM exposures GROUP BY 1").show()
```

<p align="center">
  <img src="docs/assets/screenshots/duckdb.png" width="820" alt="examples/python/treasury_report.py pulling HEDGE-PHARMA-001 from eventindex-api into DuckDB and Parquet" />
</p>

## Architecture

```mermaid
flowchart LR
    subgraph Clients
        T[Treasury / CRO terminal]
        A[AI agents<br/>Claude, Cursor, VS Code,<br/>LangChain, OpenAI Agents]
        P[Python SDK<br/>DuckDB / Parquet]
    end

    T -- REST --> API[eventindex-api<br/>api-gateway]
    P -- REST --> API
    A -- MCP stdio --> MCP[eventindex-mcp]

    API --> PS[Portfolio service<br/>CRR, exposures]
    API --> AN[analytics]
    MCP --> PS
    MCP --> CR[compliance-router]
    MCP --> FPA[fpa Monte Carlo]

    subgraph Core["eventindex orchestrator (feature-flagged modules over NNG)"]
        ME[market-engine]
        CR
        OR[oracle + disputes]
        AU[audit ledger]
        DE[data-engine]
        RP[reporting]
    end

    EQC[eqc workflow] --> CR
    ME --> VG[venue-gateway<br/>simulated adapters]
    OR --> AU
    ME --> AU
    DE --> PQ[(Parquet / DuckDB)]
    RP --> PG[(Postgres)]
    ME --> SL[(sled)]
```

Storage tiers: sled for hot state (orders, positions, audit), rkyv snapshots
for deterministic replay, Parquet for cold archives queried through embedded
DuckDB. See [`docs/architecture.md`](docs/architecture.md) and the
[architecture docs](documentation/docs/architecture/overview.md).

## Configuration

| Binary | Flags / environment | Notes |
|---|---|---|
| `eventindex-api` | `--host` / `API_HOST` (default `127.0.0.1`), `--port` / `API_PORT` (default `8080`), `RUST_LOG` | Serves the REST API on the demo dataset |
| `eventindex-mcp` | `--config` / `EVENTINDEX_CONFIG`, `--list-tools`, `--self-check`, `RUST_LOG` (logs go to stderr) | `--config` merges `[modules.compliance_router].blocked_taxonomies` into the policy |
| `eventindex` | `--config` (default `eventindex.toml`), `--features` (comma-separated modules), `--log-level` | Orchestrator; modules must also be compiled in with Cargo features. The compliance-router module applies `blocked_taxonomies` and `blocked_jurisdictions` from the config |

[`eventindex.toml`](eventindex.toml) holds the orchestrator configuration
(messaging endpoints, storage paths, module settings) and
[`.env.example`](.env.example) lists the few environment variables the
binaries read. Jurisdictions in `blocked_jurisdictions` are ISO 3166-1
alpha-2 codes (`GB`, not `UK`; `EU` expands to the EU member states in the
default policy), and the orchestrator refuses to start on anything else.
Orchestrator modules are opt-in at compile time:

```sh
cargo build -p eventindex-core --features market-engine,compliance-router,oracle,audit
```

See the [configuration guide](documentation/docs/getting-started/configuration.md).

## Positioning

EventIndex is built for **bona fide hedgers**: enterprises transferring
timing and event risk that already sits in their budget. It is not a
betting or prediction product, and the defaults enforce that:

- **Forbidden surfaces.** Sports, entertainment, gaming, elections and
  celebrity taxonomies are blocked in the default policy graph; deployments
  can add more (for example crime, mass-casualty, lottery, youth) through
  `[modules.compliance_router].blocked_taxonomies`, and block retail
  participation per jurisdiction with `blocked_jurisdictions`.
- **Admissible surfaces** are dated, documented events with a resolution
  standard: FDA and EPA decision windows, FAA certification and disruption
  windows, CPI/PCE/NFP prints, FOMC corridors, NOAA thresholds, ISO grid
  outage hours, port congestion.
- **Language.** "Timing-risk transfer", "approval window deviation" and
  "calendar-risk reduction", not odds or wagers.

The design notes behind this are in [`docs/product.md`](docs/product.md),
[`docs/compliance.md`](docs/compliance.md),
[`docs/contracts.md`](docs/contracts.md) and
[`docs/eqc-workflow.md`](docs/eqc-workflow.md).

## Development

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build --bin eventindex-api --bin eventindex-mcp
(cd sdk/python && uv run --extra dev pytest)          # starts a real eventindex-api
uv run --no-project --with mcp python examples/mcp/smoke.py
```

DuckDB and Lua are compiled from source, so the first build needs a C/C++
toolchain and `cmake` and takes several minutes. Layout:

```text
crates/          Rust workspace (one crate per module, plus mcp-server)
sdk/python/      eventindex-client (typed REST client, DuckDB/Parquet export)
openapi/         OpenAPI 3.1 spec for the terminal API
mcp/             MCP registry manifest and client setup
examples/        MCP (LangChain, OpenAI Agents, MCP SDK) and Python examples
docs/            Design notes: product, compliance, contracts, EQC, architecture
documentation/   MkDocs documentation site (source)
```

## Documentation

The full documentation lives in [`documentation/docs`](documentation/docs/index.md)
and reads fine on GitHub. To browse it as a site (MkDocs Material):

```sh
cd documentation
uv run --no-project --with-requirements requirements.txt mkdocs serve   # http://127.0.0.1:8000
```

Good starting points: [quickstart](documentation/docs/getting-started/quickstart.md),
[configuration](documentation/docs/getting-started/configuration.md),
[MCP integration](documentation/docs/integrations/mcp.md) and
[REST API](documentation/docs/api/rest-api.md).

<p align="center">
  <img src="docs/assets/screenshots/docs-site.png" width="720" alt="The EventIndex documentation site, MCP server page, built locally with mkdocs" />
</p>

## Contributing and security

Contributions are welcome; read [CONTRIBUTING.md](CONTRIBUTING.md) first and
follow the [code of conduct](CODE_OF_CONDUCT.md). Report vulnerabilities
privately to **hello@esploro.group**, as described in [SECURITY.md](SECURITY.md).

## Further reading

[*Governed by Design*](https://github.com/esploro-group/governed-by-design) is an open book series from Esploro Group Press on building compliant AI agents in financial services. These chapters discuss the problems this project addresses:

- *Architecture & Strategy*, Chapter 5: [Policy Enforcement Architecture](https://esploro-group.github.io/governed-by-design/architecture/arc-5/)
- *Governance & Risk*, Chapter 10: [Observability and Audit Evidence](https://esploro-group.github.io/governed-by-design/governance/gov-10/)

The book's [tools page](https://esploro-group.github.io/governed-by-design/tools/) lists this project next to open-source alternatives.

<!-- contributors:start -->
## Contributors

Thank you to everyone who has contributed:

<a href="https://github.com/hunkyukang" title="hunkyukang"><img src="https://github.com/hunkyukang.png?size=96" width="48" height="48" alt="hunkyukang"></a> <a href="https://github.com/suirindo" title="suirindo"><img src="https://github.com/suirindo.png?size=96" width="48" height="48" alt="suirindo"></a><a href="https://github.com/vidde7" title="vidde7"><img src="https://github.com/vidde7.png?size=96" width="48" height="48" alt="vidde7"></a>

Want to join them? Pick a [good first issue](https://github.com/esploro-group/eventindex/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22+no%3Aassignee), comment to claim it, and see [CONTRIBUTING.md](CONTRIBUTING.md).
Your merged work also counts toward **[Esploro talent](https://github.com/esploro-group/talent)**, the hub where organisations find and hire people who have shipped esploro-group projects.
<!-- contributors:end -->

## Licence

[MIT](LICENSE).

## Part of Esploro

EventIndex is built by [Esploro](https://www.esploro.group): evidence-first
investment research and open-source finance tooling.

| Project | What it is |
|---|---|
| [sigc](https://github.com/esploro-group/sigc) | The quant's compiler: write an alpha idea in a small signal language, then backtest it and run it in production on the same Rust runtime. |
| [closegate](https://github.com/esploro-group/closegate) | The policy chokepoint for finance AI agents: policy-as-code, segregation of duties, human-in-the-loop approval and a tamper-evident audit log, with an MCP server. |
| [bondfoundry](https://github.com/esploro-group/bondfoundry) | An AI assistant for the buy-side fixed-income desk, and a reference implementation of the FINOS AI Governance Framework v2.0. |

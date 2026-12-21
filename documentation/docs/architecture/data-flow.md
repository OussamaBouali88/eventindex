# Data Flow

How a request moves through each of the three binaries today, followed by the
flows that exist as library code in the crates but are not yet connected to a
running service.

## Terminal REST API (`eventindex-api`)

```mermaid
sequenceDiagram
    participant C as HTTP client
    participant R as axum router (api-gateway)
    participant P as PortfolioService (in memory)
    participant A as AnalyticsState / MemoryStore

    C->>R: GET /api/v1/portfolio/{hedger_id}/summary
    R->>P: get_portfolio_view(hedger_id)
    P-->>R: PortfolioView or None
    R-->>C: 200 {success, data, timestamp} or 404 {success: false, error}

    C->>R: GET /api/v1/analytics/prices/{surface_id}/vwap
    R->>A: query prices in time window
    A-->>R: observations
    R-->>C: 200 envelope
```

- State is created once at startup: `PortfolioService::with_sample_data()`
  (one hedger, five surfaces, three market snapshots, three positions, two
  unhedged exposures) and `AnalyticsState::with_sample_data()` (simulated
  price history for two sample surfaces).
- Nothing is persisted; restarting the process resets the data.
- `POST .../orders` returns `202 Accepted` with a fresh `order_id` without
  touching the portfolio, the market engine or the compliance router.

## MCP server (`eventindex-mcp`)

```mermaid
sequenceDiagram
    participant Ag as MCP client / agent
    participant M as EventIndexMcp (rmcp, stdio)
    participant P as PortfolioService (demo data)
    participant CC as ComplianceChecker
    participant F as fpa::MonteCarloEngine

    Ag->>M: tools/call get_unhedged_exposures
    M->>P: read demo portfolio
    M-->>Ag: JSON result
    Ag->>M: tools/call check_order_compliance
    M->>CC: check(ComplianceContext)
    M-->>Ag: ComplianceResult as JSON
    Ag->>M: tools/call simulate_hedge_scenario
    M->>F: simulate(scenario)
    M-->>Ag: hedged vs unhedged distribution
```

The compliance and simulation tools run the real crate code on the inputs the
caller supplies. The compliance policy is `PolicyGraph::new()` plus any
`blocked_taxonomies` from `--config`. No tool places or routes an order.

## Orchestrator (`eventindex`)

1. Parse flags and load `eventindex.toml` (writing a default file if it is
   missing), then validate it.
2. Build the Ed25519 `KeyManager`, from `crypto.key_derivation_seed` if set.
3. For each name in `--features` that was compiled in, construct the module.
   `market-engine` receives `[modules.market_engine]`; `compliance-router`
   receives a policy extended with `blocked_taxonomies` and
   `blocked_jurisdictions`. The other modules are constructed with their
   defaults.
4. Start every module, then run two background tasks: a health check every
   `system.health_check_interval_secs` that logs degraded or unhealthy
   modules, and a router that delivers in-process messages (tokio channels) to
   a named module or broadcasts them to all.
5. On Ctrl+C, stop every module and exit.

The orchestrator exposes no network listener.

## Library-level flows

These are implemented and unit-tested inside their crates, but no binary
wires them together end to end yet.

### Order matching (`market-engine`)

`MatchingEngine` matches incoming orders against `OrderBook` price levels with
price-time priority. Books are keyed by surface and by order type (interval
claims and edge strikes). `MarketStorage` persists orders, trades and
positions to Sled.

### Pre-trade compliance (`compliance-router`)

`ComplianceChecker::check` evaluates a `ComplianceContext` (hedger, surface,
order, attestations) against a `PolicyGraph`: blocked taxonomies,
jurisdiction and retail rules, hedger tier, EQC approval of the surface,
position limits and MNPI attestation. It returns a `ComplianceResult` with a
decision, violations, warnings and required attestations.

### Oracle resolution and disputes (`oracle`)

```mermaid
stateDiagram-v2
    [*] --> Feeds: signed OracleFeed submissions
    Feeds --> Aggregated: FeedAggregator (confidence, method)
    Aggregated --> Automated: automated resolution
    Automated --> Final: no dispute within window
    Automated --> Panel: dispute filed
    Panel --> Final: no dispute within window
    Panel --> Arbitrator: escalated
    Arbitrator --> Final
```

- Feeds can be signed with `OracleSigner` (Ed25519) and their signatures
  checked before use; `Oracle::submit_feed` itself does not verify them.
- `FeedAggregator` produces an `AggregationResult` using one of
  `SingleSource`, `MajorityVote`, `WeightedAverage` or `FirstPartyOverride`
  (or `NoConsensus`).
- `DisputeWindows::default()` gives 24 hours to dispute an automated
  resolution and 48 hours for a panel resolution; arbitrator decisions are
  final.

### Audit (`audit`)

`AuditLedger` appends events to a Sled-backed log, chains each event to the
previous one with SHA-256, signs each event with Ed25519 and can verify the
chain against a set of trusted keys (`verify_chain`, `verify_path`). See
[Audit ledger](../features/audit.md).

### Analytics (`analytics`, `data-engine`)

`analytics` stores `PriceObservation`s in an `AnalyticsStore` (in-memory, or
DuckDB with the `duckdb-backend` feature) and derives OHLCV bars, TWAP/VWAP,
volume profiles, correlation matrices, implied probability curves and
delta-of-delay heatmaps. `data-engine` exports orders, trades and positions to
Parquet and queries them with DuckDB.

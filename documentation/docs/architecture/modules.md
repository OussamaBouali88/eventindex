# Modules

The workspace has 21 crates under `crates/`. This page says what each one
contains today and whether a binary uses it.

## Binaries and runtime

### eventindex-core

The `eventindex` orchestrator binary. It loads and validates `eventindex.toml`
(see [Configuration](../getting-started/configuration.md)), builds the Ed25519
`KeyManager`, constructs the modules named in `--features`, starts them, runs a
periodic health check and an in-process message router, and stops them on
Ctrl+C.

Cargo features (one per optional module): `market-engine`,
`compliance-router`, `oracle`, `data-engine`, `api-gateway`, `audit`,
`reporting`. The default is `orchestrator` only.

```bash
cargo run -p eventindex-core --features market-engine,compliance-router -- \
  --config eventindex.toml --features market-engine,compliance-router
```

The first `--features` is Cargo's (what gets compiled); the second is the
binary's (what gets started).

### api-gateway

The terminal REST API library and the `eventindex-api` binary: axum routers
(`create_router`, `create_analytics_router`, `create_combined_router`),
`PortfolioService` with the demo dataset, CRR calculations, and analytics
handlers backed by `analytics::MemoryStore`. It also contains an unwired
`auth` module (see [Authentication](../api/authentication.md)). Routes are
listed in [REST API](../api/rest-api.md).

### mcp-server

The `eventindex-mcp` binary: an MCP server over stdio, built on `rmcp`, with
nine read-only tools backed by `api-gateway`, `compliance-router` and `fpa`.
See [MCP server](../integrations/mcp.md).

### shared

Types used across crates (orders, surfaces, positions, hedgers, messages),
`EventIndexError`, the async `Module` lifecycle trait and `HealthStatus`, and
Ed25519 key handling (`KeyManager`, `EventIndexKeypair`).

### messaging

Request/reply and pub/sub channel wrappers over NNG (`ChannelBuilder`,
`ReqClient`, `RepServer`, `Publisher`, `Subscriber`) and a module registry. No
other crate depends on it yet; the orchestrator currently routes messages
over in-process Tokio channels.

## Trading and risk

### market-engine

`MatchingEngine` with price-time priority, `OrderBook` / `MarketOrderBook`
price levels, and `MarketStorage` persisting orders, trades and positions to
Sled. Order types are `Limit`, `Market`, `IntervalClaim` and `EdgeStrike`. See
[Market Engine](../features/market-engine.md).

### compliance-router

Pre-trade compliance: `PolicyGraph` (blocked taxonomies, jurisdiction rules,
position limits, MNPI settings) and `ComplianceChecker`, which returns a
`ComplianceResult` with violations, warnings and required attestations. See
[Compliance](../features/compliance.md).

### eqc

Event Qualification Committee workflow: surface proposals
(`SurfaceProposal`), staged evaluation, committee votes and quorum, approved
surfaces and an audit trail, stored in Sled (`EQCStorage`). The compliance
checker takes EQC approval as an input (`SurfaceInfo::is_eqc_approved`); the
two crates are not linked directly.

### liquidity

Market-maker tooling: `LuaMMEngine` for Lua quoting strategies, `QuoteValidator`
and quote bands, `InventoryMonitor` with limits, and `MarketSurveillance`
alerts. See [Liquidity](../features/liquidity.md).

### mm-capital

Data model and logic for a market-maker programme: tiers, quote bands,
inventory limits (`InventoryManager`), rebate calculation (`RebateEngine`) and
daily P&L tracking.

### venue-gateway

Venue connectivity abstractions: the `VenueAdapter` trait (connect, submit,
cancel, modify, market data, positions, reconciliation), `FIXAdapter` and
`RESTAdapter` implementations, an `OrderRouter` with routing rules, and a
`MarketDataNormalizer`. **Connectivity is simulated**: the adapters do not
open network connections, and no real venue is integrated.

### broker-api

Library for managing third-party API clients: client permissions, a
`RateLimiter` (sliding window of request timestamps), a `WebhookManager` with retries, and usage metrics. It
does not serve HTTP.

## Resolution, audit and data

### oracle

`OracleFeed` submissions (optionally Ed25519-signed with `OracleSigner`),
`FeedAggregator` with confidence scoring, a three-stage dispute process
(automated, panel, arbitrator) and Sled storage. See
[Oracle System](../features/oracle.md).

### audit

`AuditLedger`: a Sled-backed event log with a SHA-256 hash chain and Ed25519
signatures, queries by actor, surface or time range, chain verification
against trusted keys and JSON export. See [Audit ledger](../features/audit.md).

### analytics

`AnalyticsStore` trait with in-memory and DuckDB (`duckdb-backend` feature)
backends; OHLCV, TWAP/VWAP, volume profiles, correlation, implied probability
curves (`ProbabilityCalculator`) and delta-of-delay heatmaps
(`HeatmapGenerator`). See [Analytics](../features/analytics.md).

### data-engine

Parquet export of orders, trades and positions (`ParquetExporter`), DuckDB
queries over them (`AnalyticsEngine`), and versioned system snapshots
(`SnapshotManager`) stored with a SHA-256 hash that is checked on load.

### reporting

Regulatory-style reports (compliance activity, position concentration, large
trader) with CSV, JSON and XML export.

### fpa

FP&A forecasting: `ForecastingScenario`, `MonteCarloEngine` (budget-at-risk,
VaR/CVaR), `HedgeOptimizer` and `WhatIfAnalyzer`. Used by the MCP
`simulate_hedge_scenario` tool.

### rwa-insurance

Parametric triggers (hurricane, outage, congestion, temperature,
precipitation), payout formulas, policies and claims. Its data-feed clients
(`NOAAClient`, `ISOClient`, `PortAuthorityClient`) return **simulated sample
data**; they do not call external services.

### enterprise-pilots

Data model for tracking pilot deployments: environments, surface
configuration, success criteria and milestones, feedback, and a
`PilotMonitor` for metrics and alerts. Library only.

## Tests

### integration-tests

Cross-crate tests and fixtures: oracle dispute workflows, liquidity load
tests and a market-maker simulation, plus Criterion benches
(`benches/liquidity_bench.rs`, `benches/oracle_bench.rs`). See
[Testing](../development/testing.md).

## Dependency overview

```mermaid
graph TD
    CORE[eventindex-core] --> SHARED[shared]
    CORE -.optional.-> ME[market-engine]
    CORE -.optional.-> CR[compliance-router]
    CORE -.optional.-> OR[oracle]
    CORE -.optional.-> DE[data-engine]
    CORE -.optional.-> GW[api-gateway]
    CORE -.optional.-> AU[audit]
    CORE -.optional.-> RP[reporting]

    GW --> ME
    GW --> AN[analytics]
    GW --> EQC[eqc]
    AN --> EQC
    FPA[fpa] --> AN
    LQ[liquidity] --> ME
    MCP[mcp-server] --> GW
    MCP --> CR
    MCP --> FPA
```

Every crate also depends on `shared`.

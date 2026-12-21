# Architecture Overview

EventIndex ships as a single Rust binary with feature-flagged modules. Deployments turn features on/off via `cargo build --features "mm,oracle,router,data"` style builds so enterprises, venues, and market makers all share the same deterministic surface.

## Runtime Topology

```
Enterprise Hedging Desk         Venue / MM Cluster
┌───────────────────────┐      ┌──────────────────────┐
│ CFO/CRO Terminal      │      │ Venue Gateways       │
│ REST/gRPC/WebSocket   │      │ Market Maker Engines │
└────────────┬──────────┘      └────────────┬─────────┘
             │ async-nng mesh               │
             └─────────────┬───────────────┘
                           │
                  ┌─────────▼────────┐
                  │ EventIndex Core  │
                  │ Orchestrator +   │
                  │ Module Loader    │
                  └────────┬─────────┘
                           │
                ┌──────────┴─────────────────────┐
                │ Feature Modules (Rust async)   │
                └────────────────────────────────┘
```

## Module Responsibilities

| Module | Function |
| --- | --- |
| Market Engine | Price-time matching with interval-claims ladder, edge strikes, and deterministic settlement. Plug-in hooks expose maker models (Lua/WASM). |
| Compliance Router | Policy graph + WASM policies, jurisdictional filters, MNPI/role gates, prohibited taxonomy enforcement, and EQC approvals. |
| Oracle Aggregation & Resolution Layer | Multi-source feeds (first-party adjudicators, newswire, gov APIs). Signed via Ed25519, staged through NNG pub-chain, committed to Rkyv snapshots. |
| Liquidity & Risk | Implied probability calculations, Brier/Kelly adjustments, quote analytics, and MM telemetry. |
| API Gateway | REST, gRPC, WebSocket, and NNG endpoints with per-role auth; CFO/CRO terminal relies on this for portfolio state. |
| Analytics Engine | Abstracted storage layer (MemoryStore/DuckDB backends), probability curve calculations (Market Price, VWAP, Bayesian, Ensemble), delta-of-delay heatmaps, and real-time OHLCV pipeline. |
| FP&A Integration | Monte Carlo simulation for scenario modeling, hedge optimization (MinimizeVariance, MinimizeVaR, MinimizeCVaR, MaximizeSharpe), what-if analysis, and cost-benefit analysis. |
| RWA/Insurance | Parametric trigger engine with external data feeds (NOAA, ISO, Port Authority), automated claim generation, and stepped/linear/fixed payout formulas. |
| Data/Forecasting | DuckDB + Parquet analytics for implied curves, variance forecasts, EVT/Bayesian/probit ensembles, and hedged vs unhedged delta visualizations. |
| Storage Layer | sled for hot state (orders, positions), Rkyv snapshots with SHA-256 integrity hashes, S3 Parquet for cold ledger. |
| Reporting | sqlx-backed schemas for CFTC Core Principle reports (CA, PCR, LTR) and venue surveillance exports. |
| Audit/Attestation | Tamper-evident audit log (SHA-256 hash chain, Ed25519 signatures checked against trusted keys), queries and JSON export for regulators and internal audit. See [Audit ledger](../documentation/docs/features/audit.md) for what verification does and does not prove. |

## Messaging Fabric

- `async-nng` transports host Req/Rep control planes and Pub/Sub settlement/market feeds.
- Backpressure-aware relays connect enterprise intranets to venue clouds; geofenced relays enforce jurisdiction rules.
- Market data channels support zero-copy fan-out to CFO dashboards, MM risk engines, and archival writers simultaneously.

## Data Flow

1. **Order Ingestion:** Hedger submits via terminal → Compliance Router validates taxonomy, MNPI status, and region.
2. **Matching:** Approved orders enter the Market Engine; maker quotes stream through the same core using maker feature flags.
3. **State Capture:** Every match updates sled; snapshots roll into Rkyv for deterministic replay at configurable intervals.
4. **Resolution:** Oracle Aggregation & Resolution Layer emits signed updates; dispute ladder escalates to human panel when needed; final results update ledger.
5. **Analytics:** Parquet batches stream into DuckDB for CFO variance reporting, MM scorecards, and forecasting retraining.
6. **Reporting:** sqlx jobs materialize CFTC filings and enterprise audit packs.

## Deployment Model

- **Single Binary:** simplifies SOC2/SOX attestations and allows blue/green rollouts without coordinating microservice fleets.
- **Feature Flags:** e.g., `--features mm` for maker engines on the venue cluster, `--features router,data` for enterprise hedging deployments.
- **Observability:** structured logs plus metrics on order latency, compliance rejections, oracle freshness, and MM inventory bounds. Exporters integrate with Prometheus and OpenTelemetry.

## Security

- Ed25519 identities per market domain and per oracle feed.
- Rkyv snapshots are stored with a SHA-256 hash that is checked on load. The hash detects accidental or casual changes to a snapshot file; it is not a signature, so someone who can write both the file and the snapshot index can replace both.
- Policy-managed secrets for venue connectivity, with hardware-backed key storage recommended for production venues.

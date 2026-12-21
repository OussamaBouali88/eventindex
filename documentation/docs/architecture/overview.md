# Architecture Overview

EventIndex is a Cargo workspace of 21 crates. Most crates are libraries with
their own unit tests; three binaries put parts of them in front of users.

!!! note "Pre-1.0"
    Several crates are more complete than the binaries that use them. The
    terminal API and MCP server run on an in-memory demo dataset, venue
    connectivity is simulated, and the orchestrator starts library modules
    without exposing any network service. [Data Flow](data-flow.md) spells out
    what is wired together today.

## Binaries

```mermaid
graph TB
    subgraph Clients
        HTTP[HTTP clients / Python SDK]
        MCPC[MCP clients and agents]
    end

    subgraph Binaries
        API["eventindex-api<br/>(api-gateway)"]
        MCP["eventindex-mcp<br/>(mcp-server)"]
        ORCH["eventindex<br/>(eventindex-core)"]
    end

    subgraph Libraries
        PS[PortfolioService<br/>demo data]
        AN[analytics<br/>MemoryStore]
        CR[compliance-router]
        FPA[fpa<br/>Monte Carlo]
        MODS[market-engine, oracle,<br/>data-engine, audit, reporting]
    end

    HTTP --> API
    MCPC -->|stdio| MCP
    API --> PS
    API --> AN
    MCP --> PS
    MCP --> CR
    MCP --> FPA
    ORCH -->|--features| MODS
    ORCH -->|--features| CR
```

| Binary | Crate | What it does |
|---|---|---|
| `eventindex-api` | `api-gateway` | axum REST API for the CFO/CRO terminal: portfolio, CRR, exposures, routing controls, surfaces, analytics. Demo data, no auth. |
| `eventindex-mcp` | `mcp-server` | MCP server over stdio (built on `rmcp`) with nine read-only tools: portfolio queries, pre-trade compliance checks, Monte Carlo hedge simulation. |
| `eventindex` | `eventindex-core` | Loads `eventindex.toml`, starts the modules named in `--features` (if compiled in), runs periodic health checks and in-process message routing until Ctrl+C. |

The binaries are independent processes; none of them calls another.

## Design principles

- **One crate per domain.** Matching, compliance, oracle resolution, audit,
  analytics and so on each live in their own crate with their own tests.
- **Common lifecycle.** Modules implement the `Module` trait from `shared`
  (`start`, `stop`, `health_check`), which the orchestrator drives.
- **Compile-time module selection.** `eventindex-core` has one Cargo feature
  per module; only compiled-in modules can be enabled with `--features`.
- **Signed records.** Oracle feeds and audit events use Ed25519 signatures
  (`ed25519-dalek`); the audit ledger is a SHA-256 hash chain verified
  against trusted keys (see [Audit ledger](../features/audit.md)).
- **Async.** Everything runs on Tokio.

## Technology stack

| Layer | Technology | Used in |
|---|---|---|
| Language | Rust (stable, edition 2021) | all |
| Async runtime | Tokio | all |
| HTTP | axum 0.7, tower-http (CORS, tracing) | `api-gateway` |
| MCP | `rmcp` | `mcp-server` |
| Embedded storage | Sled | `market-engine`, `oracle`, `audit`, `eqc`, `data-engine`, `liquidity` |
| Analytics | DuckDB (bundled), Apache Parquet | `analytics` (`duckdb-backend` feature), `data-engine` |
| Scripting | Lua 5.4 via `mlua` | `liquidity` |
| Cryptography | Ed25519 (`ed25519-dalek`) | `shared`, `oracle`, `audit` |
| Messaging | NNG (`nng` crate) | `messaging` (not yet used by other crates) |

## Next steps

- [Modules](modules.md): what each crate contains
- [Data Flow](data-flow.md): request paths through each binary
- [Deployment](../operations/deployment.md): container images

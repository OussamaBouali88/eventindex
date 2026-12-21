# Roadmap

EventIndex is pre-1.0. This page separates what the repository does today
from the engineering work still ahead. It is a statement of direction, not a
commitment to dates.

## In the repository today

- **Matching and storage:** price-time matching for interval claims and edge
  strikes, sled-backed hot state, rkyv snapshots for deterministic replay.
- **Compliance router:** policy graph with blocked taxonomies, jurisdiction
  and retail rules, hedger tiers, EQC approval, position and notional limits,
  MNPI attestation; policy can be swapped at runtime.
- **EQC workflow:** surface proposals, staged review, committee votes with
  quorum, activate/suspend/delist.
- **Oracle and disputes:** signed feed aggregation, automated resolution and
  a dispute ladder (panel, arbitrator) with time windows.
- **Audit ledger:** append-only, sequence-numbered events in a SHA-256 hash
  chain, Ed25519-signed and verified against a set of trusted keys.
- **Analytics and FP&A:** implied probability curves, delta-of-delay heatmaps,
  OHLCV/TWAP/VWAP, Monte Carlo budget-at-risk and a hedge optimiser.
- **Data:** Parquet export and embedded DuckDB queries.
- **Reporting:** Postgres (sqlx) schemas and queries for activity,
  position-concentration and large-trader reports.
- **Interfaces:** terminal REST API on an in-memory demo dataset, a read-only
  MCP server, a Python SDK and an OpenAPI 3.1 spec.

## Next

- **Persistence for the terminal API.** Serve portfolios, exposures and
  surfaces from the storage layer instead of the in-memory demo dataset.
- **Authentication and authorisation** for the REST API (it is currently
  unauthenticated and meant for local use).
- **Orchestrator wiring.** Route messages between modules end to end, with
  integration tests that start the orchestrator with several modules enabled.
- **Real oracle feeds.** Replace stubbed feeds (including the parametric
  weather, grid and port-congestion feeds) with source adapters that verify
  publisher signatures.
- **Venue adapters.** Connectivity is simulated today. A real FIX or REST
  adapter would need certification against a specific regulated venue and is
  out of scope until the items above are done.
- **Reporting validation.** Golden-file tests for the generated reports.

## Ongoing

- **Security:** key rotation, hardware-backed key storage, dependency audits
  (`cargo audit` runs weekly in CI).
- **Compliance:** policy graph hot reload from configuration, MNPI audit
  trails.
- **Analytics:** more forecasting models and calibration checks.

Suggestions and pull requests are welcome; see
[CONTRIBUTING.md](../CONTRIBUTING.md).

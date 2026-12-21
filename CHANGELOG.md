# Changelog

## [Unreleased]

### Added

- Example: hold hedge orders above a notional threshold for human sign-off with closegate's tool-call gate (#86).

### Fixed

- Audit events and data-engine snapshots are hashed with SHA-256 over a documented, domain-separated canonical encoding instead of Rust's 64-bit `DefaultHasher`, each audit event is chained to the previous event's hash, and audit verification accepts only signatures from the ledger's trusted keys (#19). Events and snapshots written by earlier releases still load and are reported as legacy (`ChainStatus::ValidWithLegacyHashes`, `SnapshotHashStatus::LegacyHash`) rather than as valid. See `documentation/docs/features/audit.md`.
- The portfolio view and CRR dashboard no longer report hard-coded or generated numbers: `hedge_ratio`, CRR and the hedged-versus-unhedged comparison are computed from each position's payout against the exposure that names its surface, `hedged_exposure`, `unhedged_exposure` and `reduction_amount` mean what their names say, `hedge_cost` is the positions' cost basis instead of an assumed 2%, `win_rate` and `avg_hold_time_hours` are `null` until trade history is stored, and `crr_trend` is empty instead of a synthetic series (#31).

# Changelog

## [Unreleased]

### Added

- `check_event_window` MCP tool: the scheduled events in the `--events` file that affect an asset in a UTC time window, with no hedger or attestation input (#92).
- `--events <file>` on `eventindex-api` and `eventindex-mcp`: list the scheduled events in a JSON or CSV file, with absolute dates, instead of the demo surfaces, and report the file's sha256 at start-up (#90).
- Example: hold hedge orders above a notional threshold for human sign-off with closegate's tool-call gate (#86).

### Changed

- Surveillance: the spoofing, wash-trade and excessive-quoting windows and minimums are fields on `SurveillanceThresholds`; the defaults keep the previous values (#99).
- With `--events`, `event_set_hash` in `check_order_compliance` and `get_compliance_policy` is the sha256 of the events file, so it changes when an event moves by a few hours (#92).

### Fixed

- `ComplianceChecker::check` now evaluates the policy's time rules instead of ignoring them: `TradingHours` (in the rule's IANA time zone, `TradingHoursViolation`), `BlackoutPeriod` (`[start, end)`, `BlackoutPeriod` with the reason) and `PreEventFreeze` (`[event - hours_before, event)` for the surface's event and any event on the same asset, `BlackoutPeriod`). Rules are checked at the new `OrderInfo::order_time` rather than the system clock, against the new `SurfaceInfo::event_times`; a malformed rule blocks every order. `check_order_compliance` takes optional `order_time` and `assets` and returns these violations (#91).
- Audit events and data-engine snapshots are hashed with SHA-256 over a documented, domain-separated canonical encoding instead of Rust's 64-bit `DefaultHasher`, each audit event is chained to the previous event's hash, and audit verification accepts only signatures from the ledger's trusted keys (#19). Events and snapshots written by earlier releases still load and are reported as legacy (`ChainStatus::ValidWithLegacyHashes`, `SnapshotHashStatus::LegacyHash`) rather than as valid. See `documentation/docs/features/audit.md`.
- The portfolio view and CRR dashboard no longer report hard-coded or generated numbers: `hedge_ratio`, CRR and the hedged-versus-unhedged comparison are computed from each position's payout against the exposure that names its surface, `hedged_exposure`, `unhedged_exposure` and `reduction_amount` mean what their names say, `hedge_cost` is the positions' cost basis instead of an assumed 2%, `win_rate` and `avg_hold_time_hours` are `null` until trade history is stored, and `crr_trend` is empty instead of a synthetic series (#31).

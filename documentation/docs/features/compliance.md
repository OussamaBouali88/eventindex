# Compliance

The `compliance-router` crate runs pre-trade checks for bona fide hedgers:
blocked event taxonomies, jurisdiction and retail rules, hedger tier, Event
Qualification Committee (EQC) approval, position and notional limits, and
MNPI attestation. The policy lives in a `PolicyGraph`; `ComplianceChecker`
evaluates an order against it.

You can run the checks without writing Rust through the MCP server's
`get_compliance_policy` and `check_order_compliance` tools (see
[MCP server](../integrations/mcp.md)). The terminal REST API does not call
the compliance router.

## Default policy

`PolicyGraph::new()` builds the default policy.

**Blocked taxonomies** (matched case-insensitively against a surface's
taxonomy): `sports`, `entertainment`, `gaming`, `elections`, `celebrity`.

**Jurisdiction rules** (ISO 3166-1 alpha-2 codes):

| Code | Retail | Institutional | Position limit multiplier | Required disclosures |
|------|--------|---------------|---------------------------|----------------------|
| `US` | blocked | allowed | 1.0 | `CFTC_RISK_DISCLOSURE`, `HEDGER_CERTIFICATION` |
| `GB` | blocked | allowed | 0.5 | `FCA_RISK_WARNING`, `CAPITAL_AT_RISK` |
| EU member states (`DE`, `FR`, `IT`, `ES`, `NL`, `BE`, `AT`, `IE`, `PT`, `FI`, `SE`, `DK`, `PL`) | blocked | allowed | 0.5 | `MIFID_RISK_DISCLOSURE`, `ESMA_WARNING` |
| `CA` | blocked | allowed | 0.75 | `CSA_RISK_ACKNOWLEDGMENT` |
| `AU` | blocked | allowed | 0.5 | `ASIC_PDS_REQUIRED` |
| `SG` | blocked | allowed | 0.5 | `MAS_RISK_DISCLOSURE` |

Jurisdictions without a rule are not restricted by the jurisdiction and
retail checks.

**Position limits** (`PositionLimits`): 10,000 contracts per hedger per
surface, 100,000 contracts in total, $10M notional, 25% concentration. The
per-surface and notional limits are scaled by the jurisdiction's multiplier.

**MNPI** (`MNPIConfig`): pre-order attestation required for the roles
`executive`, `insider` and `board_member` and for any surface in
`enhanced_surfaces`; an attestation is valid for 24 hours.

## Configuring the policy

`[modules.compliance_router]` in `eventindex.toml` extends the default
policy:

```toml
[modules.compliance_router]
blocked_taxonomies = ["crime", "mass-casualty", "lottery"]
blocked_jurisdictions = ["GB", "EU", "CA", "AU", "SG"]
```

- `blocked_taxonomies` is added to the default blocked set
  (`PolicyGraph::block_taxonomies`).
- `blocked_jurisdictions` blocks retail participation in each listed
  jurisdiction (`PolicyGraph::block_retail_jurisdictions`). Codes must be
  ISO 3166-1 alpha-2; use `GB` for the United Kingdom (`UK` is rejected).
  `EU` is accepted as shorthand for the EU member states in the default
  policy. A code with no existing rule gets one that allows institutional
  hedgers only. An invalid code is a configuration error.

The `eventindex` orchestrator applies both lists when the
`compliance-router` module is enabled. `eventindex-mcp --config <file>` (or
`EVENTINDEX_CONFIG`) applies `blocked_taxonomies`. The other keys in the
section (`policy_refresh_interval_secs`, `wasm_module_timeout_ms`,
`max_wasm_memory_mb`) are parsed but not used. See
[Configuration](../getting-started/configuration.md).

## Check order

`ComplianceChecker::check(&ComplianceContext)` stops at the first failing
check:

| # | Check | Outcome on failure (`ViolationType`) |
|---|-------|--------------------------------------|
| 1 | Hedger's `compliance_status` is not `Approved` (`Pending`, `Suspended` or `Rejected`) | Rejected (`HedgerNotApproved`) |
| 2 | Surface taxonomy is blocked | Rejected (`TaxonomyBlock`) |
| 3 | The hedger's jurisdiction has no rule in the policy, or its rule disallows institutional trading | Rejected (`UnknownJurisdiction` or `JurisdictionBlock`) |
| 4 | Hedger is retail and the jurisdiction blocks retail | Rejected (`RetailBlock`) |
| 5 | Hedger is `Tier3` (read-only) | Rejected (`InsufficientTier`) |
| 6 | Surface is not EQC-approved | Rejected (`SurfaceNotApproved`) |
| 7 | The order leaves the absolute position above the per-surface limit without reducing it, or order notional exceeds the notional limit | Rejected (`PositionLimitExceeded`) |
| 8 | MNPI attestation required and no valid `MNPI_ATTESTATION` supplied | `RequiresAttestation`, with an `AttestationRequirement` |

The check fails closed. A hedger whose status is not `Approved` is blocked,
and so is a hedger whose jurisdiction code has no rule in the policy (a typo,
`XX`, or a country nobody has added yet), retail or institutional.
`ComplianceRouter::is_jurisdiction_allowed` likewise returns `false` for a
code with no rule.

An approved result can still carry warnings: `POSITION_LIMIT_WARNING` above
80% of the jurisdiction's per-surface limit, and one `REQUIRED_DISCLOSURE` per disclosure
for the hedger's jurisdiction.

```rust
use compliance_router::{
    ComplianceChecker, ComplianceContext, HedgerInfo, OrderInfo, SurfaceInfo,
};
use eventindex_shared::types::{ComplianceStatus, HedgerTier, OrderSide};
use std::collections::HashMap;

let checker = ComplianceChecker::with_default_policy();
let result = checker.check(&ComplianceContext {
    hedger: HedgerInfo {
        id: "HEDGE-PHARMA-001".into(),
        tier: HedgerTier::Tier1,
        jurisdiction: "US".into(),
        roles: vec!["treasury".into()],
        is_retail: false,
        compliance_status: ComplianceStatus::Approved,
    },
    surface: SurfaceInfo {
        id: "FDA-APPROVAL-XYZ-2025".into(),
        taxonomy: "regulatory".into(),
        surface_type: "fda".into(),
        is_eqc_approved: true,
    },
    order: OrderInfo {
        id: "ord-1".into(),
        side: OrderSide::Buy,
        quantity: 1_000,
        price: Some(45),
        notional_value: 450.0,
    },
    existing_positions: HashMap::new(),
    attestations: vec![],
});
assert!(result.approved);
```

Quick checks: `check_taxonomy_only(taxonomy)` and
`check_jurisdiction_only(jurisdiction, is_retail)`. `ComplianceRouter`
wraps a checker as an orchestrator module and exposes `check_compliance`,
`is_taxonomy_allowed`, `is_jurisdiction_allowed` and `update_policy`.

## Not implemented

`PolicyGraph` also has types for policy nodes and edges, static rules,
rate limits, trading-hours and blackout rules (`RateLimitRule`, `TimeRule`,
...), but `ComplianceChecker::check` does not evaluate them. There is no
concentration, daily-volume or margin check, no limit-override or trading-halt
API, and no WASM policy runtime.

## Related crates

- `eqc`: the Event Qualification Committee workflow that approves surfaces
  (proposal, staged evaluation, committee votes with quorum).
- `audit`: an append-only audit ledger with a SHA-256 hash chain,
  Ed25519-signed events and verification against trusted keys (see
  [Audit ledger](audit.md)).
- `reporting`: large-trader, position-concentration and compliance-activity
  reports exported as JSON, CSV or XML.

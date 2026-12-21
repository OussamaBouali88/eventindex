# Audit Ledger

The `audit` crate keeps an append-only log of events (orders, trades,
compliance decisions, resolutions, security events) in a Sled database.
`AuditLedger::append` gives each event the next sequence number, hashes it,
chains it to the previous event and signs it with the ledger's Ed25519 key.

## What verification proves

`AuditLedger::verify_chain(start_sequence)` reads every stored event in
sequence order and checks that:

- the event is signed by a key in the ledger's trusted key set (the ledger's
  own key plus any keys added with `with_trusted_keys`), and the signature is
  valid;
- the stored `event_hash` matches the event's contents;
- each event's `previous_hash` equals the stored hash of the event before it,
  sequence numbers are contiguous, and (when verifying from sequence 1) the
  ledger starts at sequence 1 from a genesis hash;
- no legacy-hashed event follows a SHA-256 event.

If all checks pass, nobody without a trusted signing key has changed,
inserted, reordered or deleted (other than at the end) any of the checked
events. In other words the ledger is **tamper-evident** against someone who
can write to the database but does not hold a trusted signing key.

Verification does **not** prove:

- **That the newest events are still there.** Removing events from the end
  leaves a shorter chain that still verifies. To detect this, record
  `AuditLedger::chain_head()` (the hash of the last event) somewhere the
  database writer cannot change, and compare it later.
- **Anything about a writer who holds a trusted signing key.** Such a writer
  can rewrite and re-sign the ledger. Keep signing keys out of reach of the
  database host where you can, and trust only the keys you need.
- **That events were true when written.** The ledger records what it was
  given.

The `Audit` module generates a new signing key every time it starts unless
you pass one with `Audit::with_signing_key`. For a persistent ledger, pass a
stable key (and the public keys of any earlier keys with
`with_trusted_keys`), or events from earlier runs are reported as signed by an
untrusted key.

## Verifying with the public key only

`AuditLedger::verify_path(path, &trusted_public_keys, start_sequence)` opens
a stored ledger and verifies it without the private key. The ledger must not
be open elsewhere in the same process.

## Results

`ChainVerificationResult` has:

| Field | Meaning |
|-------|---------|
| `status` | `Valid`: every event uses SHA-256 and passed. `ValidWithLegacyHashes`: no check failed, but some events use the legacy hash (see below). `Invalid`: at least one check failed. |
| `is_valid` | `true` only for `Valid`. |
| `errors` | `InvalidSignature`, `UntrustedSigner`, `InvalidHash`, `BrokenChain`, `MissingEvents`, `HashDowngrade`, `InvalidGenesis`, each with the sequence number. |
| `legacy_events` | Sequence numbers of events with a legacy hash. |
| `verified_count` | Number of events checked. |

`AuditLedger::verify_event(&event)` checks one event (signer trusted,
signature, hash) and returns `false` for an event signed by an untrusted key.

## Hash format (version 2)

`event_hash` is the 7 bytes `sha256:` followed by the 32-byte SHA-256 digest
of the event's canonical encoding (`AuditEvent::canonical_bytes`). The Ed25519
signature is over the full `event_hash` value, and the next event stores it
as its `previous_hash`.

In the encoding, integers are big-endian, `bytes(x)` is the length of `x` as
a `u64` followed by `x`, and `opt(x)` is a `0x00` byte for `None` or a `0x01`
byte followed by `x`. Fields are written in this order:

1. `bytes("eventindex/audit-event/v2")`, the domain-separation tag
2. `id`: 16 UUID bytes
3. `sequence`: `u64`
4. `timestamp`: Unix seconds as `i64`, then sub-second nanoseconds as `u32`
5. `event_type`: `bytes(variant name)`, then `opt(bytes(event_name))`, which
   is present only for `Custom`
6. `severity`: `bytes(variant name)`
7. `actor`: `bytes(UTF-8)`
8. `surface_id`: `opt(bytes(UTF-8))`
9. `order_id`: `opt(16 UUID bytes)`
10. `trade_id`: `opt(16 UUID bytes)`
11. `payload_json`: `bytes(UTF-8)`
12. `signer_key`: `bytes(32-byte Ed25519 public key)`
13. `previous_hash`: `bytes(stored hash of the previous event)`

The first event of a new ledger has `previous_hash` = `sha256:` followed by
32 zero bytes.

## Snapshots

`data-engine`'s `SnapshotManager` stores each snapshot file's hash in the
snapshot index as `sha256:` followed by the lowercase hex SHA-256 digest of
`u64(len(tag)) || tag || u64(len(data)) || data`, where `tag` is
`eventindex/snapshot/v2` and `data` is the exact file bytes. `load_snapshot`
and `verify_snapshot` check it. The snapshot hash is not signed: it detects
changes to the file, but someone who can write both the file and the index
can replace both.

## Legacy data

Releases before this change hashed events and snapshots with Rust's
`DefaultHasher`: a 64-bit SipHash with fixed, public keys. It is not
collision-resistant and its output can change between Rust releases.

- **Audit events** written by those releases keep their 8-byte hash. They
  still load and are still checked (trusted signer, signature, legacy hash,
  chain), but `verify_chain` lists them in `legacy_events` and reports
  `ValidWithLegacyHashes` rather than `Valid`. They cannot be re-hashed
  without re-signing history. New events appended to an existing ledger use
  SHA-256 and chain onto the last legacy event.
- **Snapshots** with a legacy hash still load (with a warning).
  `verify_snapshot` reports `hash_status: LegacyHash`, `valid: false` and a
  `warning`. To upgrade one, load it and create a new snapshot from it, then
  delete the old one.

If your ledger was written with keys generated at each start (the `Audit`
module's previous behaviour), verification now reports the earlier events as
`UntrustedSigner` unless you add those public keys (stored in each event's
`signer_key`) with `with_trusted_keys`, after satisfying yourself that they
are yours. To start a fully SHA-256 ledger, export the old ledger with
`export_json`, keep the export and its chain head somewhere safe, and open a
new ledger in a fresh directory.

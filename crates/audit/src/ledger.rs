use crate::events::*;
use anyhow::{anyhow, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sled::{Db, Tree};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use tracing::{debug, info, warn};

/// Tree names for sled storage
const EVENTS_TREE: &str = "audit_events";
const INDEX_BY_ACTOR: &str = "index_actor";
const INDEX_BY_SURFACE: &str = "index_surface";
const INDEX_BY_TYPE: &str = "index_type";
const METADATA_TREE: &str = "audit_metadata";

/// Append-only audit ledger: each event is hashed with SHA-256, chained to
/// the previous event's hash and signed with Ed25519.
///
/// Verification is tamper-evident against anyone who does not hold a trusted
/// signing key: changing, inserting or reordering stored events is reported
/// by [`AuditLedger::verify_chain`]. It cannot detect events removed from the
/// end of the ledger unless the caller compares the result with a chain head
/// ([`AuditLedger::chain_head`]) recorded elsewhere, and it cannot detect
/// rewrites by someone holding a trusted signing key.
pub struct AuditLedger {
    db: Db,
    events: Tree,
    index_actor: Tree,
    index_surface: Tree,
    index_type: Tree,
    metadata: Tree,
    signing_key: SigningKey,
    verifying_key: VerifyingKey,
    trusted_keys: Vec<VerifyingKey>,
    sequence: AtomicU64,
    last_hash: std::sync::RwLock<Vec<u8>>,
}

impl AuditLedger {
    /// Open or create an audit ledger at the given path
    pub fn open<P: AsRef<Path>>(path: P, signing_key: SigningKey) -> Result<Self> {
        let db =
            sled::open(path.as_ref()).map_err(|e| anyhow!("Failed to open audit ledger: {}", e))?;

        let events = db.open_tree(EVENTS_TREE)?;
        let index_actor = db.open_tree(INDEX_BY_ACTOR)?;
        let index_surface = db.open_tree(INDEX_BY_SURFACE)?;
        let index_type = db.open_tree(INDEX_BY_TYPE)?;
        let metadata = db.open_tree(METADATA_TREE)?;

        let verifying_key = signing_key.verifying_key();

        // Recover sequence number from metadata
        let sequence = match metadata.get(b"sequence")? {
            Some(bytes) => {
                let seq: u64 = bincode::deserialize(&bytes)?;
                AtomicU64::new(seq)
            }
            None => AtomicU64::new(0),
        };

        // Recover last hash from metadata
        let last_hash = match metadata.get(b"last_hash")? {
            Some(bytes) => bytes.to_vec(),
            None => genesis_hash(),
        };

        info!(
            path = ?path.as_ref(),
            sequence = sequence.load(Ordering::SeqCst),
            "Audit ledger opened"
        );

        Ok(Self {
            db,
            events,
            index_actor,
            index_surface,
            index_type,
            metadata,
            signing_key,
            verifying_key,
            trusted_keys: vec![verifying_key],
            sequence,
            last_hash: std::sync::RwLock::new(last_hash),
        })
    }

    /// Create a temporary in-memory ledger (for testing)
    pub fn open_temporary(signing_key: SigningKey) -> Result<Self> {
        let config = sled::Config::new().temporary(true);
        let db = config.open()?;

        let events = db.open_tree(EVENTS_TREE)?;
        let index_actor = db.open_tree(INDEX_BY_ACTOR)?;
        let index_surface = db.open_tree(INDEX_BY_SURFACE)?;
        let index_type = db.open_tree(INDEX_BY_TYPE)?;
        let metadata = db.open_tree(METADATA_TREE)?;

        let verifying_key = signing_key.verifying_key();

        debug!("Temporary audit ledger created");

        Ok(Self {
            db,
            events,
            index_actor,
            index_surface,
            index_type,
            metadata,
            signing_key,
            verifying_key,
            trusted_keys: vec![verifying_key],
            sequence: AtomicU64::new(0),
            last_hash: std::sync::RwLock::new(genesis_hash()),
        })
    }

    /// Also trust events signed by these keys (for example the keys a ledger
    /// was written with before a key rotation). The ledger's own key is
    /// always trusted.
    pub fn with_trusted_keys(mut self, keys: impl IntoIterator<Item = VerifyingKey>) -> Self {
        for key in keys {
            if !self.trusted_keys.contains(&key) {
                self.trusted_keys.push(key);
            }
        }
        self
    }

    /// The public key this ledger signs new events with.
    pub fn verifying_key(&self) -> VerifyingKey {
        self.verifying_key
    }

    /// Keys whose signatures [`AuditLedger::verify_event`] and
    /// [`AuditLedger::verify_chain`] accept.
    pub fn trusted_keys(&self) -> &[VerifyingKey] {
        &self.trusted_keys
    }

    /// The stored hash of the last appended event (or the genesis hash for
    /// an empty ledger). Record it outside the ledger to be able to detect
    /// later removal of events from the end.
    pub fn chain_head(&self) -> Vec<u8> {
        self.last_hash.read().unwrap().clone()
    }

    /// Generate a new signing key
    pub fn generate_signing_key() -> SigningKey {
        use rand::rngs::OsRng;
        SigningKey::generate(&mut OsRng)
    }

    /// Append an event to the ledger
    pub fn append(&self, builder: AuditEventBuilder) -> Result<AuditEvent> {
        // Get next sequence number
        let sequence = self.sequence.fetch_add(1, Ordering::SeqCst) + 1;

        // Get previous hash
        let previous_hash = {
            let hash = self.last_hash.read().unwrap();
            hash.clone()
        };

        // Build and sign the event
        let event = builder.build_with_context(
            sequence,
            previous_hash,
            self.verifying_key.to_bytes().to_vec(),
            |data| self.signing_key.sign(data).to_bytes().to_vec(),
        );

        // Store the event
        self.store_event(&event)?;

        // Update last hash
        {
            let mut hash = self.last_hash.write().unwrap();
            *hash = event.event_hash.clone();
        }

        // Update metadata
        self.metadata
            .insert(b"sequence", bincode::serialize(&sequence)?)?;
        self.metadata
            .insert(b"last_hash", event.event_hash.as_slice())?;

        debug!(
            event_id = %event.id,
            sequence = event.sequence,
            event_type = ?event.event_type,
            "Event appended to audit ledger"
        );

        Ok(event)
    }

    /// Store an event and update indexes
    fn store_event(&self, event: &AuditEvent) -> Result<()> {
        let key = Self::sequence_key(event.sequence);
        let value = bincode::serialize(event)?;

        // Store event
        self.events.insert(key, value)?;

        // Update actor index
        let actor_key = format!("{}:{:016x}", event.actor, event.sequence);
        self.index_actor.insert(actor_key.as_bytes(), &key)?;

        // Update surface index
        if let Some(ref surface_id) = event.surface_id {
            let surface_key = format!("{}:{:016x}", surface_id, event.sequence);
            self.index_surface.insert(surface_key.as_bytes(), &key)?;
        }

        // Update type index
        let type_key = format!("{:?}:{:016x}", event.event_type, event.sequence);
        self.index_type.insert(type_key.as_bytes(), &key)?;

        Ok(())
    }

    /// Get an event by sequence number
    pub fn get(&self, sequence: SequenceNumber) -> Result<Option<AuditEvent>> {
        let key = Self::sequence_key(sequence);
        match self.events.get(key)? {
            Some(bytes) => {
                let event: AuditEvent = bincode::deserialize(&bytes)?;
                Ok(Some(event))
            }
            None => Ok(None),
        }
    }

    /// Get an event by ID
    pub fn get_by_id(&self, id: &AuditEventId) -> Result<Option<AuditEvent>> {
        // Scan for the event (could be optimized with an ID index)
        for result in self.events.iter() {
            let (_, bytes) = result?;
            let event: AuditEvent = bincode::deserialize(&bytes)?;
            if &event.id == id {
                return Ok(Some(event));
            }
        }
        Ok(None)
    }

    /// Query events matching criteria
    pub fn query(&self, query: &AuditQuery) -> Result<Vec<AuditEvent>> {
        let mut results = Vec::new();
        let offset = query.offset.unwrap_or(0);
        let limit = query.limit.unwrap_or(1000);
        let mut skipped = 0;

        for result in self.events.iter() {
            let (_, bytes) = result?;
            let event: AuditEvent = bincode::deserialize(&bytes)?;

            if query.matches(&event) {
                if skipped < offset {
                    skipped += 1;
                    continue;
                }

                results.push(event);

                if results.len() >= limit {
                    break;
                }
            }
        }

        Ok(results)
    }

    /// Get events by actor
    pub fn get_by_actor(&self, actor: &str, limit: usize) -> Result<Vec<AuditEvent>> {
        let prefix = format!("{}:", actor);
        let mut results = Vec::new();

        for result in self.index_actor.scan_prefix(prefix.as_bytes()) {
            let (_, key) = result?;
            if let Some(bytes) = self.events.get(&key)? {
                let event: AuditEvent = bincode::deserialize(&bytes)?;
                results.push(event);
                if results.len() >= limit {
                    break;
                }
            }
        }

        Ok(results)
    }

    /// Get events by surface
    pub fn get_by_surface(&self, surface_id: &str, limit: usize) -> Result<Vec<AuditEvent>> {
        let prefix = format!("{}:", surface_id);
        let mut results = Vec::new();

        for result in self.index_surface.scan_prefix(prefix.as_bytes()) {
            let (_, key) = result?;
            if let Some(bytes) = self.events.get(&key)? {
                let event: AuditEvent = bincode::deserialize(&bytes)?;
                results.push(event);
                if results.len() >= limit {
                    break;
                }
            }
        }

        Ok(results)
    }

    /// Verify one event: its signer is a trusted key, its stored hash
    /// matches its contents, and its signature is valid.
    ///
    /// Returns `Ok(false)` for an event signed by a key this ledger does not
    /// trust. Legacy (pre-SHA-256) events that pass return `Ok(true)`; use
    /// [`AuditLedger::verify_chain`] to have them reported as legacy.
    pub fn verify_event(&self, event: &AuditEvent) -> Result<bool> {
        match check_event(event, &self.trusted_keys) {
            Ok(_) => Ok(true),
            Err(EventFault::Malformed(msg)) => Err(anyhow!(msg)),
            Err(_) => Ok(false),
        }
    }

    /// Verify chain integrity from a starting sequence, accepting only
    /// signatures from [`AuditLedger::trusted_keys`].
    pub fn verify_chain(&self, start_sequence: SequenceNumber) -> Result<ChainVerificationResult> {
        verify_stored_events(&self.events, &self.trusted_keys, start_sequence)
    }

    /// Verify the ledger stored at `path` without its private key, accepting
    /// only signatures from `trusted_keys`. The ledger must not be open
    /// elsewhere in this process.
    pub fn verify_path<P: AsRef<Path>>(
        path: P,
        trusted_keys: &[VerifyingKey],
        start_sequence: SequenceNumber,
    ) -> Result<ChainVerificationResult> {
        let db =
            sled::open(path.as_ref()).map_err(|e| anyhow!("Failed to open audit ledger: {}", e))?;
        let events = db.open_tree(EVENTS_TREE)?;
        verify_stored_events(&events, trusted_keys, start_sequence)
    }

    /// Get current sequence number
    pub fn current_sequence(&self) -> SequenceNumber {
        self.sequence.load(Ordering::SeqCst)
    }

    /// Get total event count
    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    /// Get ledger statistics
    pub fn stats(&self) -> LedgerStats {
        LedgerStats {
            event_count: self.events.len(),
            current_sequence: self.current_sequence(),
            db_size_bytes: self.db.size_on_disk().unwrap_or(0),
        }
    }

    /// Export events to JSON for regulators
    pub fn export_json(&self, query: &AuditQuery) -> Result<String> {
        let events = self.query(query)?;
        let json = serde_json::to_string_pretty(&events)?;
        Ok(json)
    }

    /// Flush to disk
    pub fn flush(&self) -> Result<()> {
        self.db.flush()?;
        Ok(())
    }

    fn sequence_key(sequence: SequenceNumber) -> [u8; 8] {
        sequence.to_be_bytes()
    }
}

/// Overall outcome of chain verification
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainStatus {
    /// Every event uses SHA-256 hashing and passed every check.
    Valid,
    /// No check failed, but some events use the legacy 64-bit hash (see
    /// [`HashVersion::Legacy`]), which is only a weak integrity check.
    ValidWithLegacyHashes,
    /// At least one check failed; see `errors`.
    Invalid,
}

/// Result of chain verification
#[derive(Debug, Clone)]
pub struct ChainVerificationResult {
    pub verified_count: usize,
    pub errors: Vec<ChainError>,
    /// Sequence numbers of events that use the legacy hash.
    pub legacy_events: Vec<SequenceNumber>,
    pub status: ChainStatus,
    /// `true` only when `status` is [`ChainStatus::Valid`]: no errors and
    /// no legacy hashes.
    pub is_valid: bool,
}

/// Errors found during chain verification
#[derive(Debug, Clone)]
pub enum ChainError {
    InvalidSignature {
        sequence: SequenceNumber,
        event_id: AuditEventId,
    },
    BrokenChain {
        sequence: SequenceNumber,
        expected_hash: String,
        actual_hash: String,
    },
    InvalidHash {
        sequence: SequenceNumber,
        event_id: AuditEventId,
    },
    /// The event is signed by a key that is not in the trusted key set.
    UntrustedSigner {
        sequence: SequenceNumber,
        event_id: AuditEventId,
        signer_key: String,
    },
    /// A legacy-hashed event follows a SHA-256 event; the ledger never
    /// writes legacy hashes after SHA-256 ones.
    HashDowngrade {
        sequence: SequenceNumber,
        event_id: AuditEventId,
    },
    /// Sequence numbers are not contiguous (or, when verifying from the
    /// start, the ledger does not begin at sequence 1).
    MissingEvents {
        expected_sequence: SequenceNumber,
        found_sequence: SequenceNumber,
    },
    /// The first event does not start from a genesis hash.
    InvalidGenesis {
        sequence: SequenceNumber,
        actual_hash: String,
    },
}

/// Why a single event failed verification
enum EventFault {
    Malformed(String),
    UntrustedSigner,
    InvalidSignature,
    InvalidHash,
}

/// Check one event against a set of trusted keys and return its hash
/// version.
fn check_event(
    event: &AuditEvent,
    trusted_keys: &[VerifyingKey],
) -> std::result::Result<HashVersion, EventFault> {
    let key_bytes: [u8; 32] = event
        .signer_key
        .as_slice()
        .try_into()
        .map_err(|_| EventFault::Malformed("Invalid signer key length".to_string()))?;
    let verifying_key = VerifyingKey::from_bytes(&key_bytes)
        .map_err(|e| EventFault::Malformed(format!("Invalid verifying key: {}", e)))?;
    if !trusted_keys.contains(&verifying_key) {
        return Err(EventFault::UntrustedSigner);
    }

    let sig_bytes: [u8; 64] = event
        .signature
        .as_slice()
        .try_into()
        .map_err(|_| EventFault::Malformed("Invalid signature length".to_string()))?;
    let signature = Signature::from_bytes(&sig_bytes);

    let version = event.hash_version();
    let (expected_hash, signed_data) = match version {
        HashVersion::Sha256V2 => (event.calculate_hash(), event.event_hash.clone()),
        HashVersion::Legacy => (event.calculate_legacy_hash(), event.legacy_signing_data()),
    };
    verifying_key
        .verify_strict(&signed_data, &signature)
        .map_err(|_| EventFault::InvalidSignature)?;
    if expected_hash != event.event_hash {
        return Err(EventFault::InvalidHash);
    }
    Ok(version)
}

/// Verify the events stored in `events`, in sequence order.
fn verify_stored_events(
    events: &Tree,
    trusted_keys: &[VerifyingKey],
    start_sequence: SequenceNumber,
) -> Result<ChainVerificationResult> {
    let mut verified_count = 0;
    let mut last_hash: Option<Vec<u8>> = None;
    let mut seen_sha256 = false;
    let mut expected_sequence = (start_sequence <= 1).then_some(1);
    let mut errors = Vec::new();
    let mut legacy_events = Vec::new();

    for result in events.iter() {
        let (_, value_bytes) = result?;
        let event: AuditEvent = bincode::deserialize(&value_bytes)?;

        if event.sequence < start_sequence {
            continue;
        }

        if let Some(expected) = expected_sequence {
            if event.sequence != expected {
                errors.push(ChainError::MissingEvents {
                    expected_sequence: expected,
                    found_sequence: event.sequence,
                });
            }
        }
        expected_sequence = Some(event.sequence + 1);

        if event.sequence == 1
            && event.previous_hash != genesis_hash()
            && event.previous_hash != LEGACY_GENESIS_HASH
        {
            errors.push(ChainError::InvalidGenesis {
                sequence: event.sequence,
                actual_hash: hex::encode(&event.previous_hash),
            });
        }

        match check_event(&event, trusted_keys) {
            Ok(_) => {}
            Err(EventFault::UntrustedSigner) => errors.push(ChainError::UntrustedSigner {
                sequence: event.sequence,
                event_id: event.id,
                signer_key: hex::encode(&event.signer_key),
            }),
            Err(EventFault::InvalidHash) => errors.push(ChainError::InvalidHash {
                sequence: event.sequence,
                event_id: event.id,
            }),
            Err(EventFault::InvalidSignature) | Err(EventFault::Malformed(_)) => {
                errors.push(ChainError::InvalidSignature {
                    sequence: event.sequence,
                    event_id: event.id,
                })
            }
        }

        match event.hash_version() {
            HashVersion::Sha256V2 => seen_sha256 = true,
            HashVersion::Legacy => {
                if seen_sha256 {
                    errors.push(ChainError::HashDowngrade {
                        sequence: event.sequence,
                        event_id: event.id,
                    });
                }
                legacy_events.push(event.sequence);
            }
        }

        // Verify hash chain
        if let Some(ref expected_prev) = last_hash {
            if &event.previous_hash != expected_prev {
                errors.push(ChainError::BrokenChain {
                    sequence: event.sequence,
                    expected_hash: hex::encode(expected_prev),
                    actual_hash: hex::encode(&event.previous_hash),
                });
            }
        }

        last_hash = Some(event.event_hash.clone());
        verified_count += 1;
    }

    let status = if !errors.is_empty() {
        ChainStatus::Invalid
    } else if !legacy_events.is_empty() {
        warn!(
            legacy_events = legacy_events.len(),
            "Audit ledger contains events with legacy 64-bit hashes"
        );
        ChainStatus::ValidWithLegacyHashes
    } else {
        ChainStatus::Valid
    };

    Ok(ChainVerificationResult {
        verified_count,
        errors,
        legacy_events,
        is_valid: status == ChainStatus::Valid,
        status,
    })
}

/// Ledger statistics
#[derive(Debug, Clone)]
pub struct LedgerStats {
    pub event_count: usize,
    pub current_sequence: SequenceNumber,
    pub db_size_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A named change to one field of an event.
    type Tamper = fn(&mut AuditEvent);

    fn create_test_ledger() -> AuditLedger {
        let signing_key = AuditLedger::generate_signing_key();
        AuditLedger::open_temporary(signing_key).unwrap()
    }

    #[test]
    fn test_append_and_retrieve() {
        let ledger = create_test_ledger();

        let event = ledger
            .append(
                AuditEventBuilder::new(AuditEventType::OrderPlaced)
                    .actor("hedger-1")
                    .surface_id("SURFACE-1")
                    .payload(serde_json::json!({"quantity": 100})),
            )
            .unwrap();

        assert_eq!(event.sequence, 1);
        assert_eq!(event.actor, "hedger-1");

        // Retrieve by sequence
        let retrieved = ledger.get(1).unwrap().unwrap();
        assert_eq!(retrieved.id, event.id);
    }

    #[test]
    fn test_signature_verification() {
        let ledger = create_test_ledger();

        let event = ledger
            .append(AuditEventBuilder::new(AuditEventType::SystemStart).actor("system"))
            .unwrap();

        assert!(ledger.verify_event(&event).unwrap());

        // Tamper with event
        let mut tampered = event.clone();
        tampered.actor = "tampered".to_string();
        assert!(!ledger.verify_event(&tampered).unwrap());
    }

    #[test]
    fn test_chain_integrity() {
        let ledger = create_test_ledger();

        // Append multiple events
        for i in 0..5 {
            ledger
                .append(
                    AuditEventBuilder::new(AuditEventType::OrderPlaced)
                        .actor(format!("hedger-{}", i)),
                )
                .unwrap();
        }

        // Verify chain
        let result = ledger.verify_chain(1).unwrap();
        assert!(result.is_valid);
        assert_eq!(result.verified_count, 5);
        assert!(result.errors.is_empty());
    }

    /// Overwrite a stored event in place (simulates direct database writes).
    fn overwrite(ledger: &AuditLedger, event: &AuditEvent) {
        ledger
            .events
            .insert(
                AuditLedger::sequence_key(event.sequence),
                bincode::serialize(event).unwrap(),
            )
            .unwrap();
    }

    fn ledger_with_events(n: usize) -> AuditLedger {
        let ledger = create_test_ledger();
        for i in 0..n {
            ledger
                .append(
                    AuditEventBuilder::new(AuditEventType::OrderPlaced)
                        .actor(format!("hedger-{}", i))
                        .surface_id("SURFACE-1")
                        .order_id(uuid::Uuid::new_v4())
                        .trade_id(uuid::Uuid::new_v4())
                        .payload(serde_json::json!({"quantity": 100 + i})),
                )
                .unwrap();
        }
        ledger
    }

    #[test]
    fn test_events_use_sha256_and_chain() {
        let ledger = ledger_with_events(3);
        let first = ledger.get(1).unwrap().unwrap();
        let second = ledger.get(2).unwrap().unwrap();
        assert_eq!(first.hash_version(), HashVersion::Sha256V2);
        assert_eq!(first.previous_hash, genesis_hash());
        assert_eq!(first.event_hash, first.calculate_hash());
        assert_eq!(second.previous_hash, first.event_hash);
        assert_eq!(
            ledger.chain_head(),
            ledger.get(3).unwrap().unwrap().event_hash
        );
        let result = ledger.verify_chain(1).unwrap();
        assert_eq!(result.status, ChainStatus::Valid);
        assert!(result.legacy_events.is_empty());
    }

    #[test]
    fn test_tampering_any_field_breaks_verification() {
        let tampers: Vec<(&str, Tamper)> = vec![
            ("id", |e| e.id = uuid::Uuid::new_v4()),
            ("timestamp", |e| {
                e.timestamp += chrono::Duration::nanoseconds(1)
            }),
            ("event_type", |e| {
                e.event_type = AuditEventType::OrderCancelled
            }),
            ("severity", |e| e.severity = EventSeverity::Critical),
            ("actor", |e| e.actor = "tampered".to_string()),
            ("surface_id", |e| e.surface_id = None),
            ("order_id", |e| e.order_id = Some(uuid::Uuid::new_v4())),
            ("trade_id", |e| e.trade_id = None),
            ("payload_json", |e| e.payload_json = "{}".to_string()),
            ("previous_hash", |e| {
                let last = e.previous_hash.len() - 1;
                e.previous_hash[last] ^= 1
            }),
            ("signer_key", |e| {
                e.signer_key = AuditLedger::generate_signing_key()
                    .verifying_key()
                    .to_bytes()
                    .to_vec()
            }),
            ("signature", |e| e.signature[0] ^= 1),
            ("event_hash", |e| {
                let last = e.event_hash.len() - 1;
                e.event_hash[last] ^= 1
            }),
        ];
        for (field, tamper) in tampers {
            let ledger = ledger_with_events(3);
            let mut event = ledger.get(2).unwrap().unwrap();
            tamper(&mut event);
            assert!(
                !ledger.verify_event(&event).unwrap(),
                "verify_event accepted tampered {field}"
            );
            overwrite(&ledger, &event);
            let result = ledger.verify_chain(1).unwrap();
            assert_eq!(
                result.status,
                ChainStatus::Invalid,
                "verify_chain accepted tampered {field}"
            );
            assert!(!result.is_valid);
        }

        // The sequence number is the storage key: an event moved to another
        // position breaks the chain.
        let ledger = ledger_with_events(3);
        let mut event = ledger.get(2).unwrap().unwrap();
        event.sequence = 3;
        assert!(!ledger.verify_event(&event).unwrap());
        overwrite(&ledger, &event);
        assert_eq!(ledger.verify_chain(1).unwrap().status, ChainStatus::Invalid);
    }

    #[test]
    fn test_removed_events_are_reported() {
        // From the start.
        let ledger = ledger_with_events(3);
        ledger.events.remove(AuditLedger::sequence_key(1)).unwrap();
        let result = ledger.verify_chain(1).unwrap();
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ChainError::MissingEvents {
                expected_sequence: 1,
                found_sequence: 2
            }
        )));

        // From the middle.
        let ledger = ledger_with_events(3);
        ledger.events.remove(AuditLedger::sequence_key(2)).unwrap();
        let result = ledger.verify_chain(1).unwrap();
        assert_eq!(result.status, ChainStatus::Invalid);
        assert!(result
            .errors
            .iter()
            .any(|e| matches!(e, ChainError::BrokenChain { sequence: 3, .. })));
    }

    #[test]
    fn test_event_signed_by_untrusted_key_is_rejected() {
        let ledger = create_test_ledger();
        let other = create_test_ledger();
        let foreign = other
            .append(AuditEventBuilder::new(AuditEventType::OrderPlaced).actor("other"))
            .unwrap();
        assert!(other.verify_event(&foreign).unwrap());
        assert!(!ledger.verify_event(&foreign).unwrap());

        // Trusting the other key (for example after a rotation) accepts it.
        let ledger = ledger.with_trusted_keys([other.verifying_key()]);
        assert!(ledger.verify_event(&foreign).unwrap());
    }

    #[test]
    fn test_resigned_tail_is_reported() {
        let ledger = ledger_with_events(3);
        let other_key = AuditLedger::generate_signing_key();

        // Rewrite events 2 and 3, re-chain them and sign with another key.
        let mut previous = ledger.get(1).unwrap().unwrap().event_hash;
        for seq in 2..=3 {
            let mut event = ledger.get(seq).unwrap().unwrap();
            event.actor = "rewritten".to_string();
            event.previous_hash = previous.clone();
            event.signer_key = other_key.verifying_key().to_bytes().to_vec();
            event.event_hash = event.calculate_hash();
            event.signature = other_key.sign(&event.event_hash).to_bytes().to_vec();
            previous = event.event_hash.clone();
            overwrite(&ledger, &event);
        }

        let result = ledger.verify_chain(1).unwrap();
        assert_eq!(result.status, ChainStatus::Invalid);
        let untrusted: Vec<_> = result
            .errors
            .iter()
            .filter_map(|e| match e {
                ChainError::UntrustedSigner { sequence, .. } => Some(*sequence),
                _ => None,
            })
            .collect();
        assert_eq!(untrusted, vec![2, 3]);
    }

    /// Build an event the way earlier releases did (legacy hash and
    /// signature over the bincode signing data).
    fn legacy_event(
        key: &SigningKey,
        sequence: SequenceNumber,
        previous_hash: Vec<u8>,
    ) -> AuditEvent {
        let mut event = AuditEvent {
            id: uuid::Uuid::new_v4(),
            sequence,
            timestamp: chrono::Utc::now(),
            event_type: AuditEventType::OrderPlaced,
            severity: EventSeverity::Info,
            actor: format!("legacy-{}", sequence),
            surface_id: None,
            order_id: None,
            trade_id: None,
            payload_json: "null".to_string(),
            signature: vec![],
            signer_key: key.verifying_key().to_bytes().to_vec(),
            previous_hash,
            event_hash: vec![],
        };
        event.signature = key.sign(&event.legacy_signing_data()).to_bytes().to_vec();
        event.event_hash = event.calculate_legacy_hash();
        event
    }

    #[test]
    fn test_legacy_entries_are_reported_as_legacy() {
        let key = AuditLedger::generate_signing_key();
        let ledger = AuditLedger::open_temporary(key.clone()).unwrap();

        let first = legacy_event(&key, 1, LEGACY_GENESIS_HASH.to_vec());
        let second = legacy_event(&key, 2, first.event_hash.clone());
        assert_eq!(first.hash_version(), HashVersion::Legacy);

        // Old records are stored with the same bincode layout.
        let decoded: AuditEvent =
            bincode::deserialize(&bincode::serialize(&first).unwrap()).unwrap();
        assert_eq!(decoded.hash_version(), HashVersion::Legacy);

        overwrite(&ledger, &first);
        overwrite(&ledger, &second);
        *ledger.last_hash.write().unwrap() = second.event_hash.clone();
        ledger.sequence.store(2, Ordering::SeqCst);

        let result = ledger.verify_chain(1).unwrap();
        assert_eq!(result.status, ChainStatus::ValidWithLegacyHashes);
        assert_eq!(result.legacy_events, vec![1, 2]);
        assert!(result.errors.is_empty());
        assert!(!result.is_valid);

        // New events are SHA-256 and chain onto the legacy head.
        let third = ledger
            .append(AuditEventBuilder::new(AuditEventType::OrderPlaced))
            .unwrap();
        assert_eq!(third.hash_version(), HashVersion::Sha256V2);
        assert_eq!(third.previous_hash, second.event_hash);
        let result = ledger.verify_chain(1).unwrap();
        assert_eq!(result.status, ChainStatus::ValidWithLegacyHashes);
        assert_eq!(result.legacy_events, vec![1, 2]);

        // A tampered legacy event is still an error.
        let mut tampered = second.clone();
        tampered.actor = "tampered".to_string();
        overwrite(&ledger, &tampered);
        assert_eq!(ledger.verify_chain(1).unwrap().status, ChainStatus::Invalid);
    }

    #[test]
    fn test_legacy_hash_after_sha256_is_an_error() {
        let key = AuditLedger::generate_signing_key();
        let ledger = AuditLedger::open_temporary(key.clone()).unwrap();
        let first = ledger
            .append(AuditEventBuilder::new(AuditEventType::OrderPlaced))
            .unwrap();
        let second = legacy_event(&key, 2, first.event_hash.clone());
        overwrite(&ledger, &second);

        let result = ledger.verify_chain(1).unwrap();
        assert_eq!(result.status, ChainStatus::Invalid);
        assert!(result
            .errors
            .iter()
            .any(|e| matches!(e, ChainError::HashDowngrade { sequence: 2, .. })));
    }

    #[test]
    fn test_verify_path_with_public_key_only() {
        let dir = std::env::temp_dir().join(format!("eventindex_audit_{}", uuid::Uuid::new_v4()));
        let key = AuditLedger::generate_signing_key();
        let public = key.verifying_key();
        {
            let ledger = AuditLedger::open(&dir, key).unwrap();
            for _ in 0..3 {
                ledger
                    .append(AuditEventBuilder::new(AuditEventType::OrderPlaced))
                    .unwrap();
            }
            ledger.flush().unwrap();
        }

        let result = AuditLedger::verify_path(&dir, &[public], 1).unwrap();
        assert_eq!(result.status, ChainStatus::Valid);
        assert_eq!(result.verified_count, 3);

        let stranger = AuditLedger::generate_signing_key().verifying_key();
        let result = AuditLedger::verify_path(&dir, &[stranger], 1).unwrap();
        assert_eq!(result.status, ChainStatus::Invalid);
        assert_eq!(result.errors.len(), 3);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_query_by_actor() {
        let ledger = create_test_ledger();

        // Add events from different actors
        ledger
            .append(AuditEventBuilder::new(AuditEventType::OrderPlaced).actor("hedger-1"))
            .unwrap();
        ledger
            .append(AuditEventBuilder::new(AuditEventType::OrderPlaced).actor("hedger-2"))
            .unwrap();
        ledger
            .append(AuditEventBuilder::new(AuditEventType::OrderCancelled).actor("hedger-1"))
            .unwrap();

        let events = ledger.get_by_actor("hedger-1", 100).unwrap();
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_query_by_surface() {
        let ledger = create_test_ledger();

        ledger
            .append(
                AuditEventBuilder::new(AuditEventType::OrderPlaced)
                    .actor("hedger-1")
                    .surface_id("SURFACE-A"),
            )
            .unwrap();
        ledger
            .append(
                AuditEventBuilder::new(AuditEventType::OrderPlaced)
                    .actor("hedger-1")
                    .surface_id("SURFACE-B"),
            )
            .unwrap();
        ledger
            .append(
                AuditEventBuilder::new(AuditEventType::TradeExecuted)
                    .actor("system")
                    .surface_id("SURFACE-A"),
            )
            .unwrap();

        let events = ledger.get_by_surface("SURFACE-A", 100).unwrap();
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_export_json() {
        let ledger = create_test_ledger();

        ledger
            .append(
                AuditEventBuilder::new(AuditEventType::SystemStart).severity(EventSeverity::Info),
            )
            .unwrap();

        let json = ledger.export_json(&AuditQuery::default()).unwrap();
        assert!(json.contains("SystemStart"));
    }

    #[test]
    fn test_stats() {
        let ledger = create_test_ledger();

        for _ in 0..3 {
            ledger
                .append(AuditEventBuilder::new(AuditEventType::OrderPlaced))
                .unwrap();
        }

        let stats = ledger.stats();
        assert_eq!(stats.event_count, 3);
        assert_eq!(stats.current_sequence, 3);
    }

    #[test]
    fn test_sequence_ordering() {
        let ledger = create_test_ledger();

        let e1 = ledger
            .append(AuditEventBuilder::new(AuditEventType::OrderPlaced))
            .unwrap();
        let e2 = ledger
            .append(AuditEventBuilder::new(AuditEventType::OrderAccepted))
            .unwrap();
        let e3 = ledger
            .append(AuditEventBuilder::new(AuditEventType::TradeExecuted))
            .unwrap();

        assert_eq!(e1.sequence, 1);
        assert_eq!(e2.sequence, 2);
        assert_eq!(e3.sequence, 3);

        // Previous hash should chain
        assert_eq!(e2.previous_hash, e1.event_hash);
        assert_eq!(e3.previous_hash, e2.event_hash);
    }
}

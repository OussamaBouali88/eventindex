use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Unique identifier for audit events
pub type AuditEventId = Uuid;

/// Sequence number for ordering events
pub type SequenceNumber = u64;

/// Audit event types that are logged
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum AuditEventType {
    // System events
    SystemStart,
    SystemStop,
    SystemHealthCheck,
    ConfigurationChange,

    // Order lifecycle events
    OrderPlaced,
    OrderAccepted,
    OrderRejected,
    OrderCancelled,
    OrderExpired,
    OrderModified,

    // Trade events
    TradeExecuted,
    TradeSettled,
    TradeCancelled,

    // Compliance events
    ComplianceCheck,
    ComplianceViolation,
    ComplianceOverride,
    PolicyUpdate,
    AttestationSubmitted,
    AttestationExpired,

    // Resolution events
    OracleFeedReceived,
    ResolutionProposed,
    ResolutionConfirmed,
    DisputeRaised,
    DisputeResolved,

    // Position events
    PositionOpened,
    PositionClosed,
    PositionLiquidated,
    MarginCall,

    // Administrative events
    HedgerOnboarded,
    HedgerSuspended,
    HedgerReinstated,
    SurfaceCreated,
    SurfaceApproved,
    SurfaceSuspended,

    // Security events
    AuthenticationSuccess,
    AuthenticationFailure,
    AuthorizationDenied,
    KeyRotation,
    SuspiciousActivity,

    // Custom/other events
    Custom { event_name: String },
}

impl AuditEventType {
    /// Get the category of this event type
    pub fn category(&self) -> EventCategory {
        match self {
            Self::SystemStart
            | Self::SystemStop
            | Self::SystemHealthCheck
            | Self::ConfigurationChange => EventCategory::System,
            Self::OrderPlaced
            | Self::OrderAccepted
            | Self::OrderRejected
            | Self::OrderCancelled
            | Self::OrderExpired
            | Self::OrderModified => EventCategory::Order,
            Self::TradeExecuted | Self::TradeSettled | Self::TradeCancelled => EventCategory::Trade,
            Self::ComplianceCheck
            | Self::ComplianceViolation
            | Self::ComplianceOverride
            | Self::PolicyUpdate
            | Self::AttestationSubmitted
            | Self::AttestationExpired => EventCategory::Compliance,
            Self::OracleFeedReceived
            | Self::ResolutionProposed
            | Self::ResolutionConfirmed
            | Self::DisputeRaised
            | Self::DisputeResolved => EventCategory::Resolution,
            Self::PositionOpened
            | Self::PositionClosed
            | Self::PositionLiquidated
            | Self::MarginCall => EventCategory::Position,
            Self::HedgerOnboarded
            | Self::HedgerSuspended
            | Self::HedgerReinstated
            | Self::SurfaceCreated
            | Self::SurfaceApproved
            | Self::SurfaceSuspended => EventCategory::Administrative,
            Self::AuthenticationSuccess
            | Self::AuthenticationFailure
            | Self::AuthorizationDenied
            | Self::KeyRotation
            | Self::SuspiciousActivity => EventCategory::Security,
            Self::Custom { .. } => EventCategory::Custom,
        }
    }

    /// Check if this event type requires immediate attention
    pub fn is_critical(&self) -> bool {
        matches!(
            self,
            Self::ComplianceViolation
                | Self::SuspiciousActivity
                | Self::AuthorizationDenied
                | Self::PositionLiquidated
                | Self::MarginCall
        )
    }
}

/// Categories of audit events
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum EventCategory {
    System,
    Order,
    Trade,
    Compliance,
    Resolution,
    Position,
    Administrative,
    Security,
    Custom,
}

/// Severity level of audit events
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum EventSeverity {
    Debug,
    #[default]
    Info,
    Warning,
    Error,
    Critical,
}

/// An audit event with full metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    /// Unique event identifier
    pub id: AuditEventId,
    /// Monotonically increasing sequence number
    pub sequence: SequenceNumber,
    /// Event timestamp
    pub timestamp: DateTime<Utc>,
    /// Type of event
    pub event_type: AuditEventType,
    /// Severity level
    pub severity: EventSeverity,
    /// Actor who triggered the event (hedger ID, system, etc.)
    pub actor: String,
    /// Related surface ID (if applicable)
    pub surface_id: Option<String>,
    /// Related order ID (if applicable)
    pub order_id: Option<Uuid>,
    /// Related trade ID (if applicable)
    pub trade_id: Option<Uuid>,
    /// Event payload as JSON string (for bincode compatibility)
    pub payload_json: String,
    /// Ed25519 signature. For SHA-256 (version 2) events it is over
    /// `event_hash`; for legacy events it is over
    /// [`AuditEvent::legacy_signing_data`].
    pub signature: Vec<u8>,
    /// Public key used for signing
    pub signer_key: Vec<u8>,
    /// Stored `event_hash` of the previous event (for chain integrity)
    pub previous_hash: Vec<u8>,
    /// Hash of this event: `sha256:` + 32-byte SHA-256 digest (see
    /// [`AuditEvent::calculate_hash`]), or an 8-byte legacy hash for events
    /// written by earlier releases (see [`HashVersion`]).
    pub event_hash: Vec<u8>,
}

/// Domain-separation tag hashed at the start of every version 2 event hash.
pub const AUDIT_EVENT_HASH_DOMAIN: &str = "eventindex/audit-event/v2";

/// Prefix stored in front of the SHA-256 digest in `event_hash` and
/// `previous_hash`. Hashes without it are legacy (pre-SHA-256) hashes.
pub const SHA256_HASH_PREFIX: &[u8] = b"sha256:";

/// The `previous_hash` of the first event in a new ledger: the
/// [`SHA256_HASH_PREFIX`] followed by 32 zero bytes.
pub fn genesis_hash() -> Vec<u8> {
    let mut hash = SHA256_HASH_PREFIX.to_vec();
    hash.extend_from_slice(&[0u8; 32]);
    hash
}

/// The `previous_hash` of the first event in a ledger written before
/// SHA-256 hashing: eight zero bytes.
pub const LEGACY_GENESIS_HASH: [u8; 8] = [0u8; 8];

/// Which algorithm produced an event's `event_hash`.
///
/// The version is read from the stored hash itself, so events written by
/// earlier releases deserialize unchanged and are recognised as
/// [`HashVersion::Legacy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HashVersion {
    /// 64-bit `std::collections::hash_map::DefaultHasher` (SipHash with
    /// fixed, public keys) over the bincode signing data. Not
    /// collision-resistant and not stable across Rust releases: treat it as
    /// a weak integrity check only.
    Legacy,
    /// SHA-256 over the canonical encoding described on
    /// [`AuditEvent::canonical_bytes`], stored as `sha256:` + 32-byte digest.
    Sha256V2,
}

impl HashVersion {
    /// Classify a stored hash value.
    pub fn of(hash: &[u8]) -> Self {
        if hash.len() == SHA256_HASH_PREFIX.len() + 32 && hash.starts_with(SHA256_HASH_PREFIX) {
            HashVersion::Sha256V2
        } else {
            HashVersion::Legacy
        }
    }
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn put_option<T>(out: &mut Vec<u8>, value: Option<T>, put: impl FnOnce(&mut Vec<u8>, T)) {
    match value {
        None => out.push(0),
        Some(v) => {
            out.push(1);
            put(out, v);
        }
    }
}

/// The serde name of a unit variant (for example `"OrderPlaced"`).
fn variant_name<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

impl AuditEvent {
    /// The algorithm that produced this event's stored `event_hash`.
    pub fn hash_version(&self) -> HashVersion {
        HashVersion::of(&self.event_hash)
    }

    /// Canonical encoding of every field except `signature` and
    /// `event_hash`, used for version 2 (SHA-256) hashing.
    ///
    /// Integers are big-endian. `bytes(x)` is the length of `x` as a `u64`
    /// followed by `x`; `opt(x)` is a `0x00` byte for `None`, or a `0x01` byte
    /// followed by `x`. Fields are written in this fixed order:
    ///
    /// 1. `bytes("eventindex/audit-event/v2")` (domain-separation tag)
    /// 2. `id`: the 16 UUID bytes
    /// 3. `sequence`: `u64`
    /// 4. `timestamp`: seconds since the Unix epoch as `i64`, then the
    ///    sub-second nanoseconds as `u32`
    /// 5. `event_type`: `bytes(variant name)`, then
    ///    `opt(bytes(event_name))`, which is `Some` only for `Custom`
    /// 6. `severity`: `bytes(variant name)`
    /// 7. `actor`: `bytes(UTF-8)`
    /// 8. `surface_id`: `opt(bytes(UTF-8))`
    /// 9. `order_id`: `opt(16 UUID bytes)`
    /// 10. `trade_id`: `opt(16 UUID bytes)`
    /// 11. `payload_json`: `bytes(UTF-8)`
    /// 12. `signer_key`: `bytes(public key)`
    /// 13. `previous_hash`: `bytes(stored hash of the previous event)`
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(256 + self.payload_json.len());
        put_bytes(&mut out, AUDIT_EVENT_HASH_DOMAIN.as_bytes());
        out.extend_from_slice(self.id.as_bytes());
        out.extend_from_slice(&self.sequence.to_be_bytes());
        out.extend_from_slice(&self.timestamp.timestamp().to_be_bytes());
        out.extend_from_slice(&self.timestamp.timestamp_subsec_nanos().to_be_bytes());
        match &self.event_type {
            AuditEventType::Custom { event_name } => {
                put_bytes(&mut out, b"Custom");
                put_option(&mut out, Some(event_name), |o, n| {
                    put_bytes(o, n.as_bytes())
                });
            }
            other => {
                put_bytes(&mut out, variant_name(other).as_bytes());
                put_option::<&str>(&mut out, None, |_, _| {});
            }
        }
        put_bytes(&mut out, variant_name(&self.severity).as_bytes());
        put_bytes(&mut out, self.actor.as_bytes());
        put_option(&mut out, self.surface_id.as_deref(), |o, s| {
            put_bytes(o, s.as_bytes())
        });
        put_option(&mut out, self.order_id, |o, id| {
            o.extend_from_slice(id.as_bytes())
        });
        put_option(&mut out, self.trade_id, |o, id| {
            o.extend_from_slice(id.as_bytes())
        });
        put_bytes(&mut out, self.payload_json.as_bytes());
        put_bytes(&mut out, &self.signer_key);
        put_bytes(&mut out, &self.previous_hash);
        out
    }

    /// Version 2 hash of this event: `sha256:` followed by
    /// `SHA-256(canonical_bytes())`.
    ///
    /// The Ed25519 signature of a version 2 event is over this value, and
    /// the next event stores it as its `previous_hash`, so the chain links
    /// each event to the one before it.
    pub fn calculate_hash(&self) -> Vec<u8> {
        let digest = Sha256::digest(self.canonical_bytes());
        let mut hash = SHA256_HASH_PREFIX.to_vec();
        hash.extend_from_slice(&digest);
        hash
    }

    /// Data signed by a legacy (pre-SHA-256) event: bincode of the event
    /// without `signature`, `signer_key` and `event_hash`. Only used to
    /// verify events written by earlier releases.
    pub fn legacy_signing_data(&self) -> Vec<u8> {
        let signable = SignableEvent {
            id: self.id,
            sequence: self.sequence,
            timestamp: self.timestamp,
            event_type: self.event_type.clone(),
            severity: self.severity,
            actor: self.actor.clone(),
            surface_id: self.surface_id.clone(),
            order_id: self.order_id,
            trade_id: self.trade_id,
            payload_json: self.payload_json.clone(),
            previous_hash: self.previous_hash.clone(),
        };
        bincode::serialize(&signable).unwrap_or_default()
    }

    /// Legacy 64-bit hash (`DefaultHasher`), kept only to check events
    /// written by earlier releases. It is not collision-resistant and its
    /// output may differ between Rust releases.
    pub fn calculate_legacy_hash(&self) -> Vec<u8> {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let data = self.legacy_signing_data();
        let mut hasher = DefaultHasher::new();
        data.hash(&mut hasher);
        self.signature.hash(&mut hasher);
        hasher.finish().to_le_bytes().to_vec()
    }

    /// Get payload as JSON Value
    pub fn payload(&self) -> serde_json::Value {
        serde_json::from_str(&self.payload_json).unwrap_or(serde_json::Value::Null)
    }
}

/// Data signed by legacy events (excludes signature, signer key and hash)
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SignableEvent {
    id: AuditEventId,
    sequence: SequenceNumber,
    timestamp: DateTime<Utc>,
    event_type: AuditEventType,
    severity: EventSeverity,
    actor: String,
    surface_id: Option<String>,
    order_id: Option<Uuid>,
    trade_id: Option<Uuid>,
    payload_json: String,
    previous_hash: Vec<u8>,
}

/// Builder for creating audit events
pub struct AuditEventBuilder {
    event_type: AuditEventType,
    severity: EventSeverity,
    actor: String,
    surface_id: Option<String>,
    order_id: Option<Uuid>,
    trade_id: Option<Uuid>,
    payload_json: String,
}

impl AuditEventBuilder {
    pub fn new(event_type: AuditEventType) -> Self {
        Self {
            event_type,
            severity: EventSeverity::Info,
            actor: "system".to_string(),
            surface_id: None,
            order_id: None,
            trade_id: None,
            payload_json: "null".to_string(),
        }
    }

    pub fn severity(mut self, severity: EventSeverity) -> Self {
        self.severity = severity;
        self
    }

    pub fn actor(mut self, actor: impl Into<String>) -> Self {
        self.actor = actor.into();
        self
    }

    pub fn surface_id(mut self, surface_id: impl Into<String>) -> Self {
        self.surface_id = Some(surface_id.into());
        self
    }

    pub fn order_id(mut self, order_id: Uuid) -> Self {
        self.order_id = Some(order_id);
        self
    }

    pub fn trade_id(mut self, trade_id: Uuid) -> Self {
        self.trade_id = Some(trade_id);
        self
    }

    pub fn payload(mut self, payload: serde_json::Value) -> Self {
        self.payload_json = serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string());
        self
    }

    pub fn payload_from<T: Serialize>(mut self, payload: &T) -> Self {
        self.payload_json = serde_json::to_string(payload).unwrap_or_else(|_| "null".to_string());
        self
    }

    /// Build the event (requires ledger to provide sequence, sign, and hash)
    pub(crate) fn build_with_context(
        self,
        sequence: SequenceNumber,
        previous_hash: Vec<u8>,
        signer_key: Vec<u8>,
        sign_fn: impl FnOnce(&[u8]) -> Vec<u8>,
    ) -> AuditEvent {
        let mut event = AuditEvent {
            id: Uuid::new_v4(),
            sequence,
            timestamp: Utc::now(),
            event_type: self.event_type,
            severity: self.severity,
            actor: self.actor,
            surface_id: self.surface_id,
            order_id: self.order_id,
            trade_id: self.trade_id,
            payload_json: self.payload_json,
            signature: Vec::new(),
            signer_key: Vec::new(),
            previous_hash,
            event_hash: Vec::new(),
        };

        // Hash the canonical encoding (which covers the signer key and the
        // previous event's hash), then sign the hash.
        event.signer_key = signer_key;
        event.event_hash = event.calculate_hash();
        event.signature = sign_fn(&event.event_hash);

        event
    }
}

/// Query parameters for searching audit events
#[derive(Debug, Clone, Default)]
pub struct AuditQuery {
    /// Filter by actor
    pub actor: Option<String>,
    /// Filter by surface ID
    pub surface_id: Option<String>,
    /// Filter by event types
    pub event_types: Option<Vec<AuditEventType>>,
    /// Filter by categories
    pub categories: Option<Vec<EventCategory>>,
    /// Filter by minimum severity
    pub min_severity: Option<EventSeverity>,
    /// Filter by start time
    pub start_time: Option<DateTime<Utc>>,
    /// Filter by end time
    pub end_time: Option<DateTime<Utc>>,
    /// Filter by order ID
    pub order_id: Option<Uuid>,
    /// Filter by trade ID
    pub trade_id: Option<Uuid>,
    /// Maximum number of results
    pub limit: Option<usize>,
    /// Offset for pagination
    pub offset: Option<usize>,
}

impl AuditQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn actor(mut self, actor: impl Into<String>) -> Self {
        self.actor = Some(actor.into());
        self
    }

    pub fn surface_id(mut self, surface_id: impl Into<String>) -> Self {
        self.surface_id = Some(surface_id.into());
        self
    }

    pub fn event_types(mut self, types: Vec<AuditEventType>) -> Self {
        self.event_types = Some(types);
        self
    }

    pub fn categories(mut self, categories: Vec<EventCategory>) -> Self {
        self.categories = Some(categories);
        self
    }

    pub fn min_severity(mut self, severity: EventSeverity) -> Self {
        self.min_severity = Some(severity);
        self
    }

    pub fn time_range(mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        self.start_time = Some(start);
        self.end_time = Some(end);
        self
    }

    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn offset(mut self, offset: usize) -> Self {
        self.offset = Some(offset);
        self
    }

    /// Check if an event matches this query
    pub fn matches(&self, event: &AuditEvent) -> bool {
        if let Some(ref actor) = self.actor {
            if &event.actor != actor {
                return false;
            }
        }

        if let Some(ref surface_id) = self.surface_id {
            if event.surface_id.as_ref() != Some(surface_id) {
                return false;
            }
        }

        if let Some(ref event_types) = self.event_types {
            if !event_types.contains(&event.event_type) {
                return false;
            }
        }

        if let Some(ref categories) = self.categories {
            if !categories.contains(&event.event_type.category()) {
                return false;
            }
        }

        if let Some(ref min_severity) = self.min_severity {
            if &event.severity < min_severity {
                return false;
            }
        }

        if let Some(ref start_time) = self.start_time {
            if &event.timestamp < start_time {
                return false;
            }
        }

        if let Some(ref end_time) = self.end_time {
            if &event.timestamp > end_time {
                return false;
            }
        }

        if let Some(order_id) = self.order_id {
            if event.order_id != Some(order_id) {
                return false;
            }
        }

        if let Some(trade_id) = self.trade_id {
            if event.trade_id != Some(trade_id) {
                return false;
            }
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A named change to one field of an event.
    type Tamper = fn(&mut AuditEvent);

    #[test]
    fn test_event_categories() {
        assert_eq!(AuditEventType::OrderPlaced.category(), EventCategory::Order);
        assert_eq!(
            AuditEventType::TradeExecuted.category(),
            EventCategory::Trade
        );
        assert_eq!(
            AuditEventType::ComplianceViolation.category(),
            EventCategory::Compliance
        );
        assert_eq!(
            AuditEventType::SystemStart.category(),
            EventCategory::System
        );
    }

    #[test]
    fn test_critical_events() {
        assert!(AuditEventType::ComplianceViolation.is_critical());
        assert!(AuditEventType::SuspiciousActivity.is_critical());
        assert!(!AuditEventType::OrderPlaced.is_critical());
        assert!(!AuditEventType::SystemStart.is_critical());
    }

    #[test]
    fn test_query_matching() {
        let event = AuditEvent {
            id: Uuid::new_v4(),
            sequence: 1,
            timestamp: Utc::now(),
            event_type: AuditEventType::OrderPlaced,
            severity: EventSeverity::Info,
            actor: "hedger-1".to_string(),
            surface_id: Some("SURFACE-1".to_string()),
            order_id: Some(Uuid::new_v4()),
            trade_id: None,
            payload_json: "null".to_string(),
            signature: vec![],
            signer_key: vec![],
            previous_hash: vec![],
            event_hash: vec![],
        };

        // Match by actor
        let query = AuditQuery::new().actor("hedger-1");
        assert!(query.matches(&event));

        let query = AuditQuery::new().actor("hedger-2");
        assert!(!query.matches(&event));

        // Match by category
        let query = AuditQuery::new().categories(vec![EventCategory::Order]);
        assert!(query.matches(&event));

        let query = AuditQuery::new().categories(vec![EventCategory::Trade]);
        assert!(!query.matches(&event));
    }

    fn vector_event() -> AuditEvent {
        AuditEvent {
            id: Uuid::parse_str("00112233-4455-6677-8899-aabbccddeeff").unwrap(),
            sequence: 42,
            timestamp: DateTime::from_timestamp(1_767_323_045, 123_456_789).unwrap(),
            event_type: AuditEventType::OrderPlaced,
            severity: EventSeverity::Warning,
            actor: "hedger-1".to_string(),
            surface_id: Some("SURFACE-1".to_string()),
            order_id: Some(Uuid::parse_str("01020304-0506-0708-090a-0b0c0d0e0f10").unwrap()),
            trade_id: None,
            payload_json: r#"{"quantity":100}"#.to_string(),
            signature: vec![],
            signer_key: vec![7u8; 32],
            previous_hash: genesis_hash(),
            event_hash: vec![],
        }
    }

    fn expect_hash(event: &AuditEvent, hex_digest: &str) {
        let hash = event.calculate_hash();
        assert_eq!(&hash[..SHA256_HASH_PREFIX.len()], SHA256_HASH_PREFIX);
        assert_eq!(hex::encode(&hash[SHA256_HASH_PREFIX.len()..]), hex_digest);
    }

    #[test]
    fn test_hash_known_vector() {
        // Computed independently from the encoding documented on
        // `AuditEvent::canonical_bytes`.
        expect_hash(
            &vector_event(),
            "8112265337e4f7dbfe74bedb36c27ce4e3ff5f369421dbd789cf83389e98bc93",
        );

        let custom = AuditEvent {
            id: Uuid::parse_str("ffeeddcc-bbaa-9988-7766-554433221100").unwrap(),
            sequence: 1,
            timestamp: DateTime::from_timestamp(1_767_323_045, 0).unwrap(),
            event_type: AuditEventType::Custom {
                event_name: "margin-sweep".to_string(),
            },
            severity: EventSeverity::Info,
            actor: "system".to_string(),
            surface_id: None,
            order_id: None,
            trade_id: Some(Uuid::parse_str("0f0e0d0c-0b0a-0908-0706-050403020100").unwrap()),
            payload_json: "null".to_string(),
            signature: vec![],
            signer_key: vec![9u8; 32],
            previous_hash: genesis_hash(),
            event_hash: vec![],
        };
        expect_hash(
            &custom,
            "ce1c590b8e1217f8c5878dc1f8e7c133939418ff39781036c5e24b0b9284f2ee",
        );
    }

    #[test]
    fn test_hash_covers_every_field() {
        let base = vector_event();
        let base_hash = base.calculate_hash();
        let tampers: Vec<(&str, Tamper)> = vec![
            ("id", |e| e.id = Uuid::nil()),
            ("sequence", |e| e.sequence += 1),
            ("timestamp", |e| {
                e.timestamp += chrono::Duration::nanoseconds(1)
            }),
            ("event_type", |e| {
                e.event_type = AuditEventType::OrderCancelled
            }),
            ("custom event_name", |e| {
                e.event_type = AuditEventType::Custom {
                    event_name: "OrderPlaced".to_string(),
                }
            }),
            ("severity", |e| e.severity = EventSeverity::Info),
            ("actor", |e| e.actor.push('x')),
            ("surface_id", |e| e.surface_id = None),
            ("order_id", |e| e.order_id = None),
            ("trade_id", |e| e.trade_id = Some(Uuid::nil())),
            ("payload_json", |e| {
                e.payload_json = r#"{"quantity":101}"#.to_string()
            }),
            ("signer_key", |e| e.signer_key[0] ^= 1),
            ("previous_hash", |e| e.previous_hash[10] ^= 1),
        ];
        for (field, tamper) in tampers {
            let mut event = base.clone();
            tamper(&mut event);
            assert_ne!(event.calculate_hash(), base_hash, "{field} is not hashed");
        }
    }

    #[test]
    fn test_canonical_encoding_is_unambiguous() {
        // Moving bytes between adjacent string fields must change the hash.
        let mut a = vector_event();
        a.actor = "ab".to_string();
        a.payload_json = "c".to_string();
        let mut b = a.clone();
        b.actor = "a".to_string();
        b.payload_json = "bc".to_string();
        assert_ne!(a.calculate_hash(), b.calculate_hash());

        let mut none = vector_event();
        none.surface_id = None;
        let mut empty = vector_event();
        empty.surface_id = Some(String::new());
        assert_ne!(none.calculate_hash(), empty.calculate_hash());
    }

    #[test]
    fn test_hash_version_detection() {
        assert_eq!(HashVersion::of(&genesis_hash()), HashVersion::Sha256V2);
        assert_eq!(
            HashVersion::of(&vector_event().calculate_hash()),
            HashVersion::Sha256V2
        );
        assert_eq!(HashVersion::of(&[1u8; 8]), HashVersion::Legacy);
        assert_eq!(HashVersion::of(b"sha256:short"), HashVersion::Legacy);
    }

    #[test]
    fn test_severity_ordering() {
        assert!(EventSeverity::Critical > EventSeverity::Error);
        assert!(EventSeverity::Error > EventSeverity::Warning);
        assert!(EventSeverity::Warning > EventSeverity::Info);
        assert!(EventSeverity::Info > EventSeverity::Debug);
    }
}

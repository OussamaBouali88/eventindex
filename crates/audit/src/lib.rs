pub mod events;
pub mod ledger;

use anyhow::Result;
use async_trait::async_trait;
use ed25519_dalek::{SigningKey, VerifyingKey};
use eventindex_shared::{HealthStatus, Module};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

pub use events::*;
pub use ledger::*;

/// Audit module for tamper-evident event logging
///
/// Provides:
/// - Append-only audit ledger: SHA-256 hash chain, Ed25519 signatures
/// - Chain integrity verification against a set of trusted keys
/// - Query APIs for regulators and internal audit
/// - Export functionality for compliance reporting
pub struct Audit {
    name: String,
    running: bool,
    ledger: Option<Arc<AuditLedger>>,
    storage_path: Option<PathBuf>,
    signing_key: Option<SigningKey>,
    trusted_keys: Vec<VerifyingKey>,
}

impl Audit {
    pub fn new() -> Self {
        Self {
            name: "audit".to_string(),
            running: false,
            ledger: None,
            storage_path: None,
            signing_key: None,
            trusted_keys: Vec::new(),
        }
    }

    pub fn with_storage_path(mut self, path: PathBuf) -> Self {
        self.storage_path = Some(path);
        self
    }

    /// Sign events with this key. Without it, `start` generates a new key,
    /// so a persistent ledger reopened later would not trust its own
    /// earlier events.
    pub fn with_signing_key(mut self, key: SigningKey) -> Self {
        self.signing_key = Some(key);
        self
    }

    /// Additional public keys to accept during verification (for example
    /// keys used before a rotation).
    pub fn with_trusted_keys(mut self, keys: impl IntoIterator<Item = VerifyingKey>) -> Self {
        self.trusted_keys.extend(keys);
        self
    }

    /// Get the audit ledger (must be started first)
    pub fn ledger(&self) -> Option<Arc<AuditLedger>> {
        self.ledger.clone()
    }

    /// Log an event
    pub fn log(&self, builder: AuditEventBuilder) -> Result<AuditEvent> {
        match &self.ledger {
            Some(ledger) => ledger.append(builder),
            None => Err(anyhow::anyhow!("Audit module not started")),
        }
    }

    /// Query events
    pub fn query(&self, query: &AuditQuery) -> Result<Vec<AuditEvent>> {
        match &self.ledger {
            Some(ledger) => ledger.query(query),
            None => Err(anyhow::anyhow!("Audit module not started")),
        }
    }

    /// Verify chain integrity
    pub fn verify_chain(&self) -> Result<ChainVerificationResult> {
        match &self.ledger {
            Some(ledger) => ledger.verify_chain(1),
            None => Err(anyhow::anyhow!("Audit module not started")),
        }
    }

    /// Export events to JSON
    pub fn export_json(&self, query: &AuditQuery) -> Result<String> {
        match &self.ledger {
            Some(ledger) => ledger.export_json(query),
            None => Err(anyhow::anyhow!("Audit module not started")),
        }
    }

    /// Get statistics
    pub fn stats(&self) -> Option<LedgerStats> {
        self.ledger.as_ref().map(|l| l.stats())
    }
}

impl Default for Audit {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Module for Audit {
    fn name(&self) -> &str {
        &self.name
    }

    async fn start(&mut self) -> Result<()> {
        info!("Starting Audit module");

        let signing_key = self
            .signing_key
            .clone()
            .unwrap_or_else(AuditLedger::generate_signing_key);

        let ledger = match &self.storage_path {
            Some(path) => AuditLedger::open(path, signing_key)?,
            None => AuditLedger::open_temporary(signing_key)?,
        }
        .with_trusted_keys(self.trusted_keys.iter().copied());

        // Log system start event
        let event = ledger.append(
            AuditEventBuilder::new(AuditEventType::SystemStart)
                .actor("system")
                .severity(EventSeverity::Info)
                .payload(serde_json::json!({
                    "module": "audit",
                    "action": "started"
                })),
        )?;

        info!(
            event_id = %event.id,
            sequence = event.sequence,
            "Audit ledger initialized"
        );

        self.ledger = Some(Arc::new(ledger));
        self.running = true;

        Ok(())
    }

    async fn stop(&mut self) -> Result<()> {
        info!("Stopping Audit module");

        // Log system stop event
        if let Some(ledger) = &self.ledger {
            let _ = ledger.append(
                AuditEventBuilder::new(AuditEventType::SystemStop)
                    .actor("system")
                    .severity(EventSeverity::Info)
                    .payload(serde_json::json!({
                        "module": "audit",
                        "action": "stopping"
                    })),
            );

            // Flush to disk
            ledger.flush()?;
        }

        self.running = false;
        Ok(())
    }

    async fn health_check(&self) -> Result<HealthStatus> {
        if self.running {
            let message = match &self.ledger {
                Some(ledger) => {
                    let stats = ledger.stats();
                    format!(
                        "Audit running ({} events, seq {})",
                        stats.event_count, stats.current_sequence
                    )
                }
                None => "Audit running (no ledger)".to_string(),
            };

            Ok(HealthStatus {
                is_healthy: true,
                message,
            })
        } else {
            Ok(HealthStatus {
                is_healthy: false,
                message: "Audit is stopped".to_string(),
            })
        }
    }

    fn is_running(&self) -> bool {
        self.running
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_audit_module_lifecycle() {
        let mut audit = Audit::new();

        assert!(!audit.is_running());

        audit.start().await.unwrap();
        assert!(audit.is_running());
        assert!(audit.ledger().is_some());

        // Log an event
        let event = audit
            .log(
                AuditEventBuilder::new(AuditEventType::OrderPlaced)
                    .actor("test-hedger")
                    .surface_id("TEST-SURFACE"),
            )
            .unwrap();

        assert!(event.sequence > 0);

        // Query events
        let events = audit.query(&AuditQuery::default()).unwrap();
        assert!(events.len() >= 2); // SystemStart + OrderPlaced

        // Verify chain
        let verification = audit.verify_chain().unwrap();
        assert!(verification.is_valid);

        // Get stats
        let stats = audit.stats().unwrap();
        assert!(stats.event_count >= 2);

        audit.stop().await.unwrap();
        assert!(!audit.is_running());
    }

    #[tokio::test]
    async fn test_health_check() {
        let mut audit = Audit::new();

        let health = audit.health_check().await.unwrap();
        assert!(!health.is_healthy);

        audit.start().await.unwrap();

        let health = audit.health_check().await.unwrap();
        assert!(health.is_healthy);
        assert!(health.message.contains("events"));

        audit.stop().await.unwrap();
    }

    #[tokio::test]
    async fn test_export_json() {
        let mut audit = Audit::new();
        audit.start().await.unwrap();

        audit
            .log(
                AuditEventBuilder::new(AuditEventType::ComplianceViolation)
                    .actor("hedger-1")
                    .severity(EventSeverity::Critical)
                    .payload(serde_json::json!({"violation": "test"})),
            )
            .unwrap();

        let json = audit.export_json(&AuditQuery::default()).unwrap();
        assert!(json.contains("ComplianceViolation"));
        assert!(json.contains("hedger-1"));

        audit.stop().await.unwrap();
    }
}

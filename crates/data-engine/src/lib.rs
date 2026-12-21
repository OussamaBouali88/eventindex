use anyhow::Result;
use async_trait::async_trait;
use eventindex_shared::{HealthStatus, Module};
use tracing::info;

pub mod analytics;
pub mod snapshot;

pub use snapshot::{
    snapshot_hash, ComplianceSnapshot, MarketEngineSnapshot, SnapshotAttestation, SnapshotConfig,
    SnapshotEntry, SnapshotHashStatus, SnapshotHeader, SnapshotHedger, SnapshotManager,
    SnapshotOrder, SnapshotOrderBook, SnapshotOrderBookLevel, SnapshotPosition, SnapshotStats,
    SnapshotSurface, SnapshotTrade, SystemSnapshot, VerificationResult, SNAPSHOT_HASH_DOMAIN,
    SNAPSHOT_HASH_PREFIX, SNAPSHOT_MAGIC, SNAPSHOT_VERSION,
};

pub use analytics::{
    AnalyticsEngine, AuditRecord, CompressionType, ExportConfig, FillRateStats, HedgerPosition,
    LatencyStats, OrderRecord, ParquetExporter, PositionRecord, PositionSummary, RiskMetrics,
    SurfaceVolume, TimeVolume, TradeRecord, TraderStats,
};

pub struct DataEngine {
    name: String,
    running: bool,
    snapshot_manager: Option<SnapshotManager>,
}

impl DataEngine {
    pub fn new() -> Self {
        Self {
            name: "data-engine".to_string(),
            running: false,
            snapshot_manager: None,
        }
    }

    /// Create data engine with snapshot support
    pub fn with_snapshots(config: SnapshotConfig) -> Result<Self> {
        let snapshot_manager = SnapshotManager::new(config)?;
        Ok(Self {
            name: "data-engine".to_string(),
            running: false,
            snapshot_manager: Some(snapshot_manager),
        })
    }

    /// Get reference to snapshot manager
    pub fn snapshot_manager(&self) -> Option<&SnapshotManager> {
        self.snapshot_manager.as_ref()
    }

    /// Create a system snapshot
    pub fn create_snapshot(
        &self,
        snapshot: SystemSnapshot,
        description: Option<String>,
    ) -> Result<SnapshotEntry> {
        self.snapshot_manager
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Snapshot manager not initialized"))?
            .create_snapshot(snapshot, description)
    }

    /// Load a snapshot by ID
    pub fn load_snapshot(&self, snapshot_id: &str) -> Result<SystemSnapshot> {
        self.snapshot_manager
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Snapshot manager not initialized"))?
            .load_snapshot(snapshot_id)
    }

    /// Load the latest snapshot
    pub fn load_latest_snapshot(&self) -> Result<Option<SystemSnapshot>> {
        self.snapshot_manager
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Snapshot manager not initialized"))?
            .load_latest()
    }

    /// List all snapshots
    pub fn list_snapshots(&self) -> Result<Vec<SnapshotEntry>> {
        self.snapshot_manager
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Snapshot manager not initialized"))?
            .list_snapshots()
    }
}

impl Default for DataEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Module for DataEngine {
    fn name(&self) -> &str {
        &self.name
    }

    async fn start(&mut self) -> Result<()> {
        info!("Starting Data Engine module");
        self.running = true;
        Ok(())
    }

    async fn stop(&mut self) -> Result<()> {
        info!("Stopping Data Engine module");
        self.running = false;
        Ok(())
    }

    async fn health_check(&self) -> Result<HealthStatus> {
        if self.running {
            Ok(HealthStatus {
                is_healthy: true,
                message: "Data Engine is running".to_string(),
            })
        } else {
            Ok(HealthStatus {
                is_healthy: false,
                message: "Data Engine is stopped".to_string(),
            })
        }
    }

    fn is_running(&self) -> bool {
        self.running
    }
}

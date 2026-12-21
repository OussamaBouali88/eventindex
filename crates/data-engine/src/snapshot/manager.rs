use super::types::*;
use anyhow::{anyhow, Result};
use chrono::Utc;
use rkyv::rancor::Error as RkyvError;
use rkyv::util::AlignedVec;
use sha2::{Digest, Sha256};
use sled::{Db, Tree};
use std::fs;
use std::path::PathBuf;
use tracing::{debug, info, warn};
use uuid::Uuid;

/// Tree names for sled storage
const SNAPSHOTS_TREE: &str = "snapshots";
const MANIFEST_KEY: &[u8] = b"manifest";

/// Domain-separation tag hashed at the start of every snapshot hash.
pub const SNAPSHOT_HASH_DOMAIN: &str = "eventindex/snapshot/v2";

/// Prefix of the `hash` stored in a [`SnapshotEntry`] for SHA-256 hashes.
/// Entries without it were written by earlier releases (legacy hash).
pub const SNAPSHOT_HASH_PREFIX: &str = "sha256:";

/// SHA-256 hash of a snapshot file, as stored in [`SnapshotEntry::hash`]:
/// `sha256:` followed by the lowercase hex digest of
///
/// `u64_be(len(tag)) || tag || u64_be(len(data)) || data`
///
/// where `tag` is [`SNAPSHOT_HASH_DOMAIN`] and `data` is the exact bytes of
/// the snapshot file (the rkyv archive of the [`SystemSnapshot`]).
pub fn snapshot_hash(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update((SNAPSHOT_HASH_DOMAIN.len() as u64).to_be_bytes());
    hasher.update(SNAPSHOT_HASH_DOMAIN.as_bytes());
    hasher.update((data.len() as u64).to_be_bytes());
    hasher.update(data);
    format!("{}{}", SNAPSHOT_HASH_PREFIX, hex::encode(hasher.finalize()))
}

/// Legacy 64-bit snapshot hash (`DefaultHasher`, hex), kept only to check
/// snapshots written by earlier releases. Not collision-resistant, and not
/// stable across Rust releases.
fn legacy_snapshot_hash(data: &[u8]) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    hex::encode(hasher.finish().to_le_bytes())
}

/// How a snapshot's stored hash was checked
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SnapshotHashStatus {
    /// The SHA-256 hash matched.
    Verified,
    /// The snapshot has a legacy 64-bit hash, which matched. This is a weak
    /// check only; re-create the snapshot to give it a SHA-256 hash.
    LegacyHash,
    /// The check failed or could not be run.
    #[default]
    Failed,
}

/// Check `bytes` against a stored entry hash.
fn check_snapshot_hash(stored: &str, bytes: &[u8]) -> (SnapshotHashStatus, String) {
    if stored.starts_with(SNAPSHOT_HASH_PREFIX) {
        let calculated = snapshot_hash(bytes);
        let status = if calculated == stored {
            SnapshotHashStatus::Verified
        } else {
            SnapshotHashStatus::Failed
        };
        (status, calculated)
    } else {
        let calculated = legacy_snapshot_hash(bytes);
        let status = if calculated == stored {
            SnapshotHashStatus::LegacyHash
        } else {
            SnapshotHashStatus::Failed
        };
        (status, calculated)
    }
}

/// Configuration for the snapshot manager
#[derive(Debug, Clone)]
pub struct SnapshotConfig {
    /// Directory to store snapshot files
    pub storage_path: PathBuf,
    /// Maximum number of snapshots to retain
    pub max_snapshots: usize,
    /// Whether to compress snapshots
    pub compress: bool,
    /// Auto-snapshot interval in seconds (0 = disabled)
    pub auto_snapshot_interval: u64,
}

impl Default for SnapshotConfig {
    fn default() -> Self {
        Self {
            storage_path: PathBuf::from("./data/snapshots"),
            max_snapshots: 10,
            compress: false,
            auto_snapshot_interval: 0,
        }
    }
}

/// Manages system state snapshots for deterministic replay
pub struct SnapshotManager {
    config: SnapshotConfig,
    db: Db,
    snapshots_tree: Tree,
}

impl SnapshotManager {
    /// Create a new snapshot manager
    pub fn new(config: SnapshotConfig) -> Result<Self> {
        // Ensure storage directory exists
        fs::create_dir_all(&config.storage_path)?;

        let db_path = config.storage_path.join("snapshot_index");
        let db =
            sled::open(&db_path).map_err(|e| anyhow!("Failed to open snapshot index: {}", e))?;

        let snapshots_tree = db.open_tree(SNAPSHOTS_TREE)?;

        info!(
            path = ?config.storage_path,
            max_snapshots = config.max_snapshots,
            "Snapshot manager initialized"
        );

        Ok(Self {
            config,
            db,
            snapshots_tree,
        })
    }

    /// Create an in-memory snapshot manager for testing
    pub fn new_temporary() -> Result<Self> {
        // Create a temporary directory for snapshot files
        let temp_dir =
            std::env::temp_dir().join(format!("eventindex_snapshots_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp_dir)?;

        let db_path = temp_dir.join("snapshot_index");
        let db = sled::open(&db_path)
            .map_err(|e| anyhow!("Failed to open temporary snapshot index: {}", e))?;
        let snapshots_tree = db.open_tree(SNAPSHOTS_TREE)?;

        let config = SnapshotConfig {
            storage_path: temp_dir,
            max_snapshots: 10,
            compress: false,
            auto_snapshot_interval: 0,
        };

        Ok(Self {
            config,
            db,
            snapshots_tree,
        })
    }

    /// Create a snapshot of the system state
    pub fn create_snapshot(
        &self,
        snapshot: SystemSnapshot,
        description: Option<String>,
    ) -> Result<SnapshotEntry> {
        let snapshot_id = Uuid::new_v4().to_string();
        let desc = description
            .unwrap_or_else(|| format!("Snapshot at seq {}", snapshot.header.sequence_number));

        // Serialize the snapshot with rkyv
        let bytes = rkyv::to_bytes::<RkyvError>(&snapshot)
            .map_err(|e| anyhow!("Failed to serialize snapshot: {}", e))?;

        // Create snapshot entry
        let entry = SnapshotEntry {
            id: snapshot_id.clone(),
            sequence_number: snapshot.header.sequence_number,
            created_at: Utc::now().timestamp(),
            size_bytes: bytes.len() as u64,
            hash: snapshot_hash(&bytes),
            description: desc,
        };

        // Store snapshot data
        let snapshot_path = self.snapshot_path(&snapshot_id);
        fs::write(&snapshot_path, &bytes)?;

        // Store entry in index
        let entry_bytes = rkyv::to_bytes::<RkyvError>(&entry)
            .map_err(|e| anyhow!("Failed to serialize entry: {}", e))?;
        self.snapshots_tree
            .insert(snapshot_id.as_bytes(), entry_bytes.as_slice())?;

        // Update manifest
        self.update_manifest(&entry)?;

        // Cleanup old snapshots
        self.cleanup_old_snapshots()?;

        info!(
            snapshot_id = %snapshot_id,
            sequence = snapshot.header.sequence_number,
            size_bytes = bytes.len(),
            "Snapshot created"
        );

        Ok(entry)
    }

    /// Load a snapshot by ID
    pub fn load_snapshot(&self, snapshot_id: &str) -> Result<SystemSnapshot> {
        let snapshot_path = self.snapshot_path(snapshot_id);

        if !snapshot_path.exists() {
            return Err(anyhow!("Snapshot not found: {}", snapshot_id));
        }

        let bytes = fs::read(&snapshot_path)?;

        // Verify integrity
        let entry = self
            .get_snapshot_entry(snapshot_id)?
            .ok_or_else(|| anyhow!("Snapshot entry not found"))?;

        match check_snapshot_hash(&entry.hash, &bytes) {
            (SnapshotHashStatus::Verified, _) => {}
            (SnapshotHashStatus::LegacyHash, _) => warn!(
                snapshot_id = %snapshot_id,
                "Snapshot has a legacy 64-bit hash; re-create it to store a SHA-256 hash"
            ),
            (SnapshotHashStatus::Failed, calculated_hash) => {
                return Err(anyhow!(
                    "Snapshot integrity check failed: expected {}, got {}",
                    entry.hash,
                    calculated_hash
                ));
            }
        }

        // Deserialize with rkyv (zero-copy where possible)
        let snapshot: SystemSnapshot =
            rkyv::from_bytes::<SystemSnapshot, RkyvError>(&aligned(&bytes))
                .map_err(|e| anyhow!("Failed to validate snapshot: {}", e))?;

        // Verify header
        if !snapshot.header.verify_magic() {
            return Err(anyhow!("Invalid snapshot magic bytes"));
        }

        if !snapshot.header.verify_version() {
            return Err(anyhow!(
                "Incompatible snapshot version: {} (expected {})",
                snapshot.header.version,
                SNAPSHOT_VERSION
            ));
        }

        info!(
            snapshot_id = %snapshot_id,
            sequence = snapshot.header.sequence_number,
            "Snapshot loaded"
        );

        Ok(snapshot)
    }

    /// Load the latest snapshot
    pub fn load_latest(&self) -> Result<Option<SystemSnapshot>> {
        let manifest = self.get_manifest()?;

        match manifest.latest_snapshot_id {
            Some(id) => Ok(Some(self.load_snapshot(&id)?)),
            None => Ok(None),
        }
    }

    /// Get snapshot entry by ID
    pub fn get_snapshot_entry(&self, snapshot_id: &str) -> Result<Option<SnapshotEntry>> {
        match self.snapshots_tree.get(snapshot_id.as_bytes())? {
            Some(bytes) => {
                let entry: SnapshotEntry =
                    rkyv::from_bytes::<SnapshotEntry, RkyvError>(&aligned(&bytes))
                        .map_err(|e| anyhow!("Failed to deserialize entry: {}", e))?;
                Ok(Some(entry))
            }
            None => Ok(None),
        }
    }

    /// List all available snapshots
    pub fn list_snapshots(&self) -> Result<Vec<SnapshotEntry>> {
        let manifest = self.get_manifest()?;
        Ok(manifest.snapshots)
    }

    /// Delete a snapshot by ID
    pub fn delete_snapshot(&self, snapshot_id: &str) -> Result<()> {
        let snapshot_path = self.snapshot_path(snapshot_id);

        if snapshot_path.exists() {
            fs::remove_file(&snapshot_path)?;
        }

        self.snapshots_tree.remove(snapshot_id.as_bytes())?;

        // Update manifest
        let mut manifest = self.get_manifest()?;
        manifest.snapshots.retain(|e| e.id != snapshot_id);
        if manifest.latest_snapshot_id.as_deref() == Some(snapshot_id) {
            manifest.latest_snapshot_id = manifest.snapshots.last().map(|e| e.id.clone());
        }
        self.save_manifest(&manifest)?;

        info!(snapshot_id = %snapshot_id, "Snapshot deleted");

        Ok(())
    }

    /// Verify a snapshot's integrity without loading it fully
    pub fn verify_snapshot(&self, snapshot_id: &str) -> Result<VerificationResult> {
        let snapshot_path = self.snapshot_path(snapshot_id);

        if !snapshot_path.exists() {
            return Ok(VerificationResult {
                valid: false,
                error: Some("Snapshot file not found".to_string()),
                ..Default::default()
            });
        }

        let bytes = fs::read(&snapshot_path)?;

        // Get expected hash
        let entry = match self.get_snapshot_entry(snapshot_id)? {
            Some(e) => e,
            None => {
                return Ok(VerificationResult {
                    valid: false,
                    error: Some("Snapshot entry not found in index".to_string()),
                    ..Default::default()
                });
            }
        };

        // Verify hash
        let (hash_status, calculated_hash) = check_snapshot_hash(&entry.hash, &bytes);
        if hash_status == SnapshotHashStatus::Failed {
            return Ok(VerificationResult {
                valid: false,
                error: Some(format!(
                    "Hash mismatch: expected {}, got {}",
                    entry.hash, calculated_hash
                )),
                ..Default::default()
            });
        }
        let warning = (hash_status == SnapshotHashStatus::LegacyHash).then(|| {
            "Legacy 64-bit hash: a weak integrity check only; re-create the snapshot to store a SHA-256 hash".to_string()
        });

        // Try to parse the archived data
        let aligned_bytes = aligned(&bytes);
        match rkyv::access::<ArchivedSystemSnapshot, RkyvError>(&aligned_bytes) {
            Ok(archived) => Ok(VerificationResult {
                valid: hash_status == SnapshotHashStatus::Verified,
                hash_status,
                snapshot_id: snapshot_id.to_string(),
                sequence_number: archived.header.sequence_number.to_native(),
                size_bytes: bytes.len() as u64,
                hash: calculated_hash,
                error: None,
                warning,
            }),
            Err(e) => Ok(VerificationResult {
                valid: false,
                error: Some(format!("Archive validation failed: {}", e)),
                ..Default::default()
            }),
        }
    }

    /// Get the manifest
    fn get_manifest(&self) -> Result<SnapshotManifest> {
        match self.snapshots_tree.get(MANIFEST_KEY)? {
            Some(bytes) => {
                let manifest: SnapshotManifest =
                    rkyv::from_bytes::<SnapshotManifest, RkyvError>(&aligned(&bytes))
                        .map_err(|e| anyhow!("Failed to deserialize manifest: {}", e))?;
                Ok(manifest)
            }
            None => Ok(SnapshotManifest::default()),
        }
    }

    /// Save the manifest
    fn save_manifest(&self, manifest: &SnapshotManifest) -> Result<()> {
        let bytes = rkyv::to_bytes::<RkyvError>(manifest)
            .map_err(|e| anyhow!("Failed to serialize manifest: {}", e))?;
        self.snapshots_tree.insert(MANIFEST_KEY, bytes.as_slice())?;
        Ok(())
    }

    /// Update manifest with new snapshot
    fn update_manifest(&self, entry: &SnapshotEntry) -> Result<()> {
        let mut manifest = self.get_manifest()?;
        manifest.snapshots.push(entry.clone());
        manifest.latest_snapshot_id = Some(entry.id.clone());
        self.save_manifest(&manifest)
    }

    /// Cleanup old snapshots beyond max_snapshots
    fn cleanup_old_snapshots(&self) -> Result<()> {
        let mut manifest = self.get_manifest()?;

        while manifest.snapshots.len() > self.config.max_snapshots {
            if let Some(oldest) = manifest.snapshots.first().cloned() {
                let snapshot_path = self.snapshot_path(&oldest.id);
                if snapshot_path.exists() {
                    fs::remove_file(&snapshot_path)?;
                }
                self.snapshots_tree.remove(oldest.id.as_bytes())?;
                manifest.snapshots.remove(0);

                debug!(snapshot_id = %oldest.id, "Old snapshot cleaned up");
            } else {
                break;
            }
        }

        self.save_manifest(&manifest)?;
        Ok(())
    }

    /// Get the file path for a snapshot
    fn snapshot_path(&self, snapshot_id: &str) -> PathBuf {
        self.config
            .storage_path
            .join(format!("{}.snap", snapshot_id))
    }

    /// Get storage statistics
    pub fn stats(&self) -> Result<SnapshotStats> {
        let manifest = self.get_manifest()?;
        let total_size: u64 = manifest.snapshots.iter().map(|e| e.size_bytes).sum();

        Ok(SnapshotStats {
            snapshot_count: manifest.snapshots.len(),
            total_size_bytes: total_size,
            latest_sequence: manifest.snapshots.last().map(|e| e.sequence_number),
            oldest_sequence: manifest.snapshots.first().map(|e| e.sequence_number),
        })
    }

    /// Flush all pending writes to disk
    pub fn flush(&self) -> Result<()> {
        self.db.flush()?;
        Ok(())
    }

    /// Get the storage path
    pub fn storage_path(&self) -> &std::path::Path {
        &self.config.storage_path
    }
}

/// Result of snapshot verification
#[derive(Debug, Clone, Default)]
pub struct VerificationResult {
    /// `true` only when the SHA-256 hash matched and the archive is valid.
    /// A snapshot with a matching legacy hash is not `valid`; see
    /// `hash_status`.
    pub valid: bool,
    /// How the stored hash was checked.
    pub hash_status: SnapshotHashStatus,
    pub snapshot_id: String,
    pub sequence_number: u64,
    pub size_bytes: u64,
    pub hash: String,
    pub error: Option<String>,
    /// Set for snapshots with a legacy hash.
    pub warning: Option<String>,
}

/// Snapshot storage statistics
#[derive(Debug, Clone)]
pub struct SnapshotStats {
    pub snapshot_count: usize,
    pub total_size_bytes: u64,
    pub latest_sequence: Option<u64>,
    pub oldest_sequence: Option<u64>,
}

/// Copy bytes into a 16-byte aligned buffer. rkyv validates alignment, and
/// neither `fs::read` nor sled guarantee it for the returned buffers.
fn aligned(bytes: &[u8]) -> AlignedVec {
    let mut v = AlignedVec::with_capacity(bytes.len());
    v.extend_from_slice(bytes);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_snapshot(seq: u64) -> SystemSnapshot {
        let mut snapshot = SystemSnapshot {
            header: SnapshotHeader::new(seq, format!("Test snapshot {}", seq), "test".to_string()),
            ..Default::default()
        };

        // Add some test data
        snapshot.market_engine.sequence_number = seq;
        snapshot.market_engine.orders.push(SnapshotOrder {
            id: [1u8; 16],
            surface_id: "TEST-SURFACE".to_string(),
            hedger_id: "hedger-1".to_string(),
            side: 0,
            order_type: 1,
            quantity: 100,
            price: Some(5000),
            timestamp: Utc::now().timestamp(),
            status: 0,
            filled_quantity: 0,
            type_data: vec![],
        });

        snapshot
    }

    #[test]
    fn test_create_and_load_snapshot() {
        let manager = SnapshotManager::new_temporary().unwrap();
        let snapshot = create_test_snapshot(100);

        let entry = manager
            .create_snapshot(snapshot.clone(), Some("Test".to_string()))
            .unwrap();
        assert_eq!(entry.sequence_number, 100);

        let loaded = manager.load_snapshot(&entry.id).unwrap();
        assert_eq!(loaded.header.sequence_number, 100);
        assert_eq!(loaded.market_engine.orders.len(), 1);
    }

    #[test]
    fn test_list_snapshots() {
        let manager = SnapshotManager::new_temporary().unwrap();

        manager
            .create_snapshot(create_test_snapshot(1), None)
            .unwrap();
        manager
            .create_snapshot(create_test_snapshot(2), None)
            .unwrap();
        manager
            .create_snapshot(create_test_snapshot(3), None)
            .unwrap();

        let snapshots = manager.list_snapshots().unwrap();
        assert_eq!(snapshots.len(), 3);
    }

    #[test]
    fn test_load_latest() {
        let manager = SnapshotManager::new_temporary().unwrap();

        manager
            .create_snapshot(create_test_snapshot(10), None)
            .unwrap();
        manager
            .create_snapshot(create_test_snapshot(20), None)
            .unwrap();

        let latest = manager.load_latest().unwrap().unwrap();
        assert_eq!(latest.header.sequence_number, 20);
    }

    #[test]
    fn test_verify_snapshot() {
        let manager = SnapshotManager::new_temporary().unwrap();
        let entry = manager
            .create_snapshot(create_test_snapshot(100), None)
            .unwrap();

        let result = manager.verify_snapshot(&entry.id).unwrap();
        assert!(result.valid);
        assert_eq!(result.sequence_number, 100);
    }

    #[test]
    fn test_snapshot_hash_known_vector() {
        // Computed independently from the encoding documented on
        // `snapshot_hash`.
        assert_eq!(
            snapshot_hash(b"EVTSNAP\0eventindex snapshot test vector"),
            "sha256:fa28b98494463bcb775ad9860ab90793ff557f1a92203c15e18b8cfdd196b270"
        );
        assert_eq!(
            snapshot_hash(b""),
            "sha256:4b641b6ab6adb453f0eaf86510bf98a02f2a42f9fb517670817c15342220039c"
        );
    }

    #[test]
    fn test_snapshot_entry_uses_sha256() {
        let manager = SnapshotManager::new_temporary().unwrap();
        let entry = manager
            .create_snapshot(create_test_snapshot(100), None)
            .unwrap();
        let bytes = fs::read(manager.snapshot_path(&entry.id)).unwrap();
        assert_eq!(entry.hash, snapshot_hash(&bytes));

        let result = manager.verify_snapshot(&entry.id).unwrap();
        assert_eq!(result.hash_status, SnapshotHashStatus::Verified);
        assert!(result.warning.is_none());
    }

    #[test]
    fn test_tampered_snapshot_is_rejected() {
        let manager = SnapshotManager::new_temporary().unwrap();
        let entry = manager
            .create_snapshot(create_test_snapshot(100), None)
            .unwrap();
        let path = manager.snapshot_path(&entry.id);
        let original = fs::read(&path).unwrap();

        // Flipping any single byte of the file breaks verification.
        for i in 0..original.len() {
            let mut bytes = original.clone();
            bytes[i] ^= 1;
            fs::write(&path, &bytes).unwrap();
            let result = manager.verify_snapshot(&entry.id).unwrap();
            assert!(!result.valid, "byte {i} is not covered");
            assert_eq!(result.hash_status, SnapshotHashStatus::Failed);
        }
        fs::write(&path, &original).unwrap();
        assert!(manager.verify_snapshot(&entry.id).unwrap().valid);

        // Truncating or extending the file breaks it too.
        fs::write(&path, &original[..original.len() - 1]).unwrap();
        assert!(manager.load_snapshot(&entry.id).is_err());
        let mut longer = original.clone();
        longer.push(0);
        fs::write(&path, &longer).unwrap();
        assert!(manager.load_snapshot(&entry.id).is_err());
    }

    #[test]
    fn test_legacy_snapshot_is_reported_as_legacy() {
        let manager = SnapshotManager::new_temporary().unwrap();
        let entry = manager
            .create_snapshot(create_test_snapshot(100), None)
            .unwrap();
        let bytes = fs::read(manager.snapshot_path(&entry.id)).unwrap();

        // Rewrite the index entry the way earlier releases stored it.
        let legacy_entry = SnapshotEntry {
            hash: legacy_snapshot_hash(&bytes),
            ..entry.clone()
        };
        assert!(!legacy_entry.hash.starts_with(SNAPSHOT_HASH_PREFIX));
        let entry_bytes = rkyv::to_bytes::<RkyvError>(&legacy_entry).unwrap();
        manager
            .snapshots_tree
            .insert(entry.id.as_bytes(), entry_bytes.as_slice())
            .unwrap();

        let result = manager.verify_snapshot(&entry.id).unwrap();
        assert_eq!(result.hash_status, SnapshotHashStatus::LegacyHash);
        assert!(!result.valid);
        assert!(result.warning.is_some());
        assert!(result.error.is_none());

        // Legacy snapshots still load, and re-creating one stores SHA-256.
        let loaded = manager.load_snapshot(&entry.id).unwrap();
        let upgraded = manager.create_snapshot(loaded, None).unwrap();
        assert!(upgraded.hash.starts_with(SNAPSHOT_HASH_PREFIX));
        assert!(manager.verify_snapshot(&upgraded.id).unwrap().valid);
    }

    #[test]
    fn test_delete_snapshot() {
        let manager = SnapshotManager::new_temporary().unwrap();
        let entry = manager
            .create_snapshot(create_test_snapshot(100), None)
            .unwrap();

        assert!(manager.get_snapshot_entry(&entry.id).unwrap().is_some());

        manager.delete_snapshot(&entry.id).unwrap();

        assert!(manager.get_snapshot_entry(&entry.id).unwrap().is_none());
    }

    #[test]
    fn test_stats() {
        let manager = SnapshotManager::new_temporary().unwrap();

        manager
            .create_snapshot(create_test_snapshot(10), None)
            .unwrap();
        manager
            .create_snapshot(create_test_snapshot(20), None)
            .unwrap();

        let stats = manager.stats().unwrap();
        assert_eq!(stats.snapshot_count, 2);
        assert_eq!(stats.latest_sequence, Some(20));
        assert_eq!(stats.oldest_sequence, Some(10));
    }
}

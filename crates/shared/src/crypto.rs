use anyhow::{anyhow, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};

/// Ed25519 key management for audit and attestation
#[derive(Debug, Clone)]
pub struct EventIndexKeypair {
    pub signing_key: SigningKey,
    pub verifying_key: VerifyingKey,
    pub domain: String,
}

impl EventIndexKeypair {
    /// Generate a new keypair for a specific domain (e.g., "market", "oracle", "audit")
    pub fn new(domain: &str) -> Self {
        let mut csprng = OsRng;
        let signing_key = SigningKey::generate(&mut csprng);
        let verifying_key = signing_key.verifying_key();

        Self {
            signing_key,
            verifying_key,
            domain: domain.to_string(),
        }
    }

    /// Create keypair from existing secret key bytes
    pub fn from_secret_bytes(domain: &str, secret_bytes: &[u8]) -> Result<Self> {
        if secret_bytes.len() != 32 {
            return Err(anyhow!("Invalid secret key length"));
        }

        let mut key_bytes = [0u8; 32];
        key_bytes.copy_from_slice(secret_bytes);
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let verifying_key = signing_key.verifying_key();

        Ok(Self {
            signing_key,
            verifying_key,
            domain: domain.to_string(),
        })
    }

    /// Sign data and return signature
    pub fn sign(&self, data: &[u8]) -> Signature {
        self.signing_key.sign(data)
    }

    /// Get public key bytes
    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.verifying_key.to_bytes()
    }

    /// Get secret key bytes (use carefully!)
    pub fn secret_key_bytes(&self) -> [u8; 32] {
        self.signing_key.to_bytes()
    }

    /// Verify signature against this keypair's public key
    pub fn verify(&self, data: &[u8], signature: &Signature) -> Result<()> {
        self.verifying_key
            .verify(data, signature)
            .map_err(|e| anyhow!("Signature verification failed: {}", e))
    }
}

/// Verify signature with public key bytes
pub fn verify_signature(
    data: &[u8],
    signature_bytes: &[u8],
    public_key_bytes: &[u8],
) -> Result<()> {
    if signature_bytes.len() != 64 {
        return Err(anyhow!("Invalid signature length"));
    }

    if public_key_bytes.len() != 32 {
        return Err(anyhow!("Invalid public key length"));
    }

    let mut pk_bytes = [0u8; 32];
    pk_bytes.copy_from_slice(public_key_bytes);
    let verifying_key =
        VerifyingKey::from_bytes(&pk_bytes).map_err(|e| anyhow!("Invalid public key: {}", e))?;

    let mut sig_bytes = [0u8; 64];
    sig_bytes.copy_from_slice(signature_bytes);
    let signature = Signature::from_bytes(&sig_bytes);

    verifying_key
        .verify(data, &signature)
        .map_err(|e| anyhow!("Signature verification failed: {}", e))
}

/// Signed data structure: changes to `data` are detectable by anyone who
/// holds and trusts `public_key`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedData<T> {
    pub data: T,
    pub signature: Vec<u8>,
    pub public_key: Vec<u8>,
    pub domain: String,
    pub signed_at: chrono::DateTime<chrono::Utc>,
}

impl<T> SignedData<T>
where
    T: Serialize,
{
    /// Create signed data
    pub fn new(data: T, keypair: &EventIndexKeypair) -> Result<Self> {
        let serialized = bincode::serialize(&data)?;
        let signature = keypair.sign(&serialized);

        Ok(Self {
            data,
            signature: signature.to_bytes().to_vec(),
            public_key: keypair.public_key_bytes().to_vec(),
            domain: keypair.domain.clone(),
            signed_at: chrono::Utc::now(),
        })
    }

    /// Verify the signature of this signed data
    pub fn verify(&self) -> Result<()> {
        let serialized = bincode::serialize(&self.data)?;
        verify_signature(&serialized, &self.signature, &self.public_key)
    }
}

/// Key derivation for deterministic key generation
pub fn derive_keypair_from_seed(domain: &str, seed: &[u8]) -> Result<EventIndexKeypair> {
    if seed.len() < 32 {
        return Err(anyhow!("Seed must be at least 32 bytes"));
    }

    // Use first 32 bytes as secret key
    let secret_bytes = &seed[..32];
    EventIndexKeypair::from_secret_bytes(domain, secret_bytes)
}

/// Key management for different domains
#[derive(Debug, Clone)]
pub struct KeyManager {
    market_keypair: EventIndexKeypair,
    oracle_keypair: EventIndexKeypair,
    audit_keypair: EventIndexKeypair,
    compliance_keypair: EventIndexKeypair,
}

impl KeyManager {
    /// Create new key manager with random keys
    pub fn new() -> Self {
        Self {
            market_keypair: EventIndexKeypair::new("market"),
            oracle_keypair: EventIndexKeypair::new("oracle"),
            audit_keypair: EventIndexKeypair::new("audit"),
            compliance_keypair: EventIndexKeypair::new("compliance"),
        }
    }

    /// Create key manager from seed (for deterministic deployment)
    pub fn from_seed(seed: &[u8]) -> Result<Self> {
        if seed.len() < 128 {
            return Err(anyhow!("Seed must be at least 128 bytes for all domains"));
        }

        Ok(Self {
            market_keypair: derive_keypair_from_seed("market", &seed[0..32])?,
            oracle_keypair: derive_keypair_from_seed("oracle", &seed[32..64])?,
            audit_keypair: derive_keypair_from_seed("audit", &seed[64..96])?,
            compliance_keypair: derive_keypair_from_seed("compliance", &seed[96..128])?,
        })
    }

    /// Get keypair for specific domain
    pub fn get_keypair(&self, domain: &str) -> Result<&EventIndexKeypair> {
        match domain {
            "market" => Ok(&self.market_keypair),
            "oracle" => Ok(&self.oracle_keypair),
            "audit" => Ok(&self.audit_keypair),
            "compliance" => Ok(&self.compliance_keypair),
            _ => Err(anyhow!("Unknown domain: {}", domain)),
        }
    }

    /// Sign data with domain-specific key
    pub fn sign(&self, domain: &str, data: &[u8]) -> Result<Signature> {
        let keypair = self.get_keypair(domain)?;
        Ok(keypair.sign(data))
    }

    /// Verify signature with domain-specific key
    pub fn verify(&self, domain: &str, data: &[u8], signature: &Signature) -> Result<()> {
        let keypair = self.get_keypair(domain)?;
        keypair.verify(data, signature)
    }
}

impl Default for KeyManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_keypair_generation() {
        let keypair = EventIndexKeypair::new("test");
        assert_eq!(keypair.domain, "test");

        let data = b"test data";
        let signature = keypair.sign(data);
        assert!(keypair.verify(data, &signature).is_ok());
    }

    #[test]
    fn test_signed_data() {
        let keypair = EventIndexKeypair::new("test");
        let data = "test payload".to_string();

        let signed = SignedData::new(data, &keypair).unwrap();
        assert!(signed.verify().is_ok());
    }

    #[test]
    fn test_key_manager() {
        let key_manager = KeyManager::new();
        let data = b"test data";

        let signature = key_manager.sign("market", data).unwrap();
        assert!(key_manager.verify("market", data, &signature).is_ok());

        // Should fail with wrong domain
        assert!(key_manager.verify("oracle", data, &signature).is_err());
    }

    #[test]
    fn test_deterministic_keys() {
        let seed = [0u8; 128];
        let km1 = KeyManager::from_seed(&seed).unwrap();
        let km2 = KeyManager::from_seed(&seed).unwrap();

        // Should generate same keys from same seed
        assert_eq!(
            km1.market_keypair.public_key_bytes(),
            km2.market_keypair.public_key_bytes()
        );
    }
}

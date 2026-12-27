//! Encryption-at-rest for AI secrets (provider API key, optional GitHub token).
//!
//! Secrets are stored as `enc:v1:<base64(nonce || ciphertext)>` using
//! AES-256-GCM with a random 96-bit nonce per value. The master key is read
//! from `FORTENLOG_AI_MASTER_KEY` (64 hex chars or standard base64 of 32 bytes)
//! or generated once into `./data/ai_master.key` with mode 0600.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rand::RngCore;
use std::path::Path;

const PREFIX: &str = "enc:v1:";

fn decode_master_key(raw: &str) -> Option<[u8; 32]> {
    let trimmed = raw.trim();
    if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut key = [0u8; 32];
        for (i, chunk) in trimmed.as_bytes().chunks(2).enumerate() {
            let byte = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
            key[i] = byte;
        }
        return Some(key);
    }
    if let Ok(bytes) = STANDARD.decode(trimmed) {
        if bytes.len() == 32 {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            return Some(key);
        }
    }
    None
}

fn load_master_key(base_dir: &Path) -> Result<[u8; 32], String> {
    if let Ok(value) = std::env::var("FORTENLOG_AI_MASTER_KEY") {
        if !value.trim().is_empty() {
            return decode_master_key(&value).ok_or_else(|| {
                "FORTENLOG_AI_MASTER_KEY must be 64 hex characters or base64 of 32 bytes".to_string()
            });
        }
    }
    let path = base_dir.join("ai_master.key");
    if let Ok(existing) = std::fs::read_to_string(&path) {
        if let Some(key) = decode_master_key(&existing) {
            return Ok(key);
        }
        return Err("ai_master.key is invalid".to_string());
    }
    let mut key = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut key);
    let encoded: String = key.iter().map(|b| format!("{:02x}", b)).collect();
    std::fs::create_dir_all(base_dir).map_err(|_| "failed to create data directory".to_string())?;
    std::fs::write(&path, format!("{}\n", encoded)).map_err(|_| "failed to write ai_master.key".to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o600);
            let _ = std::fs::set_permissions(&path, perms);
        }
    }
    Ok(key)
}

pub fn encrypt_secret(plaintext: &str, base_dir: &Path) -> Result<String, String> {
    if plaintext.is_empty() {
        return Err("cannot encrypt an empty secret".to_string());
    }
    let key = load_master_key(base_dir)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "invalid encryption key".to_string())?;
    let mut nonce_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_bytes())
        .map_err(|_| "secret encryption failed".to_string())?;
    let mut out = Vec::with_capacity(12 + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(format!("{}{}", PREFIX, STANDARD.encode(out)))
}

pub fn decrypt_secret(encoded: &str, base_dir: &Path) -> Result<String, String> {
    let payload = encoded
        .strip_prefix(PREFIX)
        .ok_or_else(|| "unsupported secret format".to_string())?;
    let raw = STANDARD.decode(payload).map_err(|_| "invalid secret encoding".to_string())?;
    if raw.len() < 12 + 16 {
        return Err("secret payload is too short".to_string());
    }
    let key = load_master_key(base_dir)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "invalid encryption key".to_string())?;
    let plaintext = cipher
        .decrypt(Nonce::from_slice(&raw[..12]), &raw[12..])
        .map_err(|_| "secret decryption failed".to_string())?;
    String::from_utf8(plaintext).map_err(|_| "secret is not valid UTF-8".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("fl_crypto_{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn roundtrip_and_tamper() {
        let dir = temp_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let enc = encrypt_secret("sk-secret-value", &dir).unwrap();
        assert!(enc.starts_with("enc:v1:"));
        assert!(!enc.contains("sk-secret-value"));
        assert_eq!(decrypt_secret(&enc, &dir).unwrap(), "sk-secret-value");

        // Random nonce means ciphertexts differ for the same plaintext.
        let enc2 = encrypt_secret("sk-secret-value", &dir).unwrap();
        assert_ne!(enc, enc2);

        let mut tampered = enc.clone().into_bytes();
        let last = tampered.len() - 1;
        tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(tampered).unwrap();
        assert!(decrypt_secret(&tampered, &dir).is_err());

        // Different data dir generates a different master key.
        let dir2 = temp_dir();
        std::fs::create_dir_all(&dir2).unwrap();
        assert!(decrypt_secret(&enc, &dir2).is_err());

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }
}

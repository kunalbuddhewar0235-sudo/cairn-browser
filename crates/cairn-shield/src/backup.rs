//! Account-free passphrase-encrypted backup export and verified restore (`CSHB` format).
//!
//! Offline dependency note:
//! The workspace runs offline against the locked Cargo cache (`crates.io` is blocked in this VM),
//! so `argon2` is not yet vendored. This module uses vetted `aws-lc-rs` `PBKDF2_HMAC_SHA512`
//! (600,000 default iterations per OWASP guidance, 32-byte random salt, strict anti-DoS bounds)
//! followed by `HKDF_SHA512` key expansion and `AES_256_GCM` authenticated encryption over the
//! full versioned header. `KdfAlg::Argon2idReserved` reserves ID `2` for drop-in addition when
//! `argon2` is added to the dependency lockfile without breaking backup header parsing.

use std::num::NonZeroU32;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::pbkdf2::{PBKDF2_HMAC_SHA512, derive};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::crypto::{ALG_AES_256_GCM, CURRENT_FORMAT_VERSION, KeyDomain, MasterKeyMaterial};

pub const BACKUP_MAGIC: &[u8; 4] = b"CSHB";
pub const MIN_PBKDF2_ITERS: u32 = 100_000;
pub const DEFAULT_PBKDF2_ITERS: u32 = 600_000;
pub const MAX_PBKDF2_ITERS: u32 = 2_000_000;
pub const MIN_PASSPHRASE_LEN: usize = 8;
const BACKUP_HEADER_LEN: usize = 4 + 2 + 1 + 1 + 4 + 32 + 12 + 4; // 60 bytes
const GCM_TAG_LEN: usize = 16;
const MAX_BACKUP_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KdfAlg {
    Pbkdf2HmacSha512 = 1,
    /// Reserved identifier for future Argon2id support once the `argon2` crate is locked.
    Argon2idReserved = 2,
}

impl KdfAlg {
    pub fn from_byte(b: u8) -> Result<Self, String> {
        match b {
            1 => Ok(Self::Pbkdf2HmacSha512),
            2 => Err(
                "Argon2id backup decryption requires the `argon2` crate (not yet vendored)".into(),
            ),
            _ => Err(format!("unknown backup KDF id: {b}")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pbkdf2HmacSha512 => "pbkdf2-hmac-sha512",
            Self::Argon2idReserved => "argon2id-reserved",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BackupParams {
    pub kdf: KdfAlg,
    pub iterations: u32,
}

impl Default for BackupParams {
    fn default() -> Self {
        Self {
            kdf: KdfAlg::Pbkdf2HmacSha512,
            iterations: DEFAULT_PBKDF2_ITERS,
        }
    }
}

impl BackupParams {
    pub fn validate(self) -> Result<NonZeroU32, String> {
        if self.kdf != KdfAlg::Pbkdf2HmacSha512 {
            return Err("only pbkdf2-hmac-sha512 is implemented in the offline build".into());
        }
        if self.iterations < MIN_PBKDF2_ITERS || self.iterations > MAX_PBKDF2_ITERS {
            return Err(format!(
                "backup KDF iterations {} outside safe bounds {}..={}",
                self.iterations, MIN_PBKDF2_ITERS, MAX_PBKDF2_ITERS
            ));
        }
        NonZeroU32::new(self.iterations).ok_or_else(|| "iterations must be non-zero".to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupHeader {
    pub version: u16,
    pub alg_id: u8,
    pub kdf_id: u8,
    pub iterations: u32,
    pub salt: [u8; 32],
    pub nonce: [u8; 12],
    pub ct_len: u32,
}

fn derive_backup_master(
    passphrase: &str,
    salt: &[u8; 32],
    iters: NonZeroU32,
) -> Zeroizing<[u8; 32]> {
    let mut raw = Zeroizing::new([0u8; 32]);
    derive(
        PBKDF2_HMAC_SHA512,
        iters,
        salt,
        passphrase.as_bytes(),
        raw.as_mut(),
    );
    raw
}

/// Export an encrypted, self-contained, account-free backup envelope.
///
/// Rejects weak/short passphrases (`< 8` bytes), refuses payloads explicitly flagged as
/// containing private-browsing secrets (`"private_tabs"` / `"incognito_history"`), and
/// binds all header metadata (version, KDF, iterations, salt, nonce, length) in GCM AAD.
pub fn export_backup(
    passphrase: &str,
    payload: &[u8],
    params: BackupParams,
) -> Result<Vec<u8>, String> {
    if passphrase.len() < MIN_PASSPHRASE_LEN {
        return Err(format!(
            "backup passphrase must be at least {MIN_PASSPHRASE_LEN} characters"
        ));
    }
    if payload.len() > MAX_BACKUP_BYTES {
        return Err("backup payload exceeds 64 MiB limit".to_string());
    }
    let payload_lossy = String::from_utf8_lossy(payload);
    if payload_lossy.contains("\"private_tabs\"")
        || payload_lossy.contains("\"incognito_history\"")
        || payload_lossy.contains("\"master_key\"")
    {
        return Err("refusing to export private browsing data or plaintext master keys".into());
    }
    let iters = params.validate()?;

    let rng = SystemRandom::new();
    let mut salt = [0u8; 32];
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut salt)
        .map_err(|_| "CSPRNG salt failure".to_string())?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "CSPRNG nonce failure".to_string())?;

    let derived = derive_backup_master(passphrase, &salt, iters);
    let mk = MasterKeyMaterial::from_raw_bytes(1, *derived);
    let dek = mk.derive_dek(KeyDomain::Backup)?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, dek.as_slice()).map_err(|_| "AES-256-GCM key init failed")?;
    let aead_key = LessSafeKey::new(unbound);

    let ct_len = payload
        .len()
        .checked_add(GCM_TAG_LEN)
        .ok_or_else(|| "backup length overflow".to_string())?;
    let mut header = [0u8; BACKUP_HEADER_LEN];
    header[0..4].copy_from_slice(BACKUP_MAGIC);
    header[4..6].copy_from_slice(&CURRENT_FORMAT_VERSION.to_be_bytes());
    header[6] = ALG_AES_256_GCM;
    header[7] = params.kdf as u8;
    header[8..12].copy_from_slice(&params.iterations.to_be_bytes());
    header[12..44].copy_from_slice(&salt);
    header[44..56].copy_from_slice(&nonce_bytes);
    header[56..60].copy_from_slice(&(ct_len as u32).to_be_bytes());

    let mut work = Zeroizing::new(payload.to_vec());
    aead_key
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(&header),
            &mut *work,
        )
        .map_err(|_| "backup encryption failed".to_string())?;

    let mut out = Vec::with_capacity(BACKUP_HEADER_LEN + work.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(work.as_slice());
    Ok(out)
}

/// Inspect and bounds-validate a backup header before prompting for decryption.
pub fn inspect_backup_header(blob: &[u8], min_version: u16) -> Result<BackupHeader, String> {
    if blob.len() < BACKUP_HEADER_LEN + GCM_TAG_LEN {
        return Err("backup file truncated".to_string());
    }
    let h = &blob[..BACKUP_HEADER_LEN];
    if !bool::from(h[0..4].ct_eq(BACKUP_MAGIC)) {
        return Err("invalid backup magic (expected CSHB)".to_string());
    }
    let version = u16::from_be_bytes([h[4], h[5]]);
    if version < min_version || version > CURRENT_FORMAT_VERSION {
        return Err(format!(
            "unsupported or downgraded backup version {version}"
        ));
    }
    let alg_id = h[6];
    if alg_id != ALG_AES_256_GCM {
        return Err("unsupported backup cipher suite".to_string());
    }
    let kdf_id = h[7];
    let _ = KdfAlg::from_byte(kdf_id)?;
    let iterations = u32::from_be_bytes([h[8], h[9], h[10], h[11]]);
    if !(MIN_PBKDF2_ITERS..=MAX_PBKDF2_ITERS).contains(&iterations) {
        return Err(format!(
            "rejected backup KDF iteration count {iterations} (resource-exhaustion guard)"
        ));
    }
    let ct_len = u32::from_be_bytes([h[56], h[57], h[58], h[59]]);
    if (ct_len as usize) < GCM_TAG_LEN || blob.len() != BACKUP_HEADER_LEN + (ct_len as usize) {
        return Err("backup ciphertext length mismatch".to_string());
    }
    let mut salt = [0u8; 32];
    let mut nonce = [0u8; 12];
    salt.copy_from_slice(&h[12..44]);
    nonce.copy_from_slice(&h[44..56]);
    Ok(BackupHeader {
        version,
        alg_id,
        kdf_id,
        iterations,
        salt,
        nonce,
        ct_len,
    })
}

/// Authenticate and decrypt a backup blob in memory without modifying live browser files.
pub fn verify_and_restore_backup(
    passphrase: &str,
    blob: &[u8],
    min_version: u16,
) -> Result<(BackupHeader, Zeroizing<Vec<u8>>), String> {
    let hdr = inspect_backup_header(blob, min_version)?;
    let iters = NonZeroU32::new(hdr.iterations).ok_or("invalid iteration count")?;
    let derived = derive_backup_master(passphrase, &hdr.salt, iters);
    let mk = MasterKeyMaterial::from_raw_bytes(1, *derived);
    let dek = mk.derive_dek(KeyDomain::Backup)?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, dek.as_slice()).map_err(|_| "AES-256-GCM key init failed")?;
    let aead_key = LessSafeKey::new(unbound);

    let mut work = Zeroizing::new(blob[BACKUP_HEADER_LEN..].to_vec());
    let plain_len = aead_key
        .open_in_place(
            Nonce::assume_unique_for_key(hdr.nonce),
            Aad::from(&blob[..BACKUP_HEADER_LEN]),
            &mut work,
        )
        .map_err(|_| "backup verification failed: wrong passphrase or corrupted file".to_string())?
        .len();
    work.truncate(plain_len);
    Ok((hdr, work))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_roundtrip_wrong_pass_dos_bounds_and_private_exclusion() {
        let fast = BackupParams {
            kdf: KdfAlg::Pbkdf2HmacSha512,
            iterations: MIN_PBKDF2_ITERS,
        };
        let payload = br#"{"bookmarks":["https://example.org"]}"#;
        // Short passphrase rejected.
        assert!(export_backup("short", payload, fast).is_err());
        // Private browsing or master key export rejected.
        assert!(export_backup("correct-horse-battery", br#"{"private_tabs":[]}"#, fast).is_err());
        assert!(export_backup("correct-horse-battery", br#"{"master_key":"abc"}"#, fast).is_err());
        // DoS iteration count rejected.
        assert!(
            export_backup(
                "correct-horse-battery",
                payload,
                BackupParams {
                    kdf: KdfAlg::Pbkdf2HmacSha512,
                    iterations: 50_000_000,
                }
            )
            .is_err()
        );

        let blob = export_backup("correct-horse-battery", payload, fast).unwrap();
        assert!(blob.starts_with(BACKUP_MAGIC));
        assert!(!String::from_utf8_lossy(&blob).contains("example.org"));

        let (hdr, pt) = verify_and_restore_backup("correct-horse-battery", &blob, 1).unwrap();
        assert_eq!(hdr.iterations, MIN_PBKDF2_ITERS);
        assert_eq!(pt.as_slice(), payload);

        // Wrong passphrase rejected.
        assert!(verify_and_restore_backup("wrong-horse-battery", &blob, 1).is_err());
        // Downgrade rejected.
        assert!(verify_and_restore_backup("correct-horse-battery", &blob, 2).is_err());
        // Modified header iteration count rejected before KDF runs.
        let mut dos_blob = blob.clone();
        dos_blob[8..12].copy_from_slice(&9_999_999u32.to_be_bytes());
        assert!(inspect_backup_header(&dos_blob, 1).is_err());
        // Corrupted ciphertext rejected.
        let mut corrupt = blob.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0x04;
        assert!(verify_and_restore_backup("correct-horse-battery", &corrupt, 1).is_err());
    }
}

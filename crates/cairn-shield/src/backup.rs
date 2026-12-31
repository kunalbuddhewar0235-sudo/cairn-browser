//! Account-free passphrase-encrypted backup export and verified restore (`CSHB` format).
//!
//! New CSHB v2 backups use Argon2id with a fixed, bounded resource profile and AES-256-GCM.
//! CSHB v1 PBKDF2-HMAC-SHA512 backups remain restorable for compatibility.

use std::num::NonZeroU32;

use argon2::{Algorithm, Argon2, Params, Version};
use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::pbkdf2::{PBKDF2_HMAC_SHA512, derive};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::crypto::{ALG_AES_256_GCM, KeyDomain, MasterKeyMaterial};

pub const BACKUP_MAGIC: &[u8; 4] = b"CSHB";
pub const CURRENT_BACKUP_FORMAT_VERSION: u16 = 2;
pub const MIN_PBKDF2_ITERS: u32 = 100_000;
pub const DEFAULT_PBKDF2_ITERS: u32 = 600_000;
pub const MAX_PBKDF2_ITERS: u32 = 2_000_000;
pub const MIN_ARGON2_T_COST: u32 = 1;
pub const DEFAULT_ARGON2_T_COST: u32 = 3;
pub const MAX_ARGON2_T_COST: u32 = 5;
pub const ARGON2_MEMORY_KIB: u32 = 64 * 1024;
const ARGON2_PARALLELISM: u32 = 1;
pub const MIN_PASSPHRASE_LEN: usize = 8;
const BACKUP_HEADER_LEN: usize = 4 + 2 + 1 + 1 + 4 + 32 + 12 + 4;
const GCM_TAG_LEN: usize = 16;
const MAX_BACKUP_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KdfAlg {
    Pbkdf2HmacSha512 = 1,
    Argon2id = 2,
}

impl KdfAlg {
    pub fn from_byte(b: u8) -> Result<Self, String> {
        match b {
            1 => Ok(Self::Pbkdf2HmacSha512),
            2 => Ok(Self::Argon2id),
            _ => Err(format!("unknown backup KDF id: {b}")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pbkdf2HmacSha512 => "pbkdf2-hmac-sha512",
            Self::Argon2id => "argon2id",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BackupParams {
    pub kdf: KdfAlg,
    pub cost: u32,
}

impl Default for BackupParams {
    fn default() -> Self {
        Self {
            kdf: KdfAlg::Argon2id,
            cost: DEFAULT_ARGON2_T_COST,
        }
    }
}

impl BackupParams {
    pub fn validate(self) -> Result<NonZeroU32, String> {
        let (min, max, label) = match self.kdf {
            KdfAlg::Pbkdf2HmacSha512 => (MIN_PBKDF2_ITERS, MAX_PBKDF2_ITERS, "PBKDF2 iterations"),
            KdfAlg::Argon2id => (MIN_ARGON2_T_COST, MAX_ARGON2_T_COST, "Argon2id time cost"),
        };
        if !(min..=max).contains(&self.cost) {
            return Err(format!(
                "backup {label} {} outside safe bounds {min}..={max}",
                self.cost
            ));
        }
        NonZeroU32::new(self.cost).ok_or_else(|| "KDF cost must be non-zero".to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupHeader {
    pub version: u16,
    pub alg_id: u8,
    pub kdf_id: u8,
    pub cost: u32,
    pub salt: [u8; 32],
    pub nonce: [u8; 12],
    pub ct_len: u32,
}

fn derive_backup_master(
    kdf: KdfAlg,
    passphrase: &str,
    salt: &[u8; 32],
    cost: NonZeroU32,
) -> Result<Zeroizing<[u8; 32]>, String> {
    let mut raw = Zeroizing::new([0u8; 32]);
    match kdf {
        KdfAlg::Pbkdf2HmacSha512 => derive(
            PBKDF2_HMAC_SHA512,
            cost,
            salt,
            passphrase.as_bytes(),
            raw.as_mut(),
        ),
        KdfAlg::Argon2id => {
            let params = Params::new(
                ARGON2_MEMORY_KIB,
                cost.get(),
                ARGON2_PARALLELISM,
                Some(raw.len()),
            )
            .map_err(|_| "invalid Argon2id parameters".to_string())?;
            Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                .hash_password_into(passphrase.as_bytes(), salt, raw.as_mut())
                .map_err(|_| "Argon2id key derivation failed".to_string())?;
        }
    }
    Ok(raw)
}

/// Export an encrypted, self-contained, account-free backup envelope.
///
/// Rejects weak/short passphrases (`< 8` bytes), refuses payloads explicitly flagged as
/// containing private-browsing secrets (`"private_tabs"` / `"incognito_history"`), and
/// binds all header metadata (version, KDF, cost, salt, nonce, length) in GCM AAD.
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
    if params.kdf != KdfAlg::Argon2id {
        return Err("new backups must use Argon2id".to_string());
    }

    let rng = SystemRandom::new();
    let mut salt = [0u8; 32];
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut salt)
        .map_err(|_| "CSPRNG salt failure".to_string())?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "CSPRNG nonce failure".to_string())?;

    let derived = derive_backup_master(params.kdf, passphrase, &salt, iters)?;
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
    header[4..6].copy_from_slice(&CURRENT_BACKUP_FORMAT_VERSION.to_be_bytes());
    header[6] = ALG_AES_256_GCM;
    header[7] = params.kdf as u8;
    header[8..12].copy_from_slice(&params.cost.to_be_bytes());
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
    if version < min_version || version > CURRENT_BACKUP_FORMAT_VERSION {
        return Err(format!(
            "unsupported or downgraded backup version {version}"
        ));
    }
    let alg_id = h[6];
    if alg_id != ALG_AES_256_GCM {
        return Err("unsupported backup cipher suite".to_string());
    }
    let kdf_id = h[7];
    let kdf = KdfAlg::from_byte(kdf_id)?;
    let cost = u32::from_be_bytes([h[8], h[9], h[10], h[11]]);
    let params = BackupParams { kdf, cost };
    if (version == 1 && kdf != KdfAlg::Pbkdf2HmacSha512)
        || (version == CURRENT_BACKUP_FORMAT_VERSION && kdf != KdfAlg::Argon2id)
        || (version != 1 && version != CURRENT_BACKUP_FORMAT_VERSION)
        || params.validate().is_err()
    {
        return Err(format!(
            "rejected backup KDF profile or cost {cost} (compatibility/resource-exhaustion guard)"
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
        cost,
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
    let cost = NonZeroU32::new(hdr.cost).ok_or("invalid KDF cost")?;
    let kdf = KdfAlg::from_byte(hdr.kdf_id)?;
    let derived = derive_backup_master(kdf, passphrase, &hdr.salt, cost)?;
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

    fn make_legacy_pbkdf2_backup(passphrase: &str, payload: &[u8], iterations: u32) -> Vec<u8> {
        let rng = SystemRandom::new();
        let mut salt = [0u8; 32];
        let mut nonce_bytes = [0u8; 12];
        rng.fill(&mut salt).unwrap();
        rng.fill(&mut nonce_bytes).unwrap();
        let cost = NonZeroU32::new(iterations).unwrap();
        let derived =
            derive_backup_master(KdfAlg::Pbkdf2HmacSha512, passphrase, &salt, cost).unwrap();
        let mk = MasterKeyMaterial::from_raw_bytes(1, *derived);
        let dek = mk.derive_dek(KeyDomain::Backup).unwrap();
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, dek.as_slice()).unwrap());
        let ct_len = payload.len() + GCM_TAG_LEN;
        let mut header = [0u8; BACKUP_HEADER_LEN];
        header[0..4].copy_from_slice(BACKUP_MAGIC);
        header[4..6].copy_from_slice(&1u16.to_be_bytes());
        header[6] = ALG_AES_256_GCM;
        header[7] = KdfAlg::Pbkdf2HmacSha512 as u8;
        header[8..12].copy_from_slice(&iterations.to_be_bytes());
        header[12..44].copy_from_slice(&salt);
        header[44..56].copy_from_slice(&nonce_bytes);
        header[56..60].copy_from_slice(&(ct_len as u32).to_be_bytes());
        let mut body = Zeroizing::new(payload.to_vec());
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(&header),
            &mut *body,
        )
        .unwrap();
        let mut blob = header.to_vec();
        blob.extend_from_slice(&body);
        blob
    }

    #[test]
    fn argon2id_roundtrip_legacy_restore_dos_bounds_and_private_exclusion() {
        let fast = BackupParams {
            kdf: KdfAlg::Argon2id,
            cost: MIN_ARGON2_T_COST,
        };
        let payload = br#"{"bookmarks":["https://example.org"]}"#;
        // Short passphrase rejected.
        assert!(export_backup("short", payload, fast).is_err());
        // New backup creation cannot select the legacy KDF.
        assert!(
            export_backup(
                "correct-horse-battery",
                payload,
                BackupParams {
                    kdf: KdfAlg::Pbkdf2HmacSha512,
                    cost: MIN_PBKDF2_ITERS,
                }
            )
            .is_err()
        );
        // Private browsing or master key export rejected.
        assert!(export_backup("correct-horse-battery", br#"{"private_tabs":[]}"#, fast).is_err());
        assert!(export_backup("correct-horse-battery", br#"{"master_key":"abc"}"#, fast).is_err());
        // DoS cost is rejected before Argon2id allocates memory.
        assert!(
            export_backup(
                "correct-horse-battery",
                payload,
                BackupParams {
                    kdf: KdfAlg::Argon2id,
                    cost: 50_000_000,
                }
            )
            .is_err()
        );

        let blob = export_backup("correct-horse-battery", payload, fast).unwrap();
        assert!(blob.starts_with(BACKUP_MAGIC));
        let header = inspect_backup_header(&blob, CURRENT_BACKUP_FORMAT_VERSION).unwrap();
        assert_eq!(header.version, CURRENT_BACKUP_FORMAT_VERSION);
        assert_eq!(header.kdf_id, KdfAlg::Argon2id as u8);
        assert!(!String::from_utf8_lossy(&blob).contains("example.org"));

        let (hdr, pt) = verify_and_restore_backup("correct-horse-battery", &blob, 1).unwrap();
        assert_eq!(hdr.cost, MIN_ARGON2_T_COST);
        assert_eq!(pt.as_slice(), payload);

        // Existing v1 PBKDF2 backups remain restorable but cannot be newly exported.
        let legacy = make_legacy_pbkdf2_backup("correct-horse-battery", payload, MIN_PBKDF2_ITERS);
        let (legacy_header, legacy_pt) =
            verify_and_restore_backup("correct-horse-battery", &legacy, 1).unwrap();
        assert_eq!(legacy_header.version, 1);
        assert_eq!(legacy_header.kdf_id, KdfAlg::Pbkdf2HmacSha512 as u8);
        assert_eq!(legacy_pt.as_slice(), payload);

        // Wrong passphrase rejected.
        assert!(verify_and_restore_backup("wrong-horse-battery", &blob, 1).is_err());
        // Downgrade rejected.
        assert!(verify_and_restore_backup("correct-horse-battery", &blob, 3).is_err());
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

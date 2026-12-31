//! Cairn Shield — high-assurance security, cryptography, backup, post-quantum pairing,
//! local phishing/homograph protection, origin permission control, and download guard.
//!
//! Architecture rules:
//! - `#![forbid(unsafe_code)]` across the entire crate.
//! - Zero custom cryptographic primitives: all crypto delegates to `aws-lc-rs 1.20.0`
//!   (AES-256-GCM, HKDF-SHA-512, Argon2id, legacy PBKDF2-HMAC-SHA512, SHA-256,
//!   ML-KEM-768, ML-DSA-65,
//!   and OS `SystemRandom`), `zeroize 1.9.2`, and `subtle 2.6.1`.
//! - Honest hardware security reporting: pure-Rust `NativeActivity` without Java/JNI
//!   cannot access Android Keystore / StrongBox KeyMint directly; `SoftwareWrappedKeyStore`
//!   explicitly reports `SecurityLevel::FileBasedEncryptedSoftwareFallback`.

#![forbid(unsafe_code)]

pub mod backup;
pub mod crypto;
pub mod download_guard;
pub mod permissions;
pub mod phishing;
pub mod pq;

pub use backup::{
    ARGON2_MEMORY_KIB, BACKUP_MAGIC, BackupHeader, BackupParams, CURRENT_BACKUP_FORMAT_VERSION,
    DEFAULT_ARGON2_T_COST, DEFAULT_PBKDF2_ITERS, KdfAlg, MAX_ARGON2_T_COST, MAX_PBKDF2_ITERS,
    MIN_ARGON2_T_COST, MIN_PBKDF2_ITERS, export_backup, inspect_backup_header,
    verify_and_restore_backup,
};
pub use crypto::{
    CURRENT_FORMAT_VERSION, ENVELOPE_MAGIC, EncryptedStore, KeyDomain, KeyStoreProvider,
    MasterKeyMaterial, SecurityLevel, SoftwareWrappedKeyStore, decrypt_record, decrypt_stream,
    encrypt_record, encrypt_stream, read_encrypted_verified, write_atomic_bytes,
    write_encrypted_atomic,
};
pub use download_guard::{
    DownloadRisk, DownloadVerdict, dedup_filename, inspect_download, is_dangerous_extension,
    sniff_magic_kind, validate_archive_entry_path,
};
pub use permissions::{
    LeastPrivilegeAudit, PermissionDecision, PermissionStore, SitePermission,
    audit_android_manifest_xml, normalize_origin,
};
pub use phishing::{PhishingAssessment, PhishingFlag, inspect_phishing_risk};
pub use pq::{
    EstablishedPairing, PairingIdentity, PairingInitiation, PairingResponse, compute_sas_code,
};

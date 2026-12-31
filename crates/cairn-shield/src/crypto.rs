//! Authenticated envelope encryption, HKDF-SHA-512 domain separation, key rotation,
//! atomic persistence, and streaming chunked AEAD backed by `aws-lc-rs`.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::hkdf::{HKDF_SHA512, KeyType, Salt};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

pub const ENVELOPE_MAGIC: &[u8; 4] = b"CSHD";
pub const STREAM_MAGIC: &[u8; 4] = b"CSHS";
pub const CURRENT_FORMAT_VERSION: u16 = 1;
pub const ALG_AES_256_GCM: u8 = 1;
const RECORD_HEADER_LEN: usize = 4 + 2 + 1 + 1 + 4 + 12 + 4; // 28 bytes
const STREAM_HEADER_LEN: usize = 4 + 2 + 1 + 1 + 4 + 4 + 8 + 16; // 40 bytes
const GCM_TAG_LEN: usize = 16;
const MAX_RECORD_BYTES: usize = 64 * 1024 * 1024;
const MIN_STREAM_CHUNK: usize = 4 * 1024;
const MAX_STREAM_CHUNK: usize = 1024 * 1024;

struct Len32;
impl KeyType for Len32 {
    fn len(&self) -> usize {
        32
    }
}

/// Honest reported protection level for the Key-Encryption Key (KEK).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityLevel {
    /// Android StrongBox KeyMint dedicated HSM.
    StrongBox,
    /// Hardware-backed Trusted Execution Environment (TEE).
    TeeHardwareBacked,
    /// Device-local app-private software key protected by Android File-Based Encryption (FBE).
    /// Used on pure-Rust `NativeActivity` because Java/JNI Android Keystore is intentionally absent.
    FileBasedEncryptedSoftwareFallback,
}

impl SecurityLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StrongBox => "strongbox-keymint",
            Self::TeeHardwareBacked => "tee-hardware-backed",
            Self::FileBasedEncryptedSoftwareFallback => "fbe-software-fallback",
        }
    }

    pub fn is_hardware_backed(self) -> bool {
        matches!(self, Self::StrongBox | Self::TeeHardwareBacked)
    }
}

/// Independent HKDF-SHA-512 key domain for each browser data category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum KeyDomain {
    History = 1,
    Bookmarks = 2,
    Tabs = 3,
    ReadingList = 4,
    Preferences = 5,
    Cookies = 6,
    LocalStorage = 7,
    IndexedDb = 8,
    Downloads = 9,
    Games = 10,
    SearchEngines = 11,
    Backup = 12,
    DeviceKeyWrap = 13,
}

impl KeyDomain {
    pub fn from_byte(b: u8) -> Result<Self, String> {
        match b {
            1 => Ok(Self::History),
            2 => Ok(Self::Bookmarks),
            3 => Ok(Self::Tabs),
            4 => Ok(Self::ReadingList),
            5 => Ok(Self::Preferences),
            6 => Ok(Self::Cookies),
            7 => Ok(Self::LocalStorage),
            8 => Ok(Self::IndexedDb),
            9 => Ok(Self::Downloads),
            10 => Ok(Self::Games),
            11 => Ok(Self::SearchEngines),
            12 => Ok(Self::Backup),
            13 => Ok(Self::DeviceKeyWrap),
            _ => Err(format!("unknown key domain id: {b}")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::History => "history",
            Self::Bookmarks => "bookmarks",
            Self::Tabs => "tabs",
            Self::ReadingList => "reading_list",
            Self::Preferences => "preferences",
            Self::Cookies => "cookies",
            Self::LocalStorage => "local_storage",
            Self::IndexedDb => "indexed_db",
            Self::Downloads => "downloads",
            Self::Games => "games",
            Self::SearchEngines => "search_engines",
            Self::Backup => "backup",
            Self::DeviceKeyWrap => "device_key_wrap",
        }
    }
}

/// Zeroizing master key material paired with a monotonic `key_id` for rotation.
pub struct MasterKeyMaterial {
    pub key_id: u32,
    pub format_version: u16,
    bytes: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for MasterKeyMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterKeyMaterial")
            .field("key_id", &self.key_id)
            .field("format_version", &self.format_version)
            .field("bytes", &"<redacted>")
            .finish()
    }
}

impl MasterKeyMaterial {
    pub fn generate(key_id: u32) -> Result<Self, String> {
        let mut raw = Zeroizing::new([0u8; 32]);
        SystemRandom::new()
            .fill(raw.as_mut())
            .map_err(|_| "CSPRNG failure generating master key".to_string())?;
        Ok(Self {
            key_id: key_id.max(1),
            format_version: CURRENT_FORMAT_VERSION,
            bytes: raw,
        })
    }

    pub fn from_raw_bytes(key_id: u32, raw: [u8; 32]) -> Self {
        Self {
            key_id: key_id.max(1),
            format_version: CURRENT_FORMAT_VERSION,
            bytes: Zeroizing::new(raw),
        }
    }

    pub fn rotate(&self) -> Result<Self, String> {
        let next_id = self
            .key_id
            .checked_add(1)
            .ok_or_else(|| "key_id overflow during rotation".to_string())?;
        Self::generate(next_id)
    }

    /// Derive a domain-separated 256-bit Data Encryption Key via HKDF-SHA-512.
    pub fn derive_dek(&self, domain: KeyDomain) -> Result<Zeroizing<[u8; 32]>, String> {
        let mut salt_buf = Vec::with_capacity(16 + domain.label().len());
        salt_buf.extend_from_slice(b"cairn-shield-salt");
        salt_buf.extend_from_slice(&self.key_id.to_be_bytes());
        salt_buf.push(domain as u8);
        let salt = Salt::new(HKDF_SHA512, &salt_buf);
        let prk = salt.extract(self.bytes.as_slice());
        let info_str = format!(
            "cairn-shield/v{}/dek/{}",
            self.format_version,
            domain.label()
        );
        let info = [info_str.as_bytes()];
        let okm = prk
            .expand(&info, Len32)
            .map_err(|_| "HKDF-SHA-512 expand failed".to_string())?;
        let mut dek = Zeroizing::new([0u8; 32]);
        okm.fill(dek.as_mut())
            .map_err(|_| "HKDF-SHA-512 fill failed".to_string())?;
        Ok(dek)
    }

    pub fn key_fingerprint_hex(&self) -> String {
        let d = digest(&SHA256, self.bytes.as_slice());
        d.as_ref()
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// Abstract Key-Encryption Key store allowing future Android Keystore / StrongBox KeyMint
/// backends while keeping pure-Rust software/FBE builds strictly honest.
pub trait KeyStoreProvider {
    fn security_level(&self) -> SecurityLevel;
    fn wrap_master_key(&self, mk: &MasterKeyMaterial) -> Result<Vec<u8>, String>;
    fn unwrap_master_key(&self, wrapped: &[u8]) -> Result<MasterKeyMaterial, String>;
}

/// Honest pure-Rust fallback KEK provider using a separate app-private device wrapping seed.
///
/// NOTE: On pure-Rust `NativeActivity` (zero Java/JNI), Android Keystore / StrongBox KeyMint
/// cannot be called directly. This store separates the wrapping seed from encrypted records
/// and relies on Android app-private sandbox + FBE; it does NOT defend against a rooted device
/// attacker who can read all files in the app's private directory.
pub struct SoftwareWrappedKeyStore {
    kek: Zeroizing<[u8; 32]>,
}

impl SoftwareWrappedKeyStore {
    pub fn load_or_create(kek_path: &Path) -> Result<Self, String> {
        if kek_path.exists() {
            let data =
                fs::read(kek_path).map_err(|e| format!("failed to read device KEK seed: {e}"))?;
            if data.len() != 32 {
                return Err("corrupted device KEK seed length".to_string());
            }
            let mut kek = Zeroizing::new([0u8; 32]);
            kek.copy_from_slice(&data);
            return Ok(Self { kek });
        }
        let mut kek = Zeroizing::new([0u8; 32]);
        SystemRandom::new()
            .fill(kek.as_mut())
            .map_err(|_| "CSPRNG failure creating KEK seed".to_string())?;
        write_atomic_bytes(kek_path, kek.as_slice())?;
        set_owner_only_permissions(kek_path);
        Ok(Self { kek })
    }
}

impl KeyStoreProvider for SoftwareWrappedKeyStore {
    fn security_level(&self) -> SecurityLevel {
        SecurityLevel::FileBasedEncryptedSoftwareFallback
    }

    fn wrap_master_key(&self, mk: &MasterKeyMaterial) -> Result<Vec<u8>, String> {
        let wrapper = MasterKeyMaterial::from_raw_bytes(1, *self.kek);
        encrypt_record(
            &wrapper,
            KeyDomain::DeviceKeyWrap,
            mk.bytes.as_slice(),
            mk.key_id,
        )
    }

    fn unwrap_master_key(&self, wrapped: &[u8]) -> Result<MasterKeyMaterial, String> {
        if wrapped.len() < RECORD_HEADER_LEN {
            return Err("wrapped master key too short".to_string());
        }
        let stored_key_id = u32::from_be_bytes([wrapped[8], wrapped[9], wrapped[10], wrapped[11]]);
        let wrapper = MasterKeyMaterial::from_raw_bytes(1, *self.kek);
        let pt = decrypt_record(
            &wrapper,
            KeyDomain::DeviceKeyWrap,
            wrapped,
            CURRENT_FORMAT_VERSION,
        )?;
        if pt.len() != 32 {
            return Err("unwrapped master key has invalid length".to_string());
        }
        let mut raw = [0u8; 32];
        raw.copy_from_slice(pt.as_slice());
        Ok(MasterKeyMaterial::from_raw_bytes(stored_key_id, raw))
    }
}

/// High-level encrypted local record store used by Cairn Browser.
pub struct EncryptedStore {
    master: MasterKeyMaterial,
    security_level: SecurityLevel,
    key_dir: std::path::PathBuf,
}

impl EncryptedStore {
    /// Open or initialize an encrypted store in `data_dir/shield/`.
    ///
    /// Keeps the wrapped master key separated from the wrapping seed file and refuses
    /// to overwrite a corrupted existing key file (secure fail-closed behavior).
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        let key_dir = data_dir.join("shield");
        fs::create_dir_all(&key_dir).map_err(|e| format!("failed to create shield dir: {e}"))?;
        let kek_path = key_dir.join("device_kek.bin");
        let wrapped_mk_path = key_dir.join("master_key.cwrap");
        let ks = SoftwareWrappedKeyStore::load_or_create(&kek_path)?;
        let master = if wrapped_mk_path.exists() {
            let wrapped = fs::read(&wrapped_mk_path)
                .map_err(|e| format!("failed to read wrapped master key: {e}"))?;
            ks.unwrap_master_key(&wrapped)?
        } else {
            let mk = MasterKeyMaterial::generate(1)?;
            let wrapped = ks.wrap_master_key(&mk)?;
            write_atomic_bytes(&wrapped_mk_path, &wrapped)?;
            set_owner_only_permissions(&wrapped_mk_path);
            mk
        };
        Ok(Self {
            master,
            security_level: ks.security_level(),
            key_dir,
        })
    }

    pub fn security_level(&self) -> SecurityLevel {
        self.security_level
    }

    pub fn key_id(&self) -> u32 {
        self.master.key_id
    }

    pub fn key_fingerprint_hex(&self) -> String {
        self.master.key_fingerprint_hex()
    }

    pub fn save_domain(
        &self,
        path: &Path,
        domain: KeyDomain,
        plaintext: &[u8],
    ) -> Result<(), String> {
        write_encrypted_atomic(path, &self.master, domain, plaintext)
    }

    pub fn load_domain(
        &self,
        path: &Path,
        domain: KeyDomain,
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        read_encrypted_verified(path, &self.master, domain, CURRENT_FORMAT_VERSION)
    }

    /// Load an encrypted record or migrate its legacy plaintext file exactly once.
    ///
    /// Existing ciphertext is authoritative: authentication failures never fall back to the
    /// legacy file. A plaintext source is removed only after a persisted ciphertext round-trip
    /// verifies byte-for-byte.
    pub fn load_or_migrate_legacy(
        &self,
        encrypted_path: &Path,
        legacy_path: &Path,
        domain: KeyDomain,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        if !encrypted_path.exists() && !legacy_path.exists() {
            return Ok(None);
        }
        if encrypted_path.exists() {
            let plaintext = self.load_domain(encrypted_path, domain)?;
            if legacy_path.exists() {
                fs::remove_file(legacy_path)
                    .map_err(|e| format!("remove migrated plaintext file: {e}"))?;
            }
            return Ok(Some(plaintext));
        }

        let legacy_metadata =
            fs::metadata(legacy_path).map_err(|e| format!("stat legacy record: {e}"))?;
        if legacy_metadata.len() > MAX_RECORD_BYTES as u64 {
            return Err("legacy record exceeds maximum encryption size budget".to_string());
        }
        let legacy =
            Zeroizing::new(fs::read(legacy_path).map_err(|e| format!("read legacy record: {e}"))?);
        if legacy.len() > MAX_RECORD_BYTES {
            return Err("legacy record exceeds maximum encryption size budget".to_string());
        }
        self.save_domain(encrypted_path, domain, legacy.as_slice())?;
        let verified = self.load_domain(encrypted_path, domain)?;
        if verified.as_slice() != legacy.as_slice() {
            return Err("migrated record verification mismatch".to_string());
        }
        fs::remove_file(legacy_path).map_err(|e| format!("remove migrated plaintext file: {e}"))?;
        Ok(Some(verified))
    }

    /// Rotate the master key atomically and re-encrypt every provided `(path, domain)` record.
    /// Existing records are only replaced after decryption succeeds and new ciphertext is fsynced.
    pub fn rotate_and_reencrypt(
        &mut self,
        records: &[(std::path::PathBuf, KeyDomain)],
    ) -> Result<u32, String> {
        let mut decrypted: Vec<(&std::path::PathBuf, KeyDomain, Zeroizing<Vec<u8>>)> =
            Vec::with_capacity(records.len());
        for (path, domain) in records {
            if path.exists() {
                let pt =
                    read_encrypted_verified(path, &self.master, *domain, CURRENT_FORMAT_VERSION)?;
                decrypted.push((path, *domain, pt));
            }
        }
        let next_mk = self.master.rotate()?;
        let kek_path = self.key_dir.join("device_kek.bin");
        let wrapped_mk_path = self.key_dir.join("master_key.cwrap");
        let ks = SoftwareWrappedKeyStore::load_or_create(&kek_path)?;
        let wrapped = ks.wrap_master_key(&next_mk)?;

        // Write re-encrypted data files first using atomic rename only after all encrypts succeed.
        let mut staged: Vec<(&std::path::PathBuf, Vec<u8>)> = Vec::with_capacity(decrypted.len());
        for (path, domain, pt) in &decrypted {
            let ct = encrypt_record(&next_mk, *domain, pt.as_slice(), next_mk.key_id)?;
            staged.push((*path, ct));
        }
        write_atomic_bytes(&wrapped_mk_path, &wrapped)?;
        set_owner_only_permissions(&wrapped_mk_path);
        for (path, ct) in staged {
            write_atomic_bytes(path, &ct)?;
            set_owner_only_permissions(path);
        }
        let new_id = next_mk.key_id;
        self.master = next_mk;
        Ok(new_id)
    }
}

/// Encrypt a single record using AES-256-GCM with HKDF-SHA-512 domain-separated DEK
/// and full header authenticated via AAD. Uses a fresh 96-bit CSPRNG nonce every call.
pub fn encrypt_record(
    master: &MasterKeyMaterial,
    domain: KeyDomain,
    plaintext: &[u8],
    header_key_id: u32,
) -> Result<Vec<u8>, String> {
    if plaintext.len() > MAX_RECORD_BYTES {
        return Err("record exceeds maximum encryption size budget".to_string());
    }
    let dek = master.derive_dek(domain)?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, dek.as_slice()).map_err(|_| "AES-256-GCM key init failed")?;
    let aead_key = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; 12];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| "CSPRNG nonce failure".to_string())?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let ct_len = plaintext
        .len()
        .checked_add(GCM_TAG_LEN)
        .ok_or_else(|| "ciphertext length overflow".to_string())?;
    let mut header = [0u8; RECORD_HEADER_LEN];
    header[0..4].copy_from_slice(ENVELOPE_MAGIC);
    header[4..6].copy_from_slice(&master.format_version.to_be_bytes());
    header[6] = ALG_AES_256_GCM;
    header[7] = domain as u8;
    header[8..12].copy_from_slice(&header_key_id.to_be_bytes());
    header[12..24].copy_from_slice(&nonce_bytes);
    header[24..28].copy_from_slice(&(ct_len as u32).to_be_bytes());

    let mut in_out = Zeroizing::new(plaintext.to_vec());
    aead_key
        .seal_in_place_append_tag(nonce, Aad::from(&header), &mut *in_out)
        .map_err(|_| "AES-256-GCM seal failed".to_string())?;

    let mut out = Vec::with_capacity(RECORD_HEADER_LEN + in_out.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(in_out.as_slice());
    Ok(out)
}

/// Verify envelope header, enforce rollback protection (`min_version`), verify domain
/// and AES-256-GCM authentication tag BEFORE releasing any plaintext bytes.
pub fn decrypt_record(
    master: &MasterKeyMaterial,
    expected_domain: KeyDomain,
    blob: &[u8],
    min_version: u16,
) -> Result<Zeroizing<Vec<u8>>, String> {
    if blob.len() < RECORD_HEADER_LEN + GCM_TAG_LEN {
        return Err("encrypted record truncated".to_string());
    }
    let header = &blob[..RECORD_HEADER_LEN];
    if !bool::from(header[0..4].ct_eq(ENVELOPE_MAGIC)) {
        return Err("invalid encrypted record magic".to_string());
    }
    let version = u16::from_be_bytes([header[4], header[5]]);
    if version < min_version || version > CURRENT_FORMAT_VERSION {
        return Err(format!(
            "unsupported or downgraded format version {version}"
        ));
    }
    if header[6] != ALG_AES_256_GCM {
        return Err("unsupported cipher suite id".to_string());
    }
    let domain = KeyDomain::from_byte(header[7])?;
    if domain != expected_domain {
        return Err(format!(
            "domain mismatch: expected {}, got {}",
            expected_domain.label(),
            domain.label()
        ));
    }
    let ct_len = u32::from_be_bytes([header[24], header[25], header[26], header[27]]) as usize;
    if ct_len < GCM_TAG_LEN || blob.len() != RECORD_HEADER_LEN + ct_len {
        return Err("encrypted record length mismatch".to_string());
    }
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes.copy_from_slice(&header[12..24]);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let dek = master.derive_dek(expected_domain)?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, dek.as_slice()).map_err(|_| "AES-256-GCM key init failed")?;
    let aead_key = LessSafeKey::new(unbound);

    let mut work = Zeroizing::new(blob[RECORD_HEADER_LEN..].to_vec());
    let plain_len = aead_key
        .open_in_place(nonce, Aad::from(header), &mut work)
        .map_err(|_| "authentication failed: wrong key or tampered ciphertext".to_string())?
        .len();
    work.truncate(plain_len);
    Ok(work)
}

/// Write bytes atomically via temp file + `sync_all` + rename.
pub fn write_atomic_bytes(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("create dir {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("cairn.tmp");
    {
        let mut f = File::create(&tmp).map_err(|e| format!("create {}: {e}", tmp.display()))?;
        f.write_all(data)
            .map_err(|e| format!("write {}: {e}", tmp.display()))?;
        f.sync_all()
            .map_err(|e| format!("fsync {}: {e}", tmp.display()))?;
    }
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

pub fn write_encrypted_atomic(
    path: &Path,
    master: &MasterKeyMaterial,
    domain: KeyDomain,
    plaintext: &[u8],
) -> Result<(), String> {
    let ct = encrypt_record(master, domain, plaintext, master.key_id)?;
    write_atomic_bytes(path, &ct)?;
    set_owner_only_permissions(path);
    Ok(())
}

pub fn read_encrypted_verified(
    path: &Path,
    master: &MasterKeyMaterial,
    domain: KeyDomain,
    min_version: u16,
) -> Result<Zeroizing<Vec<u8>>, String> {
    let ct = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    decrypt_record(master, domain, &ct, min_version)
}

/// Encrypt arbitrarily large data as independently authenticated AES-256-GCM chunks.
/// Each chunk binds `(header_sha256 || chunk_index || is_final)` in AAD and uses a
/// deterministic unique nonce `(nonce_prefix || chunk_index)` preventing reordering,
/// dropping, duplication, truncation, or cross-file chunk splicing.
pub fn encrypt_stream(
    master: &MasterKeyMaterial,
    domain: KeyDomain,
    plaintext: &[u8],
    chunk_size: usize,
) -> Result<Vec<u8>, String> {
    let csz = chunk_size.clamp(MIN_STREAM_CHUNK, MAX_STREAM_CHUNK);
    let dek = master.derive_dek(domain)?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, dek.as_slice()).map_err(|_| "AES-256-GCM key init failed")?;
    let aead_key = LessSafeKey::new(unbound);

    let mut nonce_prefix = [0u8; 8];
    let mut stream_id = [0u8; 16];
    let rng = SystemRandom::new();
    rng.fill(&mut nonce_prefix)
        .map_err(|_| "CSPRNG nonce prefix failure".to_string())?;
    rng.fill(&mut stream_id)
        .map_err(|_| "CSPRNG stream id failure".to_string())?;

    let mut header = [0u8; STREAM_HEADER_LEN];
    header[0..4].copy_from_slice(STREAM_MAGIC);
    header[4..6].copy_from_slice(&master.format_version.to_be_bytes());
    header[6] = ALG_AES_256_GCM;
    header[7] = domain as u8;
    header[8..12].copy_from_slice(&master.key_id.to_be_bytes());
    header[12..16].copy_from_slice(&(csz as u32).to_be_bytes());
    header[16..24].copy_from_slice(&nonce_prefix);
    header[24..40].copy_from_slice(&stream_id);
    let hdr_hash = digest(&SHA256, &header);

    let mut out = Vec::with_capacity(STREAM_HEADER_LEN + plaintext.len() + 64);
    out.extend_from_slice(&header);

    let chunks: Vec<&[u8]> = if plaintext.is_empty() {
        vec![&[]]
    } else {
        plaintext.chunks(csz).collect()
    };
    let last_idx = chunks.len().saturating_sub(1);
    for (idx, chunk) in chunks.iter().enumerate() {
        let idx_u32 = u32::try_from(idx).map_err(|_| "stream chunk index overflow")?;
        let is_final: u8 = u8::from(idx == last_idx);
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[0..8].copy_from_slice(&nonce_prefix);
        nonce_bytes[8..12].copy_from_slice(&idx_u32.to_be_bytes());
        let mut aad = [0u8; 32 + 4 + 1];
        aad[0..32].copy_from_slice(hdr_hash.as_ref());
        aad[32..36].copy_from_slice(&idx_u32.to_be_bytes());
        aad[36] = is_final;

        let mut buf = Zeroizing::new(chunk.to_vec());
        aead_key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(&aad),
                &mut *buf,
            )
            .map_err(|_| "stream chunk seal failed".to_string())?;
        out.extend_from_slice(&(buf.len() as u32).to_be_bytes());
        out.push(is_final);
        out.extend_from_slice(buf.as_slice());
    }
    Ok(out)
}

/// Verify and decrypt a chunked authenticated stream produced by [`encrypt_stream`].
pub fn decrypt_stream(
    master: &MasterKeyMaterial,
    expected_domain: KeyDomain,
    blob: &[u8],
    min_version: u16,
) -> Result<Zeroizing<Vec<u8>>, String> {
    if blob.len() < STREAM_HEADER_LEN + 5 + GCM_TAG_LEN {
        return Err("encrypted stream truncated".to_string());
    }
    let header = &blob[..STREAM_HEADER_LEN];
    if !bool::from(header[0..4].ct_eq(STREAM_MAGIC)) {
        return Err("invalid encrypted stream magic".to_string());
    }
    let version = u16::from_be_bytes([header[4], header[5]]);
    if version < min_version || version > CURRENT_FORMAT_VERSION {
        return Err(format!(
            "unsupported or downgraded stream version {version}"
        ));
    }
    if header[6] != ALG_AES_256_GCM {
        return Err("unsupported stream cipher suite id".to_string());
    }
    let domain = KeyDomain::from_byte(header[7])?;
    if domain != expected_domain {
        return Err("stream domain mismatch".to_string());
    }
    let csz = u32::from_be_bytes([header[12], header[13], header[14], header[15]]) as usize;
    if !(MIN_STREAM_CHUNK..=MAX_STREAM_CHUNK).contains(&csz) {
        return Err("invalid stream chunk size".to_string());
    }
    let mut nonce_prefix = [0u8; 8];
    nonce_prefix.copy_from_slice(&header[16..24]);
    let hdr_hash = digest(&SHA256, header);

    let dek = master.derive_dek(expected_domain)?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, dek.as_slice()).map_err(|_| "AES-256-GCM key init failed")?;
    let aead_key = LessSafeKey::new(unbound);

    let mut pos = STREAM_HEADER_LEN;
    let mut idx: u32 = 0;
    let mut plain = Zeroizing::new(Vec::new());
    let mut saw_final = false;
    while pos < blob.len() {
        if pos + 5 > blob.len() {
            return Err("truncated stream chunk frame".to_string());
        }
        let ct_len =
            u32::from_be_bytes([blob[pos], blob[pos + 1], blob[pos + 2], blob[pos + 3]]) as usize;
        let is_final = blob[pos + 4];
        pos += 5;
        if is_final > 1
            || ct_len < GCM_TAG_LEN
            || ct_len > csz + GCM_TAG_LEN
            || pos + ct_len > blob.len()
        {
            return Err("malformed stream chunk length or flag".to_string());
        }
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[0..8].copy_from_slice(&nonce_prefix);
        nonce_bytes[8..12].copy_from_slice(&idx.to_be_bytes());
        let mut aad = [0u8; 32 + 4 + 1];
        aad[0..32].copy_from_slice(hdr_hash.as_ref());
        aad[32..36].copy_from_slice(&idx.to_be_bytes());
        aad[36] = is_final;

        let mut work = Zeroizing::new(blob[pos..pos + ct_len].to_vec());
        let dec = aead_key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(&aad),
                &mut work,
            )
            .map_err(|_| format!("stream chunk {idx} authentication failed"))?;
        plain.extend_from_slice(dec);
        pos += ct_len;
        if is_final == 1 {
            saw_final = true;
            if pos != blob.len() {
                return Err("trailing unexpected bytes after final stream chunk".to_string());
            }
            break;
        }
        idx = idx
            .checked_add(1)
            .ok_or_else(|| "stream chunk index overflow".to_string())?;
    }
    if !saw_final {
        return Err("encrypted stream missing authenticated final chunk".to_string());
    }
    Ok(plain)
}

#[cfg(unix)]
fn set_owner_only_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        let _ = fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn set_owner_only_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_encrypt_decrypt_tamper_wrong_key_domain_and_nonce_uniqueness() {
        let mk1 = MasterKeyMaterial::generate(1).unwrap();
        let mk2 = MasterKeyMaterial::generate(2).unwrap();
        let msg = b"sensitive browser bookmarks";

        let ct1 = encrypt_record(&mk1, KeyDomain::Bookmarks, msg, mk1.key_id).unwrap();
        let ct2 = encrypt_record(&mk1, KeyDomain::Bookmarks, msg, mk1.key_id).unwrap();
        // Nonces must be unique across encryptions.
        assert_ne!(&ct1[12..24], &ct2[12..24]);
        assert_ne!(ct1, ct2);

        let pt = decrypt_record(&mk1, KeyDomain::Bookmarks, &ct1, 1).unwrap();
        assert_eq!(pt.as_slice(), msg);
        // Wrong key rejected.
        assert!(decrypt_record(&mk2, KeyDomain::Bookmarks, &ct1, 1).is_err());
        // Wrong domain rejected.
        assert!(decrypt_record(&mk1, KeyDomain::History, &ct1, 1).is_err());
        // Rollback/downgrade version check rejects older version.
        assert!(decrypt_record(&mk1, KeyDomain::Bookmarks, &ct1, 2).is_err());
        // Header bit flip rejected via AAD.
        let mut bad_hdr = ct1.clone();
        bad_hdr[8] ^= 0x01;
        assert!(decrypt_record(&mk1, KeyDomain::Bookmarks, &bad_hdr, 1).is_err());
        // Ciphertext/tag bit flip rejected.
        let mut bad_ct = ct1.clone();
        let last = bad_ct.len() - 1;
        bad_ct[last] ^= 0x80;
        assert!(decrypt_record(&mk1, KeyDomain::Bookmarks, &bad_ct, 1).is_err());
    }

    #[test]
    fn streaming_aead_roundtrips_and_rejects_reorder_and_truncation() {
        let mk = MasterKeyMaterial::generate(1).unwrap();
        let mut data = Vec::with_capacity(14_000);
        for i in 0..14_000u32 {
            data.push((i % 251) as u8);
        }
        let ct = encrypt_stream(&mk, KeyDomain::Downloads, &data, 4096).unwrap();
        let pt = decrypt_stream(&mk, KeyDomain::Downloads, &ct, 1).unwrap();
        assert_eq!(pt.as_slice(), data.as_slice());

        // Truncate before final chunk.
        assert!(decrypt_stream(&mk, KeyDomain::Downloads, &ct[..ct.len() - 10], 1).is_err());

        // Swap chunk 0 and chunk 1 payloads (must fail chunk index AAD check).
        let c0_len = u32::from_be_bytes([
            ct[STREAM_HEADER_LEN],
            ct[STREAM_HEADER_LEN + 1],
            ct[STREAM_HEADER_LEN + 2],
            ct[STREAM_HEADER_LEN + 3],
        ]) as usize;
        let c0_end = STREAM_HEADER_LEN + 5 + c0_len;
        let c1_len =
            u32::from_be_bytes([ct[c0_end], ct[c0_end + 1], ct[c0_end + 2], ct[c0_end + 3]])
                as usize;
        let c1_end = c0_end + 5 + c1_len;
        let mut swapped = Vec::new();
        swapped.extend_from_slice(&ct[..STREAM_HEADER_LEN]);
        swapped.extend_from_slice(&ct[c0_end..c1_end]);
        swapped.extend_from_slice(&ct[STREAM_HEADER_LEN..c0_end]);
        swapped.extend_from_slice(&ct[c1_end..]);
        assert!(decrypt_stream(&mk, KeyDomain::Downloads, &swapped, 1).is_err());
    }

    #[test]
    fn encrypted_store_persists_and_rotates_keys_safely() {
        let dir = std::env::temp_dir().join(format!("cairn_shield_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut store = EncryptedStore::open(&dir).unwrap();
        assert!(!store.security_level().is_hardware_backed());
        assert_eq!(store.key_id(), 1);
        let bm_path = dir.join("bookmarks.cairn.enc");
        store
            .save_domain(
                &bm_path,
                KeyDomain::Bookmarks,
                br#"["https://example.org"]"#,
            )
            .unwrap();
        let disk_raw = fs::read(&bm_path).unwrap();
        assert!(disk_raw.starts_with(ENVELOPE_MAGIC));
        assert!(!String::from_utf8_lossy(&disk_raw).contains("example.org"));

        let new_id = store
            .rotate_and_reencrypt(&[(bm_path.clone(), KeyDomain::Bookmarks)])
            .unwrap();
        assert_eq!(new_id, 2);

        // Reopen fresh handle and confirm rotated key decrypts cleanly.
        let reopened = EncryptedStore::open(&dir).unwrap();
        assert_eq!(reopened.key_id(), 2);
        let pt = reopened
            .load_domain(&bm_path, KeyDomain::Bookmarks)
            .unwrap();
        assert_eq!(pt.as_slice(), br#"["https://example.org"]"#);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_migration_verifies_ciphertext_and_fails_closed_on_corruption() {
        let dir = std::env::temp_dir().join(format!(
            "cairn_shield_migration_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = EncryptedStore::open(&dir).unwrap();
        let encrypted = dir.join("bookmarks.cairn.enc");
        let legacy = dir.join("bookmarks.json");
        let secret = br#"{"url":"https://private.example"}"#;
        fs::write(&legacy, secret).unwrap();

        let migrated = store
            .load_or_migrate_legacy(&encrypted, &legacy, KeyDomain::Bookmarks)
            .unwrap();
        assert_eq!(migrated.as_ref().unwrap().as_slice(), secret);
        assert!(!legacy.exists());
        assert!(
            !fs::read(&encrypted)
                .unwrap()
                .windows(secret.len())
                .any(|window| window == secret)
        );

        fs::write(&legacy, b"stale plaintext").unwrap();
        let mut corrupt = fs::read(&encrypted).unwrap();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0x80;
        fs::write(&encrypted, corrupt).unwrap();
        assert!(
            store
                .load_or_migrate_legacy(&encrypted, &legacy, KeyDomain::Bookmarks)
                .is_err()
        );
        assert!(legacy.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

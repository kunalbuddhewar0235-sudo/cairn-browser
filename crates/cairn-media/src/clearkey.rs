//! Pure-Rust W3C Encrypted Media Extensions (EME) `org.w3.clearkey` foundation
//! using AES-128-CTR (CENC) via RustCrypto `aes` + `ctr` (MIT OR Apache-2.0, zero C).
//!
//! Honest DRM boundary: proprietary commercial CDMs (`com.widevine.alpha`,
//! `com.microsoft.playready`, `com.apple.fps`) require vendor licenses and platform
//! trusted execution environments; they are explicitly rejected as unsupported.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use aes::Aes128;
use ctr::Ctr128BE;
use ctr::cipher::{KeyIvInit, StreamCipher};

type Aes128Ctr = Ctr128BE<Aes128>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySystemStatus {
    /// Open W3C ClearKey AES-128-CTR (`org.w3.clearkey`) supported in pure Rust.
    SupportedClearKey,
    /// Proprietary commercial DRM requires licensed CDM and cannot be implemented here.
    UnsupportedProprietaryDrm,
    Unknown,
}

/// Honest W3C EME `requestMediaKeySystemAccess` capability check.
pub fn query_key_system(key_system: &str) -> KeySystemStatus {
    let low = key_system.trim().to_ascii_lowercase();
    if low == "org.w3.clearkey" {
        return KeySystemStatus::SupportedClearKey;
    }
    if low.contains("widevine")
        || low.contains("playready")
        || low.contains("fairplay")
        || low.contains("com.apple.fps")
    {
        return KeySystemStatus::UnsupportedProprietaryDrm;
    }
    KeySystemStatus::Unknown
}

/// In-memory `org.w3.clearkey` session storing 16-byte key-ID → 16-byte AES-128 keys.
#[derive(Debug, Default, Clone)]
pub struct ClearKeySession {
    keys: HashMap<[u8; 16], [u8; 16]>,
}

impl ClearKeySession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_key(&mut self, kid: [u8; 16], key: [u8; 16]) {
        self.keys.insert(kid, key);
    }

    pub fn key_count(&self) -> usize {
        self.keys.len()
    }

    /// Decrypt CENC AES-128-CTR payload in place for a registered `kid`.
    pub fn decrypt_cenc_aes128_ctr(
        &self,
        kid: &[u8; 16],
        iv16: &[u8; 16],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, String> {
        let key = self
            .keys
            .get(kid)
            .ok_or_else(|| "ClearKey session missing requested key ID".to_string())?;
        let mut buf = ciphertext.to_vec();
        let mut cipher = Aes128Ctr::new(key.into(), iv16.into());
        cipher.apply_keystream(&mut buf);
        Ok(buf)
    }

    pub fn close(&mut self) {
        self.keys.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearkey_aes128_ctr_matches_nist_vector_and_rejects_proprietary_drm() {
        assert_eq!(
            query_key_system("org.w3.clearkey"),
            KeySystemStatus::SupportedClearKey
        );
        assert_eq!(
            query_key_system("com.widevine.alpha"),
            KeySystemStatus::UnsupportedProprietaryDrm
        );
        assert_eq!(
            query_key_system("com.microsoft.playready"),
            KeySystemStatus::UnsupportedProprietaryDrm
        );
        assert_eq!(
            query_key_system("com.apple.fps.1_0"),
            KeySystemStatus::UnsupportedProprietaryDrm
        );

        // NIST SP 800-38A F.5.1 CTR-AES128 single-block vector
        let key: [u8; 16] = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf,
            0x4f, 0x3c,
        ];
        let iv: [u8; 16] = [
            0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xfb, 0xfc, 0xfd,
            0xfe, 0xff,
        ];
        let pt: [u8; 16] = [
            0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93,
            0x17, 0x2a,
        ];
        let ct: [u8; 16] = [
            0x87, 0x4d, 0x61, 0x91, 0xb6, 0x20, 0xe3, 0x26, 0x1b, 0xef, 0x68, 0x64, 0x99, 0x0d,
            0xb6, 0xce,
        ];
        let kid = [1u8; 16];
        let mut sess = ClearKeySession::new();
        sess.add_key(kid, key);
        let dec = sess.decrypt_cenc_aes128_ctr(&kid, &iv, &ct).unwrap();
        assert_eq!(dec.as_slice(), &pt);
        assert!(sess.decrypt_cenc_aes128_ctr(&[9u8; 16], &iv, &ct).is_err());
    }
}

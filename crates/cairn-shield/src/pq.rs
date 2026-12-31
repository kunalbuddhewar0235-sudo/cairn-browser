//! Post-quantum authenticated device pairing using NIST FIPS 203 (`ML-KEM-768`) and
//! NIST FIPS 204 (`ML-DSA-65`) via `aws-lc-rs`.
//!
//! Security boundary note:
//! - A KEM alone establishes a shared secret without authenticating the peer.
//! - Therefore pairing binds the ephemeral `ML-KEM-768` encapsulation key, ciphertext,
//!   and both peers' fresh nonces inside a transcript signed by the responder's `ML-DSA-65`
//!   identity key and verified by the initiator against the responder's pinned/QR public key.
//! - Both sides compute an identical 6-digit Short Authentication String (SAS) for human
//!   out-of-band confirmation against MITM substitution.
//! - This module is strictly for optional account-free device pairing/transfer; it does NOT
//!   encrypt the local browser database and does NOT replace standard TLS 1.3 for websites.

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::hkdf::{HKDF_SHA512, KeyType, Salt};
use aws_lc_rs::kem::{Ciphertext, DecapsulationKey, EncapsulationKey, ML_KEM_768};
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use aws_lc_rs::signature::{
    KeyPair, ML_DSA_65, ML_DSA_65_SIGNING, PqdsaKeyPair, UnparsedPublicKey,
};
use zeroize::Zeroizing;

const PAIRING_CONTEXT: &[u8] = b"cairn-shield/pq-pairing/v1/ml-kem-768+ml-dsa-65";

struct Len32;
impl KeyType for Len32 {
    fn len(&self) -> usize {
        32
    }
}

/// Long-term or QR-pairing `ML-DSA-65` identity keypair owned by a device.
pub struct PairingIdentity {
    keypair: PqdsaKeyPair,
    public_der: Vec<u8>,
}

impl PairingIdentity {
    pub fn generate() -> Result<Self, String> {
        let kp = PqdsaKeyPair::generate(&ML_DSA_65_SIGNING)
            .map_err(|_| "ML-DSA-65 key generation failed".to_string())?;
        let der = kp
            .public_key()
            .as_der()
            .map_err(|_| "ML-DSA-65 public DER export failed".to_string())?;
        Ok(Self {
            public_der: der.as_ref().to_vec(),
            keypair: kp,
        })
    }

    pub fn public_key_der(&self) -> &[u8] {
        &self.public_der
    }

    pub fn fingerprint_hex(&self) -> String {
        let d = digest(&SHA256, &self.public_der);
        d.as_ref()
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// Initiator state holding the ephemeral `ML-KEM-768` decapsulation key and fresh nonce.
pub struct PairingInitiation {
    dk: DecapsulationKey,
    pub encapsulation_key_bytes: Vec<u8>,
    pub initiator_nonce: [u8; 32],
}

/// Responder authenticated reply bound to the exact pairing transcript.
#[derive(Debug, Clone)]
pub struct PairingResponse {
    pub responder_nonce: [u8; 32],
    pub kem_ciphertext: Vec<u8>,
    pub signature: Vec<u8>,
    pub responder_pubkey_der: Vec<u8>,
}

/// Established post-quantum session key + out-of-band 6-digit SAS verification code.
pub struct EstablishedPairing {
    session_key: Zeroizing<[u8; 32]>,
    pub sas_code: String,
    pub peer_fingerprint: String,
}

impl EstablishedPairing {
    pub fn session_key(&self) -> &[u8; 32] {
        &self.session_key
    }
}

fn pairing_transcript(
    init_nonce: &[u8; 32],
    resp_nonce: &[u8; 32],
    ek_bytes: &[u8],
    ct_bytes: &[u8],
    responder_pk_der: &[u8],
) -> Vec<u8> {
    let mut t = Vec::with_capacity(
        PAIRING_CONTEXT.len() + 64 + ek_bytes.len() + ct_bytes.len() + responder_pk_der.len() + 16,
    );
    t.extend_from_slice(PAIRING_CONTEXT);
    t.extend_from_slice(init_nonce);
    t.extend_from_slice(resp_nonce);
    t.extend_from_slice(&(ek_bytes.len() as u32).to_be_bytes());
    t.extend_from_slice(ek_bytes);
    t.extend_from_slice(&(ct_bytes.len() as u32).to_be_bytes());
    t.extend_from_slice(ct_bytes);
    t.extend_from_slice(&(responder_pk_der.len() as u32).to_be_bytes());
    t.extend_from_slice(responder_pk_der);
    t
}

fn derive_session(
    shared_secret: &[u8],
    transcript_hash: &[u8],
) -> Result<Zeroizing<[u8; 32]>, String> {
    let salt = Salt::new(HKDF_SHA512, transcript_hash);
    let prk = salt.extract(shared_secret);
    let okm = prk
        .expand(&[b"cairn-shield/pq-session-key/v1"], Len32)
        .map_err(|_| "HKDF-SHA-512 session expand failed".to_string())?;
    let mut out = Zeroizing::new([0u8; 32]);
    okm.fill(out.as_mut())
        .map_err(|_| "HKDF-SHA-512 session fill failed".to_string())?;
    Ok(out)
}

/// Compute a 6-digit Short Authentication String from the session key and transcript hash.
pub fn compute_sas_code(session_key: &[u8; 32], transcript_hash: &[u8]) -> String {
    let mut buf = Vec::with_capacity(32 + transcript_hash.len() + 4);
    buf.extend_from_slice(b"SAS|");
    buf.extend_from_slice(session_key);
    buf.extend_from_slice(transcript_hash);
    let d = digest(&SHA256, &buf);
    let b = d.as_ref();
    let val = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) % 1_000_000;
    format!("{val:06}")
}

impl PairingInitiation {
    /// Step 1 (Initiator): generate ephemeral `ML-KEM-768` keypair and fresh 256-bit nonce.
    pub fn start() -> Result<Self, String> {
        let dk = DecapsulationKey::generate(&ML_KEM_768)
            .map_err(|_| "ML-KEM-768 key generation failed".to_string())?;
        let ek = dk
            .encapsulation_key()
            .map_err(|_| "ML-KEM-768 ek export failed".to_string())?;
        let ek_bytes = ek
            .key_bytes()
            .map_err(|_| "ML-KEM-768 ek bytes failed".to_string())?
            .as_ref()
            .to_vec();
        let mut initiator_nonce = [0u8; 32];
        SystemRandom::new()
            .fill(&mut initiator_nonce)
            .map_err(|_| "CSPRNG nonce failure".to_string())?;
        Ok(Self {
            dk,
            encapsulation_key_bytes: ek_bytes,
            initiator_nonce,
        })
    }

    /// Step 3 (Initiator): verify responder's `ML-DSA-65` signature over the full transcript
    /// against the expected QR-pinned public key BEFORE decapsulating and deriving session key.
    pub fn finish(
        self,
        expected_responder_pk_der: &[u8],
        response: &PairingResponse,
    ) -> Result<EstablishedPairing, String> {
        if response.responder_pubkey_der != expected_responder_pk_der {
            return Err(
                "responder identity key does not match pinned QR key (possible MITM)".into(),
            );
        }
        let transcript = pairing_transcript(
            &self.initiator_nonce,
            &response.responder_nonce,
            &self.encapsulation_key_bytes,
            &response.kem_ciphertext,
            &response.responder_pubkey_der,
        );
        let pub_key = UnparsedPublicKey::new(&ML_DSA_65, expected_responder_pk_der);
        pub_key
            .verify(&transcript, &response.signature)
            .map_err(|_| "ML-DSA-65 transcript signature verification failed".to_string())?;

        let ss = self
            .dk
            .decapsulate(Ciphertext::from(response.kem_ciphertext.as_slice()))
            .map_err(|_| "ML-KEM-768 decapsulation failed".to_string())?;
        let ss_bytes = Zeroizing::new(ss.as_ref().to_vec());
        let th = digest(&SHA256, &transcript);
        let session_key = derive_session(ss_bytes.as_slice(), th.as_ref())?;
        let sas_code = compute_sas_code(&session_key, th.as_ref());
        let fp = digest(&SHA256, expected_responder_pk_der)
            .as_ref()
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(EstablishedPairing {
            session_key,
            sas_code,
            peer_fingerprint: fp,
        })
    }
}

/// Step 2 (Responder): encapsulate to initiator's `ML-KEM-768` key, sign transcript with `ML-DSA-65`.
pub fn respond_to_pairing(
    identity: &PairingIdentity,
    initiator_nonce: &[u8; 32],
    initiator_ek_bytes: &[u8],
) -> Result<(PairingResponse, EstablishedPairing), String> {
    let ek = EncapsulationKey::new(&ML_KEM_768, initiator_ek_bytes)
        .map_err(|_| "invalid ML-KEM-768 encapsulation key".to_string())?;
    let (ct, ss) = ek
        .encapsulate()
        .map_err(|_| "ML-KEM-768 encapsulation failed".to_string())?;
    let ss_bytes = Zeroizing::new(ss.as_ref().to_vec());
    let ct_bytes = ct.as_ref().to_vec();

    let mut responder_nonce = [0u8; 32];
    SystemRandom::new()
        .fill(&mut responder_nonce)
        .map_err(|_| "CSPRNG nonce failure".to_string())?;

    let transcript = pairing_transcript(
        initiator_nonce,
        &responder_nonce,
        initiator_ek_bytes,
        &ct_bytes,
        identity.public_key_der(),
    );
    let mut sig = vec![0u8; ML_DSA_65_SIGNING.signature_len()];
    let sig_len = identity
        .keypair
        .sign(&transcript, &mut sig)
        .map_err(|_| "ML-DSA-65 signing failed".to_string())?;
    sig.truncate(sig_len);

    let th = digest(&SHA256, &transcript);
    let session_key = derive_session(ss_bytes.as_slice(), th.as_ref())?;
    let sas_code = compute_sas_code(&session_key, th.as_ref());
    let resp = PairingResponse {
        responder_nonce,
        kem_ciphertext: ct_bytes,
        signature: sig,
        responder_pubkey_der: identity.public_key_der().to_vec(),
    };
    let est = EstablishedPairing {
        session_key,
        sas_code,
        peer_fingerprint: identity.fingerprint_hex(),
    };
    Ok((resp, est))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pq_ml_kem_768_and_ml_dsa_65_pairing_authenticates_and_blocks_mitm() {
        let responder_id = PairingIdentity::generate().unwrap();
        let mitm_id = PairingIdentity::generate().unwrap();
        let init = PairingInitiation::start().unwrap();
        let (resp, resp_session) = respond_to_pairing(
            &responder_id,
            &init.initiator_nonce,
            &init.encapsulation_key_bytes,
        )
        .unwrap();

        // Legitimate pairing yields identical post-quantum session key & 6-digit SAS code.
        let init_session = init.finish(responder_id.public_key_der(), &resp).unwrap();
        assert_eq!(init_session.session_key(), resp_session.session_key());
        assert_eq!(init_session.sas_code, resp_session.sas_code);
        assert_eq!(init_session.sas_code.len(), 6);

        // Wrong pinned identity key (MITM substitution) is rejected.
        let init2 = PairingInitiation::start().unwrap();
        let (resp2, _) = respond_to_pairing(
            &responder_id,
            &init2.initiator_nonce,
            &init2.encapsulation_key_bytes,
        )
        .unwrap();
        assert!(init2.finish(mitm_id.public_key_der(), &resp2).is_err());

        // Tampered KEM ciphertext invalidates ML-DSA-65 transcript signature.
        let init3 = PairingInitiation::start().unwrap();
        let (mut resp3, _) = respond_to_pairing(
            &responder_id,
            &init3.initiator_nonce,
            &init3.encapsulation_key_bytes,
        )
        .unwrap();
        resp3.kem_ciphertext[0] ^= 0xAA;
        assert!(init3.finish(responder_id.public_key_der(), &resp3).is_err());
    }
}

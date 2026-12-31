//! End-to-end Cairn Shield security verification tests (`v0.16.0`).

use std::collections::HashSet;
use std::fs;

use cairn_shield::{
    BackupParams, DownloadRisk, ENVELOPE_MAGIC, EncryptedStore, KdfAlg, KeyDomain,
    MIN_PBKDF2_ITERS, PairingIdentity, PairingInitiation, PermissionDecision, PermissionStore,
    SitePermission, audit_android_manifest_xml, dedup_filename, export_backup, inspect_download,
    inspect_phishing_risk, pq::respond_to_pairing, validate_archive_entry_path,
    verify_and_restore_backup,
};

#[test]
fn android_manifest_satisfies_least_privilege_and_build_script_has_no_hardcoded_password() {
    let manifest = fs::read_to_string("android/AndroidManifest.xml").expect("read manifest");
    let audit = audit_android_manifest_xml(&manifest);
    assert!(audit.pass, "manifest audit failed: {audit:?}");
    assert!(audit.forbidden_found.is_empty());
    assert!(audit.allow_backup_disabled);
    assert!(audit.cleartext_disabled);
    assert!(audit.has_code_false);
    assert!(manifest.contains("android:debuggable=\"false\""));
    assert_eq!(
        audit.declared_permissions,
        vec![
            "android.permission.INTERNET".to_string(),
            "android.permission.ACCESS_NETWORK_STATE".to_string(),
        ]
    );

    let script = fs::read_to_string("android/build_native_apk.sh").expect("read build script");
    assert!(
        !script.contains("cairnpass"),
        "hardcoded keystore password must never exist in build_native_apk.sh"
    );
    assert!(script.contains("env:CAIRN_KS_PASS"));
}

#[test]
fn end_to_end_encryption_rotation_backup_pq_phishing_permissions_and_downloads() {
    // 1. Encrypted persistence + key rotation.
    let dir = std::env::temp_dir().join(format!("cairn_shield_e2e_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let mut store = EncryptedStore::open(&dir).expect("open store");
    assert!(!store.security_level().is_hardware_backed());
    let bm = dir.join("bookmarks.cairn.enc");
    let prefs = dir.join("prefs.cairn.enc");
    store
        .save_domain(&bm, KeyDomain::Bookmarks, br#"["https://example.org"]"#)
        .unwrap();
    store
        .save_domain(&prefs, KeyDomain::Preferences, br#"{"theme":"dark"}"#)
        .unwrap();
    assert!(fs::read(&bm).unwrap().starts_with(ENVELOPE_MAGIC));
    let new_id = store
        .rotate_and_reencrypt(&[
            (bm.clone(), KeyDomain::Bookmarks),
            (prefs.clone(), KeyDomain::Preferences),
        ])
        .unwrap();
    assert_eq!(new_id, 2);
    let reopened = EncryptedStore::open(&dir).unwrap();
    assert_eq!(
        reopened
            .load_domain(&bm, KeyDomain::Bookmarks)
            .unwrap()
            .as_slice(),
        br#"["https://example.org"]"#
    );
    let _ = fs::remove_dir_all(&dir);

    // 2. Account-free encrypted backup export & verified restore.
    let params = BackupParams {
        kdf: KdfAlg::Pbkdf2HmacSha512,
        iterations: MIN_PBKDF2_ITERS,
    };
    let backup = export_backup("strong-backup-pass!", br#"{"bookmarks":[]}"#, params).unwrap();
    assert!(verify_and_restore_backup("wrong-pass!", &backup, 1).is_err());
    let (_, restored) = verify_and_restore_backup("strong-backup-pass!", &backup, 1).unwrap();
    assert_eq!(restored.as_slice(), br#"{"bookmarks":[]}"#);

    // 3. NIST FIPS 203 ML-KEM-768 + FIPS 204 ML-DSA-65 pairing.
    let id = PairingIdentity::generate().unwrap();
    let init = PairingInitiation::start().unwrap();
    let (resp, r_sess) =
        respond_to_pairing(&id, &init.initiator_nonce, &init.encapsulation_key_bytes).unwrap();
    let i_sess = init.finish(id.public_key_der(), &resp).unwrap();
    assert_eq!(i_sess.session_key(), r_sess.session_key());
    assert_eq!(i_sess.sas_code, r_sess.sas_code);

    // 4. Local phishing / homograph / lookalike checks.
    assert!(inspect_phishing_risk("https://pаypal.com/login").high_risk);
    assert!(inspect_phishing_risk("https://github.com@evil.example").high_risk);
    assert!(!inspect_phishing_risk("https://github.com/rust-lang").high_risk);

    // 5. Origin-isolated website permissions.
    let mut perms = PermissionStore::new();
    assert_eq!(
        perms.query("https://a.example/", SitePermission::Location),
        PermissionDecision::Ask
    );
    perms.set(
        "https://a.example/",
        SitePermission::Location,
        PermissionDecision::AllowOnce,
    );
    assert_eq!(
        perms.query("https://b.example/", SitePermission::Location),
        PermissionDecision::Ask
    );
    assert_eq!(
        perms.check_and_consume("https://a.example/map", SitePermission::Location),
        PermissionDecision::AllowOnce
    );
    assert_eq!(
        perms.query("https://a.example/map", SitePermission::Location),
        PermissionDecision::Ask
    );

    // 6. Download content mismatch, zip-slip, and collision-safe naming.
    assert_eq!(
        inspect_download("doc.pdf", "application/pdf", b"\x7fELF").risk,
        DownloadRisk::ContentMismatch
    );
    assert!(validate_archive_entry_path("../../system/x").is_err());
    let mut seen = HashSet::new();
    seen.insert("file.zip".into());
    assert_eq!(dedup_filename("file.zip", &seen), "file (1).zip");
}

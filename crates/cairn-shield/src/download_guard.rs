//! Download security guard: executable extension flagging, magic-byte content sniffing,
//! MIME/extension mismatch warnings, archive zip-slip validation, and collision-safe naming.

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadRisk {
    Low,
    ExecutableWarning,
    ContentMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadVerdict {
    pub risk: DownloadRisk,
    pub detected_kind: &'static str,
    pub warning: Option<String>,
}

const DANGEROUS_EXTS: &[&str] = &[
    "apk", "dex", "so", "exe", "msi", "bat", "cmd", "sh", "bash", "ps1", "vbs", "scr", "js", "jar",
    "dmg", "pkg", "appimage", "elf", "dll", "com", "hta",
];

pub fn is_dangerous_extension(filename: &str) -> bool {
    filename
        .rsplit_once('.')
        .is_some_and(|(_, ext)| DANGEROUS_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Sniff actual file content type from leading magic bytes.
pub fn sniff_magic_kind(head: &[u8]) -> &'static str {
    if head.starts_with(b"\x7fELF") {
        "elf-binary"
    } else if head.starts_with(b"MZ") {
        "pe-executable"
    } else if head.starts_with(b"dex\n") {
        "android-dex"
    } else if head.starts_with(b"PK\x03\x04") {
        "zip-or-apk"
    } else if head.starts_with(b"%PDF-") {
        "pdf"
    } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if head.starts_with(b"\xff\xd8\xff") {
        "jpeg"
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        "gif"
    } else if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        "webp"
    } else if head.starts_with(b"\x1f\x8b") {
        "gzip"
    } else if head.starts_with(b"#!") {
        "shell-script"
    } else {
        "unknown"
    }
}

/// Inspect filename, claimed MIME, and optional leading content bytes. Never executes files.
pub fn inspect_download(filename: &str, claimed_mime: &str, head_bytes: &[u8]) -> DownloadVerdict {
    let detected = sniff_magic_kind(head_bytes);
    let ext = filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let mime = claimed_mime.to_ascii_lowercase();

    let is_exec_magic = matches!(
        detected,
        "elf-binary" | "pe-executable" | "android-dex" | "shell-script"
    );
    let claims_doc_or_img = matches!(
        ext.as_str(),
        "pdf" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "txt" | "csv" | "mp3" | "mp4"
    ) || mime.starts_with("image/")
        || mime == "application/pdf";

    if (is_exec_magic && claims_doc_or_img)
        || (detected == "zip-or-apk"
            && matches!(ext.as_str(), "pdf" | "png" | "jpg" | "jpeg" | "txt"))
    {
        return DownloadVerdict {
            risk: DownloadRisk::ContentMismatch,
            detected_kind: detected,
            warning: Some(format!(
                "Content mismatch: file claims '{ext}' ({mime}) but magic bytes look like {detected}"
            )),
        };
    }

    if is_dangerous_extension(filename) || is_exec_magic {
        return DownloadVerdict {
            risk: DownloadRisk::ExecutableWarning,
            detected_kind: detected,
            warning: Some(format!(
                "Executable/installable file ({ext} / {detected}) — Cairn will never auto-run it"
            )),
        };
    }

    DownloadVerdict {
        risk: DownloadRisk::Low,
        detected_kind: detected,
        warning: None,
    }
}

/// Reject archive member paths vulnerable to Zip-Slip (`..`, leading `/`, Windows drive, NUL).
pub fn validate_archive_entry_path(entry_path: &str) -> Result<(), String> {
    if entry_path.is_empty()
        || entry_path.contains('\0')
        || entry_path.starts_with('/')
        || entry_path.starts_with('\\')
    {
        return Err(format!(
            "unsafe absolute or empty archive entry: {entry_path}"
        ));
    }
    let bytes = entry_path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("unsafe drive-prefixed archive entry: {entry_path}"));
    }
    for part in entry_path.split(['/', '\\']) {
        if part == ".." {
            return Err(format!("zip-slip path traversal rejected: {entry_path}"));
        }
    }
    Ok(())
}

/// Avoid silent overwrites by appending ` (n)` before the extension if `candidate` already exists.
pub fn dedup_filename(candidate: &str, existing: &HashSet<String>) -> String {
    if !existing.contains(candidate) {
        return candidate.to_string();
    }
    let (stem, ext) = match candidate.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() && e.len() <= 12 => (s, Some(e)),
        _ => (candidate, None),
    };
    for n in 1..10_000u32 {
        let next = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        if !existing.contains(&next) {
            return next;
        }
    }
    format!("{stem}-dup")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_executables_mismatches_zip_slip_and_dedups() {
        assert_eq!(
            inspect_download(
                "app.apk",
                "application/vnd.android.package-archive",
                b"PK\x03\x04"
            )
            .risk,
            DownloadRisk::ExecutableWarning
        );
        assert_eq!(
            inspect_download("invoice.pdf", "application/pdf", b"\x7fELF\x02\x01").risk,
            DownloadRisk::ContentMismatch
        );
        assert_eq!(
            inspect_download("photo.png", "image/png", b"\x89PNG\r\n\x1a\n").risk,
            DownloadRisk::Low
        );
        assert!(validate_archive_entry_path("assets/logo.png").is_ok());
        assert!(validate_archive_entry_path("../../etc/passwd").is_err());
        assert!(validate_archive_entry_path("/system/bin/sh").is_err());
        assert!(validate_archive_entry_path("C:\\Windows\\cmd.exe").is_err());

        let mut seen = HashSet::new();
        seen.insert("report.pdf".to_string());
        seen.insert("report (1).pdf".to_string());
        assert_eq!(dedup_filename("report.pdf", &seen), "report (2).pdf");
    }
}

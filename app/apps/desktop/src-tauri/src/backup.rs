//! Vault backup and restore: the whole vault as ONE portable, verifiable
//! `.zip`, and the way back from it.
//!
//! Layout of a backup archive (format `2ndbrain-backup`, version 1):
//!
//! ```text
//! manifest.json          what this is, when, from which app, and every file
//!                        with its size and sha256
//! vault/<rel path>       every file of the vault, byte for byte
//! settings/types.json    the vault's Properties types (`.context/types.json`)
//! ```
//!
//! What is deliberately NOT in it: the rest of `.context/` — the SQLite index
//! and the CRDT store are derived from the files and rebuilt on open, and
//! `config.json` binds the folder to a server vault and its doc ids. A restore
//! therefore always produces a fresh, LOCAL vault: restoring next to the live
//! one can never fork or overwrite the synced copy. `.git` and the app's own
//! transient temp files are skipped as well; everything else, including files
//! the sidebar does not surface, is kept, because a backup that silently drops
//! files is not a backup.
//!
//! Writing is atomic (archive written as `<dest>.partial`, then renamed), and a
//! restore extracts into a hidden sibling folder, checks every file against
//! the manifest (size + sha256, nothing missing, nothing extra) and only then
//! renames it into place — a damaged or tampered archive leaves nothing behind.
//! Every archive path goes through `safe_rel` (no absolute paths, no `..`, no
//! drive prefixes, no `.context`/`.git`), so a crafted zip cannot write outside
//! the target folder ("zip slip").

use crate::error::{AppError, AppResult};
use crate::vault::is_transient_name;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;

pub const FORMAT: &str = "2ndbrain-backup";
pub const FORMAT_VERSION: u32 = 1;
const MANIFEST: &str = "manifest.json";
const VAULT_PREFIX: &str = "vault/";
const TYPES_ENTRY: &str = "settings/types.json";
/// A sanity bound against a crafted archive, far above any real vault.
const MAX_ENTRIES: usize = 2_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub created_at: String,
    pub app_version: String,
    pub vault_name: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub has_types: bool,
    pub files: Vec<ManifestFile>,
}

/// What the UI shows before a restore (the manifest without its file list).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub vault_name: String,
    pub created_at: String,
    pub app_version: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub has_types: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    pub path: String,
    pub file_count: usize,
    pub total_bytes: u64,
    /// Size of the archive itself.
    pub archive_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreSummary {
    pub path: String,
    pub file_count: usize,
    pub total_bytes: u64,
}

/// Metadata the caller (the UI) knows better than Rust does.
pub struct BackupMeta<'a> {
    pub created_at: &'a str,
    pub app_version: &'a str,
    pub vault_name: &'a str,
}

/// Should this vault-relative path go into a backup?
fn backup_includes(rel: &str) -> bool {
    !rel.split('/')
        .any(|seg| seg == ".context" || seg == ".git" || seg.is_empty() || is_transient_name(seg))
}

/// Validate an archive path (relative to `vault/`) and turn it into a relative
/// `PathBuf`. Refuses anything that could land outside the target folder or
/// inside the app's private `.context`.
fn safe_rel(rel: &str) -> AppResult<PathBuf> {
    if rel.is_empty() || rel.contains('\\') || rel.contains('\0') {
        return Err(AppError::new(format!("unsafe path in backup: {rel:?}")));
    }
    let mut out = PathBuf::new();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s == ".context" || s == ".git" || s.contains(':') {
                    return Err(AppError::new(format!("unsafe path in backup: {rel:?}")));
                }
                out.push(seg);
            }
            _ => return Err(AppError::new(format!("unsafe path in backup: {rel:?}"))),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(AppError::new(format!("unsafe path in backup: {rel:?}")));
    }
    Ok(out)
}

/// Copy `reader` into `writer`, returning (bytes, sha256 hex).
fn copy_hashed(
    reader: &mut impl Read,
    writer: &mut impl Write,
    limit: Option<u64>,
) -> AppResult<(u64, String)> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if let Some(max) = limit {
            if total > max {
                return Err(AppError::new(
                    "a file in the backup is larger than its manifest says",
                ));
            }
        }
        hasher.update(&buf[..n]);
        writer.write_all(&buf[..n])?;
    }
    Ok((total, format!("{:x}", hasher.finalize())))
}

fn rel_string(root: &Path, abs: &Path) -> Option<String> {
    let rel = abs.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    Some(parts.join("/"))
}

/// Write a backup of `vault` to `dest` (an exact file path, normally from the
/// Save dialog). The archive is written beside it as `<dest>.partial` and
/// renamed only when complete.
pub fn create_backup(vault: &Path, dest: &Path, meta: BackupMeta) -> AppResult<BackupSummary> {
    let dest_abs = if dest.is_absolute() {
        dest.to_path_buf()
    } else {
        std::env::current_dir()?.join(dest)
    };
    if let Ok(vault_canon) = vault.canonicalize() {
        if let Some(parent) = dest_abs.parent().and_then(|p| p.canonicalize().ok()) {
            // A backup inside the vault would back itself up next time and
            // sync to every teammate: refuse it.
            if parent.starts_with(&vault_canon) {
                return Err(AppError::new(
                    "Choose a place outside the vault for the backup.",
                ));
            }
        }
    }
    if let Some(parent) = dest_abs.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = PathBuf::from(format!("{}.partial", dest_abs.display()));
    let result = write_archive(vault, &partial, &meta);
    match result {
        Ok((file_count, total_bytes)) => {
            std::fs::rename(&partial, &dest_abs)?;
            let archive_bytes = std::fs::metadata(&dest_abs).map(|m| m.len()).unwrap_or(0);
            Ok(BackupSummary {
                path: dest_abs.to_string_lossy().to_string(),
                file_count,
                total_bytes,
                archive_bytes,
            })
        }
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            Err(e)
        }
    }
}

fn write_archive(vault: &Path, out: &Path, meta: &BackupMeta) -> AppResult<(usize, u64)> {
    let file = File::create(out)?;
    let mut zip = zip::ZipWriter::new(BufWriter::new(file));
    let mut files: Vec<ManifestFile> = Vec::new();
    let mut total: u64 = 0;

    let walker = walkdir::WalkDir::new(vault)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0 || {
                let name = e.file_name().to_string_lossy();
                name != ".context" && name != ".git"
            }
        });
    for entry in walker {
        let entry = entry.map_err(|e| AppError::new(format!("could not read the vault: {e}")))?;
        // Symlinks are never followed or stored: they could point anywhere.
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(rel) = rel_string(vault, entry.path()) else {
            continue;
        };
        if !backup_includes(&rel) {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(size >= u32::MAX as u64);
        zip.start_file(format!("{VAULT_PREFIX}{rel}"), opts)
            .map_err(|e| AppError::new(format!("backup failed: {e}")))?;
        let mut reader = BufReader::new(File::open(entry.path())?);
        let (bytes, sha256) = copy_hashed(&mut reader, &mut zip, None)?;
        total += bytes;
        files.push(ManifestFile {
            path: rel,
            size: bytes,
            sha256,
        });
    }

    let types = vault.join(".context").join("types.json");
    let has_types = types.is_file();
    if has_types {
        zip.start_file(TYPES_ENTRY, SimpleFileOptions::default())
            .map_err(|e| AppError::new(format!("backup failed: {e}")))?;
        zip.write_all(&std::fs::read(&types)?)?;
    }

    let manifest = Manifest {
        format: FORMAT.to_string(),
        version: FORMAT_VERSION,
        created_at: meta.created_at.to_string(),
        app_version: meta.app_version.to_string(),
        vault_name: meta.vault_name.to_string(),
        file_count: files.len(),
        total_bytes: total,
        has_types,
        files,
    };
    let count = manifest.file_count;
    zip.start_file(MANIFEST, SimpleFileOptions::default())
        .map_err(|e| AppError::new(format!("backup failed: {e}")))?;
    zip.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    let mut inner = zip
        .finish()
        .map_err(|e| AppError::new(format!("backup failed: {e}")))?;
    inner.flush()?;
    inner
        .into_inner()
        .map_err(|e| AppError::new(format!("backup failed: {e}")))?
        .sync_all()?;
    Ok((count, total))
}

fn open_archive(path: &Path) -> AppResult<zip::ZipArchive<BufReader<File>>> {
    let file = File::open(path).map_err(|_| AppError::new("Could not open the backup file."))?;
    zip::ZipArchive::new(BufReader::new(file))
        .map_err(|_| AppError::new("This file is not a 2ndBrain backup (not a zip archive)."))
}

fn read_manifest(zip: &mut zip::ZipArchive<BufReader<File>>) -> AppResult<Manifest> {
    let mut entry = zip
        .by_name(MANIFEST)
        .map_err(|_| AppError::new("This file is not a 2ndBrain backup (no manifest)."))?;
    if entry.size() > 512 * 1024 * 1024 {
        return Err(AppError::new("The backup's manifest is implausibly large."));
    }
    let mut raw = Vec::new();
    entry.read_to_end(&mut raw)?;
    let manifest: Manifest = serde_json::from_slice(&raw)
        .map_err(|_| AppError::new("The backup's manifest is damaged."))?;
    if manifest.format != FORMAT {
        return Err(AppError::new("This file is not a 2ndBrain backup."));
    }
    if manifest.version > FORMAT_VERSION {
        return Err(AppError::new(
            "This backup was made by a newer version of 2ndBrain. Update the app to restore it.",
        ));
    }
    Ok(manifest)
}

/// Read a backup's manifest without extracting anything.
pub fn inspect_backup(path: &Path) -> AppResult<BackupInfo> {
    let mut zip = open_archive(path)?;
    let m = read_manifest(&mut zip)?;
    Ok(BackupInfo {
        vault_name: m.vault_name,
        created_at: m.created_at,
        app_version: m.app_version,
        file_count: m.file_count,
        total_bytes: m.total_bytes,
        has_types: m.has_types,
    })
}

/// Restore `archive` into `target`, which must not exist yet (or be an empty
/// folder). Nothing appears at `target` unless every file verified.
pub fn restore_backup(archive: &Path, target: &Path) -> AppResult<RestoreSummary> {
    if target.exists() {
        let empty = target.is_dir() && std::fs::read_dir(target)?.next().is_none();
        if !empty {
            return Err(AppError::new(
                "The restore folder already exists and is not empty.",
            ));
        }
    }
    let parent = target
        .parent()
        .ok_or_else(|| AppError::new("invalid restore folder"))?;
    std::fs::create_dir_all(parent)?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AppError::new("invalid restore folder"))?;
    let staging = parent.join(format!(".{name}.restoring-{}", std::process::id()));
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    std::fs::create_dir_all(&staging)?;
    match extract_verified(archive, &staging) {
        Ok((file_count, total_bytes)) => {
            if target.exists() {
                std::fs::remove_dir(target)?; // verified empty above
            }
            if let Err(e) = std::fs::rename(&staging, target) {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(e.into());
            }
            Ok(RestoreSummary {
                path: target.to_string_lossy().to_string(),
                file_count,
                total_bytes,
            })
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            Err(e)
        }
    }
}

fn extract_verified(archive: &Path, staging: &Path) -> AppResult<(usize, u64)> {
    let mut zip = open_archive(archive)?;
    if zip.len() > MAX_ENTRIES {
        return Err(AppError::new("The backup has implausibly many entries."));
    }
    let manifest = read_manifest(&mut zip)?;
    let mut expected: std::collections::HashMap<String, &ManifestFile> =
        std::collections::HashMap::with_capacity(manifest.files.len());
    for f in &manifest.files {
        safe_rel(&f.path)?;
        if expected.insert(f.path.clone(), f).is_some() {
            return Err(AppError::new("The backup's manifest lists a file twice."));
        }
    }
    let mut seen = std::collections::HashSet::with_capacity(expected.len());
    let mut total: u64 = 0;

    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|_| AppError::new("The backup is damaged."))?;
        let name = entry
            .name()
            .map_err(|_| AppError::new("The backup has an entry with an unreadable name."))?
            .to_string();
        if name == MANIFEST || entry.is_dir() {
            continue;
        }
        if name == TYPES_ENTRY {
            if entry.size() > 16 * 1024 * 1024 {
                return Err(AppError::new(
                    "The backup's settings are implausibly large.",
                ));
            }
            let dir = staging.join(".context");
            std::fs::create_dir_all(&dir)?;
            let mut out = File::create(dir.join("types.json"))?;
            std::io::copy(&mut (&mut entry).take(16 * 1024 * 1024), &mut out)?;
            continue;
        }
        let Some(rel) = name.strip_prefix(VAULT_PREFIX) else {
            return Err(AppError::new(format!(
                "Unexpected entry in the backup: {name:?}"
            )));
        };
        let rel_path = safe_rel(rel)?;
        let Some(want) = expected.get(rel) else {
            return Err(AppError::new(format!(
                "The backup holds a file its manifest does not list: {rel}"
            )));
        };
        if !seen.insert(rel.to_string()) {
            return Err(AppError::new(format!(
                "The backup holds a file twice: {rel}"
            )));
        }
        let out_path = staging.join(&rel_path);
        if let Some(p) = out_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut out = BufWriter::new(File::create(&out_path)?);
        let (bytes, sha) = copy_hashed(&mut entry, &mut out, Some(want.size))?;
        out.flush()?;
        if bytes != want.size || sha != want.sha256 {
            return Err(AppError::new(format!(
                "The backup is damaged: {rel} does not match its checksum."
            )));
        }
        total += bytes;
    }
    if seen.len() != expected.len() {
        let missing = expected
            .keys()
            .find(|k| !seen.contains(*k))
            .cloned()
            .unwrap_or_default();
        return Err(AppError::new(format!(
            "The backup is incomplete: {missing} is missing."
        )));
    }
    Ok((seen.len(), total))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, body: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn meta() -> BackupMeta<'static> {
        BackupMeta {
            created_at: "2026-11-29T12:00:00Z",
            app_version: "0.1.86",
            vault_name: "Brain",
        }
    }

    fn sample_vault() -> tempfile::TempDir {
        let v = tempfile::tempdir().unwrap();
        write(&v.path().join("Welcome.md"), b"# Hi\n\nHello **world**");
        write(&v.path().join("Projects/Plan.md"), b"- [ ] ship");
        write(&v.path().join("attachments/pic.png"), &[0u8, 1, 2, 3, 255]);
        write(&v.path().join("Projects/Data.csv"), b"a,b\n1,2");
        write(&v.path().join(".context/index.sqlite"), b"derived");
        write(
            &v.path().join(".context/config.json"),
            b"{\"vaultId\":\"server\"}",
        );
        write(&v.path().join(".context/types.json"), b"{\"due\":\"date\"}");
        write(&v.path().join(".git/HEAD"), b"ref");
        v
    }

    #[test]
    fn round_trip_restores_every_file_and_the_types_but_not_the_binding() {
        let v = sample_vault();
        let out = tempfile::tempdir().unwrap();
        let archive = out.path().join("b.zip");
        let s = create_backup(v.path(), &archive, meta()).unwrap();
        assert_eq!(s.file_count, 4);
        assert!(!out.path().join("b.zip.partial").exists());

        let info = inspect_backup(&archive).unwrap();
        assert_eq!(info.vault_name, "Brain");
        assert_eq!(info.file_count, 4);
        assert!(info.has_types);

        let target = out.path().join("Restored");
        let r = restore_backup(&archive, &target).unwrap();
        assert_eq!(r.file_count, 4);
        assert_eq!(
            std::fs::read(target.join("Welcome.md")).unwrap(),
            b"# Hi\n\nHello **world**"
        );
        assert_eq!(
            std::fs::read(target.join("attachments/pic.png")).unwrap(),
            [0u8, 1, 2, 3, 255]
        );
        assert_eq!(
            std::fs::read(target.join(".context/types.json")).unwrap(),
            b"{\"due\":\"date\"}"
        );
        assert!(!target.join(".context/config.json").exists());
        assert!(!target.join(".context/index.sqlite").exists());
        assert!(!target.join(".git").exists());
    }

    #[test]
    fn refuses_a_backup_inside_the_vault() {
        let v = sample_vault();
        let err = create_backup(v.path(), &v.path().join("b.zip"), meta()).unwrap_err();
        assert!(err.to_string().contains("outside the vault"));
    }

    #[test]
    fn refuses_a_non_empty_target() {
        let v = sample_vault();
        let out = tempfile::tempdir().unwrap();
        let archive = out.path().join("b.zip");
        create_backup(v.path(), &archive, meta()).unwrap();
        write(&out.path().join("T/keep.md"), b"mine");
        assert!(restore_backup(&archive, &out.path().join("T")).is_err());
        assert_eq!(
            std::fs::read(out.path().join("T/keep.md")).unwrap(),
            b"mine"
        );
    }

    fn handmade(path: &Path, manifest_files: Vec<ManifestFile>, entries: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, body) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body).unwrap();
        }
        let m = Manifest {
            format: FORMAT.into(),
            version: 1,
            created_at: "x".into(),
            app_version: "x".into(),
            vault_name: "x".into(),
            file_count: manifest_files.len(),
            total_bytes: 0,
            has_types: false,
            files: manifest_files,
        };
        zip.start_file(MANIFEST, SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&serde_json::to_vec(&m).unwrap()).unwrap();
        zip.finish().unwrap();
    }

    fn sha(b: &[u8]) -> String {
        format!("{:x}", Sha256::digest(b))
    }

    #[test]
    fn a_zip_slip_entry_is_refused_and_leaves_nothing_behind() {
        let out = tempfile::tempdir().unwrap();
        let archive = out.path().join("evil.zip");
        let body: &[u8] = b"pwned";
        handmade(
            &archive,
            vec![ManifestFile {
                path: "../escape.md".into(),
                size: 5,
                sha256: sha(body),
            }],
            &[("vault/../escape.md", body)],
        );
        let target = out.path().join("sub/T");
        assert!(restore_backup(&archive, &target).is_err());
        assert!(!out.path().join("sub/escape.md").exists());
        assert!(!out.path().join("escape.md").exists());
        assert!(!target.exists());
    }

    #[test]
    fn a_tampered_file_fails_the_checksum_and_restores_nothing() {
        let out = tempfile::tempdir().unwrap();
        let archive = out.path().join("bad.zip");
        handmade(
            &archive,
            vec![ManifestFile {
                path: "a.md".into(),
                size: 5,
                sha256: sha(b"hello"),
            }],
            &[("vault/a.md", b"HELLO")],
        );
        let target = out.path().join("T");
        let err = restore_backup(&archive, &target).unwrap_err();
        assert!(err.to_string().contains("checksum"));
        assert!(!target.exists());
    }

    #[test]
    fn a_missing_or_unlisted_file_is_refused() {
        let out = tempfile::tempdir().unwrap();
        let a = out.path().join("missing.zip");
        handmade(
            &a,
            vec![ManifestFile {
                path: "a.md".into(),
                size: 1,
                sha256: sha(b"x"),
            }],
            &[],
        );
        assert!(restore_backup(&a, &out.path().join("T1")).is_err());
        let b = out.path().join("extra.zip");
        handmade(&b, vec![], &[("vault/a.md", b"x")]);
        assert!(restore_backup(&b, &out.path().join("T2")).is_err());
    }

    #[test]
    fn context_entries_and_odd_paths_are_unsafe() {
        for bad in [
            "",
            "/abs.md",
            "../x",
            "a/../../x",
            ".context/config.json",
            "a/.git/HEAD",
            "C:x",
            "a\\b",
        ] {
            assert!(safe_rel(bad).is_err(), "{bad:?} should be refused");
        }
        assert!(safe_rel("Projects/Plan.md").is_ok());
        assert!(safe_rel(".obsidian/app.json").is_ok());
    }

    #[test]
    fn a_plain_zip_is_not_a_backup() {
        let out = tempfile::tempdir().unwrap();
        let p = out.path().join("plain.zip");
        let mut zip = zip::ZipWriter::new(File::create(&p).unwrap());
        zip.start_file("x.md", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        assert!(inspect_backup(&p).is_err());
    }
}

# Backup & restore — what exists, what is planned

_Status 2026-11-29. Owner request: "alles im 2ndBrain sauber exportieren und woanders
sichern", with a real import so the backup has value._

## What exists today

### 1. Vault backup on the desktop (per vault, any user)

Vault Settings → **Import / Export** → *Back up vault…* / *Restore from backup…*
(Account Settings → Vaults → *Restore backup* too). Code: `src-tauri/src/backup.rs`,
`src/lib/vault/backup.ts` (names, pure), `src/lib/vault/backupFlow.ts` (dialogs).

Archive format `2ndbrain-backup`, version 1 — a plain `.zip`:

| Entry | Content |
|---|---|
| `manifest.json` | `format`, `version`, `createdAt`, `appVersion`, `vaultName`, `fileCount`, `totalBytes`, `hasTypes`, `files[] {path, size, sha256}` |
| `vault/<rel path>` | every file of the vault, byte for byte (notes, attachments, files, even ones the sidebar hides) |
| `settings/types.json` | the vault's Properties types (`.context/types.json`) |

Not included, on purpose: `.git`, the app's transient temp files and the rest of
`.context/` (SQLite index and CRDT store are derived and rebuilt on open;
`config.json` is the server binding). So:

- a restore is always a **new local vault** in `<vaults root>/<Vault> (restored YYYY-MM-DD)`,
  opened right away; turning on sync there creates a new synced vault. It can never
  overwrite, fork or "un-delete" the live synced copy;
- the archive is readable without 2ndBrain (any unzip tool; the notes are plain Markdown).

Safety: written as `<file>.partial` and renamed when complete; refused inside the vault;
restore extracts into a hidden sibling folder, checks every file (size + SHA-256; nothing
missing, nothing extra, nothing listed twice; `safe_rel` refuses `..`, absolute, drive and
`.context`/`.git` paths, i.e. zip slip) and only then renames it into place.
A newer `version` than the app knows is refused with "update the app".

### 2. Server backup (self-host, owner)

`deploy/compose/backup.sh` / `_backup_local.bat` (repo root) → `data/backups/secondbrain-<date>.dump`
(`pg_dump --format=custom`, checked with `pg_restore --list`, `.sha256` beside it, newest
14 kept). `restore.sh` / `_restore_local.bat` → safety dump first, stop server, `pg_restore
--clean --if-exists --single-transaction`, start the stack (migrate runs first).
This is the only backup that holds **accounts, members, permissions, CRDT history,
versions and Trash**. With `BLOB_STORAGE=s3` the attachment bytes are in the bucket,
not the dump.

## Planned (not built yet)

### A. Off-site targets for the server dump

1. **S3-compatible upload** (AWS S3, Cloudflare R2, MinIO, Backblaze B2, Wasabi):
   - after `backup.sh` succeeds, upload the `.dump` + `.sha256` with a small Node
     script in the server image (`@aws-sdk/client-s3` is already a dependency) or the
     `aws`/`rclone` CLI in a one-shot container — no new long-running service;
   - env: `BACKUP_S3_ENDPOINT`, `BACKUP_S3_BUCKET`, `BACKUP_S3_PREFIX`, credentials via
     `.env` only (never committed); server-side encryption or client-side `age`/`gpg`
     before upload; lifecycle rules on the bucket do retention;
   - verify after upload (HEAD + size, or re-download + sha256 on a schedule).
2. **SSH / SCP (or rsync over SSH) to a Linux server:**
   - `BACKUP_SSH_TARGET=user@host:/srv/backups/2ndbrain`, key-based auth with a
     dedicated, restricted key (`command=`/`rrsync` in `authorized_keys`, no shell);
   - pin the host key (`known_hosts` file next to the script, `StrictHostKeyChecking=yes`);
   - `rsync --partial` so an interrupted transfer resumes; remote retention by a cron
     job on the target, not by the sender (a compromised sender must not be able to
     delete history — consider append-only / immutable snapshots on the target).
3. **Scheduling:** a `backup` profile service in `deploy/compose/docker-compose.yml`
   (cron-like loop) or documented host cron / Task Scheduler entries; a failed run
   should be visible (health file or e-mail through the existing mailer).

### B. Desktop backup targets

- "Back up to…" presets in the Import / Export tab: a folder (NAS/USB — works today
  through the Save dialog), S3-compatible (keys in the OS keychain, like provider keys),
  SFTP. Rust owns the transfer; the archive format stays the same.
- Scheduled automatic backups (daily, keep N) per vault, device-local preference.
- Optional encryption of the archive (passphrase → `age`), with the manifest stating it.

### C. Possible format extensions (version 2)

- Include the vault's shared appearance (Home, pins, theme) from the server, and
  personal prefs (item colours/order) — restored only on request.
- Incremental archives (only files whose sha256 changed since the last manifest).
- A whole-account export from the server (all vaults the user can read, as Markdown,
  rendered from the CRDT) for users who never had a desktop copy.

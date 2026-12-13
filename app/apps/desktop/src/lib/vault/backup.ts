// Vault backup & restore — the pure half (names, paths, copy). The archive
// itself is written, checked and extracted by Rust (`src-tauri/src/backup.rs`);
// this module only decides what the files and folders are called, so the rules
// are unit tests rather than UI behaviour.
//
// A restore always lands in a NEW local folder next to the other vaults and is
// opened as a local vault: the archive carries no server binding, so restoring
// can never overwrite or fork the synced copy. Turn on sync afterwards to make
// it a new synced vault.

/** Characters no file system on the three platforms accepts in a name. */
const ILLEGAL = /[\\/:*?"<>|\u0000-\u001f]/g;

/** A folder/file-name-safe version of a vault name (from a manifest, so untrusted). */
export function safeName(name: string, fallback = "Vault"): string {
  const cleaned = name.replace(ILLEGAL, " ").replace(/\s+/g, " ").trim().replace(/^[. ]+|[. ]+$/g, "");
  const capped = cleaned.slice(0, 80).trim();
  return capped || fallback;
}

function pad(n: number): string {
  return String(n).padStart(2, "0");
}

/** `YYYY-MM-DD` in local time. */
export function localDay(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Default name for a new backup archive: `Brain backup 2026-11-29 1430.zip`. */
export function backupFileName(vaultName: string, now: Date): string {
  return `${safeName(vaultName)} backup ${localDay(now)} ${pad(now.getHours())}${pad(now.getMinutes())}.zip`;
}

/**
 * The folder name a restore uses: `<Vault> (restored YYYY-MM-DD)`, then ` 2`,
 * ` 3`, … while the name is taken. `taken` is compared case-insensitively,
 * like the file systems on macOS and Windows.
 */
export function restoreFolderName(vaultName: string, now: Date, taken: Iterable<string>): string {
  const used = new Set([...taken].map((t) => t.toLowerCase()));
  const base = `${safeName(vaultName)} (restored ${localDay(now)})`;
  if (!used.has(base.toLowerCase())) return base;
  for (let i = 2; ; i++) {
    const candidate = `${base} ${i}`;
    if (!used.has(candidate.toLowerCase())) return candidate;
  }
}

/** Join a folder name onto an absolute root with the root's own separator. */
export function joinRoot(root: string, name: string): string {
  const sep = root.includes("\\") && !root.includes("/") ? "\\" : "/";
  return root.replace(/[\\/]+$/, "") + sep + name;
}

/** `1.2 MB`-style sizes for the summaries. */
export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 10 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

export function filesLabel(n: number): string {
  return `${n} file${n === 1 ? "" : "s"}`;
}

/** A backup's creation time as the user reads it; the raw string if unparseable. */
export function formatCreatedAt(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return `${localDay(d)} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

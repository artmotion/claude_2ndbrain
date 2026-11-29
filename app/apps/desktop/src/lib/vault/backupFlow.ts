// The two backup flows the settings screens share. Rust does the I/O
// (`src-tauri/src/backup.rs`); this is only the order of the dialogs and calls.

import { getVersion } from "@tauri-apps/api/app";
import * as ipc from "../ipc";
import { useStore } from "../../store";
import {
  backupFileName,
  filesLabel,
  formatBytes,
  formatCreatedAt,
  joinRoot,
  restoreFolderName,
} from "./backup";

async function appVersion(): Promise<string> {
  try {
    return await getVersion();
  } catch {
    return "unknown";
  }
}

/**
 * Save dialog → one `.zip` of the open vault. Resolves the line to show, or
 * null when the dialog was cancelled.
 */
export async function backUpOpenVault(): Promise<string | null> {
  const vault = useStore.getState().vault;
  if (!vault) throw new Error("Open a vault first.");
  const epoch = vault.epoch; // before the dialog, like every export
  const now = new Date();
  const dest = await ipc.saveFile(backupFileName(vault.name, now));
  if (!dest) return null;
  const s = await ipc.createVaultBackup(
    dest,
    { createdAt: now.toISOString(), appVersion: await appVersion(), vaultName: vault.name },
    epoch,
  );
  return `Backed up ${filesLabel(s.fileCount)} (${formatBytes(s.totalBytes)}) to ${s.path}.`;
}

/**
 * Pick a backup → verify it → extract into a NEW folder in the vaults root →
 * open that folder as a local vault. Resolves the line to show, or null when
 * the picker was cancelled. Nothing existing is ever overwritten.
 */
export async function restoreVaultFromBackup(): Promise<string | null> {
  const archive = await ipc.pickBackupFile();
  if (!archive) return null;
  const info = await ipc.inspectVaultBackup(archive);
  const root = await ipc.getVaultsRoot();
  const taken = (await ipc.listVaultsRootDirs().catch(() => [] as string[])).map(
    (p) => p.split(/[\\/]/).filter(Boolean).pop() ?? p,
  );
  const target = joinRoot(root, restoreFolderName(info.vaultName, new Date(), taken));
  const r = await ipc.restoreVaultBackup(archive, target);
  await useStore.getState().openLocalVault(r.path);
  return (
    `Restored "${info.vaultName}" from ${formatCreatedAt(info.createdAt)}: ` +
    `${filesLabel(r.fileCount)} (${formatBytes(r.totalBytes)}), checked against the backup. ` +
    `It is open now as a local vault at ${r.path}.`
  );
}

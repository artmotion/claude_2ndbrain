import { describe, expect, it } from "vitest";
import {
  backupFileName,
  formatBytes,
  joinRoot,
  restoreFolderName,
  safeName,
} from "../backup";

const now = new Date(2026, 10, 29, 9, 5);

describe("vault backup names", () => {
  it("names a backup after the vault, the day and the minute", () => {
    expect(backupFileName("Brain", now)).toBe("Brain backup 2026-11-29 0905.zip");
  });

  it("never lets a manifest's vault name escape the folder", () => {
    expect(safeName("../../etc/passwd")).toBe("etc passwd");
    expect(safeName('a<b>c:d"e|f?g*h')).toBe("a b c d e f g h");
    expect(safeName("...")).toBe("Vault");
    expect(safeName("")).toBe("Vault");
    expect(safeName("x".repeat(200))).toHaveLength(80);
  });

  it("restores next to what exists, never onto it", () => {
    expect(restoreFolderName("Brain", now, [])).toBe("Brain (restored 2026-11-29)");
    expect(restoreFolderName("Brain", now, ["brain (restored 2026-11-29)"])).toBe(
      "Brain (restored 2026-11-29) 2",
    );
    expect(
      restoreFolderName("Brain", now, ["Brain (restored 2026-11-29)", "Brain (restored 2026-11-29) 2"]),
    ).toBe("Brain (restored 2026-11-29) 3");
  });

  it("joins with the root's own separator", () => {
    expect(joinRoot("/Users/me/2ndBrain/", "A")).toBe("/Users/me/2ndBrain/A");
    expect(joinRoot("C:\\Users\\me\\2ndBrain", "A")).toBe("C:\\Users\\me\\2ndBrain\\A");
  });

  it("formats sizes", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(25 * 1024 * 1024)).toBe("25 MB");
  });
});

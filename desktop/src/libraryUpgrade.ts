/**
 * REM-021.4: what to show about the upgrade of a library an earlier app
 * version wrote, from the native `offline_library_upgrade` status.
 */
export type UpgradeView =
  | { kind: "running"; percent: number | null }
  | { kind: "noRoom"; message: string };

export function upgradeState(raw: unknown): { view: UpgradeView | null; opened: boolean } {
  const status = (typeof raw === "object" && raw !== null ? raw : {}) as Record<string, unknown>;
  const opened = status.opened === true;
  if (typeof status.no_room === "string") {
    return { view: { kind: "noRoom", message: status.no_room.slice(0, 500) }, opened };
  }
  const progress = status.progress;
  if (!Array.isArray(progress)) return { view: null, opened };
  const [done, total] = progress.map(Number);
  const percent = total > 0 ? Math.min(100, Math.max(0, Math.floor((done * 100) / total))) : null;
  return { view: { kind: "running", percent }, opened };
}

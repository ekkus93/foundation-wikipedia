import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { upgradeState, type UpgradeView } from "./libraryUpgrade.ts";

/**
 * REM-021.4: says that an older library is being upgraded, which the first
 * call that needs the library starts and can take many minutes. Asks once a
 * second until the library is open.
 */
export function LibraryUpgradeBanner() {
  const [view, setView] = useState<UpgradeView | null>(null);
  useEffect(() => {
    let timer: number | undefined;
    let stopped = false;
    const ask = async () => {
      try {
        const state = upgradeState(await invoke<unknown>("offline_library_upgrade"));
        if (stopped) return;
        setView(state.view);
        if (state.opened) return;
      } catch {
        // Outside the app there is no native side.
        return;
      }
      timer = window.setTimeout(() => void ask(), 1000);
    };
    void ask();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, []);
  if (view === null) return null;
  if (view.kind === "noRoom") return <div className="library-upgrade" role="alert"><p>{view.message}</p></div>;
  return (
    <div className="library-upgrade">
      <p role="status"><strong>Upgrading your library…</strong> Your packs are safe. Keep the app open.</p>
      {/* Without a value the bar is indeterminate: the work is being counted. */}
      <progress aria-label="Library upgrade progress" max={100} value={view.percent ?? undefined} />
      <span> {view.percent === null ? "Preparing…" : `${view.percent}%`}</span>
    </div>
  );
}

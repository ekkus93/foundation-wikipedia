import { useContext, useEffect, useState } from "react";
import { WorkOfflineContext, workOfflineHint } from "./readerOfflineMode";
import { invoke } from "@tauri-apps/api/core";
import {
  actionLabel, actionNote, bannerActions, parseRepairActions, unavailableImagesBanner,
  type RepairAction, type UnavailableImage,
} from "./packAvailability";

/**
 * REM-014: shown above a pack article that has images it cannot show. Names
 * the volume(s) and offers the same repairs as Settings › Wikipedia &
 * Offline Data, which runs them (the download keeps its confirmation there).
 */
export default function PackImagesBanner({ images, onRepair }: { images: UnavailableImage[]; onRepair: (action: RepairAction) => void }) {
  const banner = unavailableImagesBanner(images);
  const offline = useContext(WorkOfflineContext);
  const [packActions, setPackActions] = useState<RepairAction[]>([]);
  const key = images.map((image) => image.sha256).join(",");

  // The installed packs know whether a download is offered for a volume.
  useEffect(() => {
    let alive = true;
    void invoke<unknown>("list_offline_packs").then((packs) => {
      if (!alive || !Array.isArray(packs)) return;
      const found: RepairAction[] = [];
      for (const pack of packs) {
        try {
          found.push(...parseRepairActions((pack as Record<string, unknown>).repair_actions));
        } catch { /* a malformed row is ignored; import is still offered */ }
      }
      setPackActions(found);
    }).catch(() => {});
    return () => { alive = false; };
  }, [key]);

  if (!banner) return null;
  const actions = bannerActions(banner.volumes, packActions);
  return (
    <div className="pack-images-banner" role="note" aria-label="Some images are not available">
      <strong>{banner.summary}</strong>
      <ul>{banner.volumeLines.map((line) => <li key={line}>{line}</li>)}</ul>
      {actions.length > 0 && (
        <div>
          {actions.map((action) => (
            <span key={`${action.kind}:${action.lineage}`}>
              <button type="button" disabled={offline && action.kind === "download-official-volume"}
                onClick={() => onRepair(action)}>{actionLabel(action)}</button>
              {offline && action.kind === "download-official-volume"
                ? <small> {workOfflineHint("download")}</small>
                : actionNote(action) && <small> {actionNote(action)}</small>}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

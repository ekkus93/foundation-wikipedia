import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { creditLine, MAX_NOTICE_PAGE, parsePackNotices, type PackCredit, type PackNotices } from "./packNotices";

const PAGE = 50;

/**
 * SEC-002: the licence an installed pack declares and the credit of every
 * image in it. It is read from the pack on disk, so it works with no
 * connection. Links are shown as text and are never opened from here.
 */
export default function PackNoticesView({ snapshotId, onClose }: { snapshotId: string; onClose: () => void }) {
  const [credits, setCredits] = useState<PackCredit[]>([]);
  const [first, setFirst] = useState<PackNotices | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(true);

  async function load(offset: number) {
    setBusy(true);
    try {
      const page = parsePackNotices(await invoke<unknown>("offline_pack_notices", {
        snapshotId,
        offset,
        limit: Math.min(PAGE, MAX_NOTICE_PAGE),
      }));
      setFirst((current) => current ?? page);
      setCredits((current) => (offset === 0 ? page.credits : [...current, ...page.credits]));
      setError(null);
    } catch (failure) {
      setError(typeof failure === "string" ? failure : "The licence and credits could not be read.");
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    void load(0);
    // Reload only when another pack is chosen.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [snapshotId]);

  const total = first?.totalCredits ?? 0;
  return (
    <section className="pack-notices" aria-label={`Licence and credits for ${snapshotId}`}>
      <h3>Licence and credits: {snapshotId}</h3>
      {error && <p role="alert">{error}</p>}
      {!first && !error && <p role="status">Reading the pack…</p>}
      {first && (
        <>
          <p>
            Article text: {first.licenseName}.
            {first.licenseLink && <> Licence terms: <span className="pack-notice-link">{first.licenseLink}</span></>}
          </p>
          <h4>Image credits</h4>
          {total === 0 ? <p>This pack has no images.</p> : (
            <>
              <p>
                {total} image credit{total === 1 ? "" : "s"}. Showing {credits.length}.
                {first.truncated && " This pack has more credits than can be listed here."}
              </p>
              <ul className="pack-credits">
                {credits.map((credit, index) => (
                  <li key={index}>
                    {credit.file && <strong>{credit.file}: </strong>}
                    {creditLine(credit)}
                    {credit.sourceLink && <> · Source: <span className="pack-notice-link">{credit.sourceLink}</span></>}
                    {credit.note && <> <em>{credit.note}</em></>}
                  </li>
                ))}
              </ul>
              {credits.length < total && (
                <button type="button" disabled={busy} onClick={() => void load(credits.length)}>Show more</button>
              )}
            </>
          )}
          <p>These come from the pack on this computer and need no connection. The same credits end every article.</p>
        </>
      )}
      <button type="button" onClick={onClose}>Close</button>
    </section>
  );
}

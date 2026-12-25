import { createContext } from "react";

/** Shared synchronous offline switch for all desktop article tabs.
 * Here it is a UI request gate. Stopping HTTP already in progress is done
 * natively: `syncNativeWorkOffline` reports every change to the Rust
 * network gate, which cancels each in-flight request (REM-018.2).
 */
/** Where the switch is remembered, so a restart never quietly goes back online. */
export const WORK_OFFLINE_KEY = "foundation-library.workOffline";

/** The part of Web Storage the switch uses. */
export interface OfflineModeStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export class ReaderOfflineMode {
  private offline: boolean;
  private readonly listeners = new Set<() => void>();
  private readonly storage?: OfflineModeStorage;

  /** With `storage`, the switch starts as last saved and every change is saved (as on Android). */
  constructor(storage?: OfflineModeStorage) {
    this.storage = storage;
    let saved: string | null = null;
    try {
      saved = storage?.getItem(WORK_OFFLINE_KEY) ?? null;
    } catch {
      saved = null;
    }
    this.offline = saved === "1";
  }

  getSnapshot = (): boolean => this.offline;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  setOffline(next: boolean): void {
    if (this.offline === next) return;
    this.offline = next;
    try {
      this.storage?.setItem(WORK_OFFLINE_KEY, next ? "1" : "0");
    } catch {
      // Not remembered this time; the switch itself still works.
    }
    for (const listener of this.listeners) listener();
  }
}

/**
 * Tell the native network gate the switch's value now and after every
 * change, so turning Work offline on stops requests already in flight.
 * A failed report never breaks the switch. Returns the unsubscribe.
 */
export function syncNativeWorkOffline(
  mode: ReaderOfflineMode,
  report: (offline: boolean) => unknown,
): () => void {
  const send = () => {
    try {
      const result = report(mode.getSnapshot());
      if (result instanceof Promise) result.catch(() => {});
    } catch {
      // The front end still refuses new requests.
    }
  };
  send();
  return mode.subscribe(send);
}

/**
 * Whether Work offline is on, for components that start network requests
 * of their own (official catalog and downloads, Pack Builder builds, chat
 * with a model server). App provides the live value.
 */
export const WorkOfflineContext = createContext(false);

/** The note beside a control Work offline blocks. */
export function workOfflineHint(action: string): string {
  return `Turn off Work offline to ${action}.`;
}

/**
 * Whether a model server may be contacted: never while Work offline is on,
 * wherever it runs (this computer included). The one rule chat and AI
 * Settings follow; the native gate enforces it too.
 */
export function aiServerAllowed(offline: boolean): boolean {
  return !offline;
}

/** Why chat and AI Settings do not contact a server. */
export const AI_SERVER_BLOCKED =
  "Work offline is on: this assistant uses a server. Turn Work offline off.";

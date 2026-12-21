import { createContext } from "react";
import { classifyAiLocalEndpoint } from "./aiLocalModels.ts";

/** Shared synchronous offline switch for all desktop article tabs.
 * This is a UI request gate, not an OS-level cancellation of HTTP already
 * in progress. Native transport must still enforce offline requests itself.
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
 * Whether a chat request may go out while Work offline is on: only to a
 * model server on this computer (localhost). A server elsewhere on the
 * local network, or a hosted provider, is a network request.
 */
export function chatAllowedOffline(choice: { provider: string; localhost: boolean }): boolean {
  return choice.provider === "local" && choice.localhost;
}

/**
 * Whether AI Settings may discover, test or save a model server: always
 * while online; under Work offline only one on this computer (localhost),
 * the same rule chat follows (chatAllowedOffline).
 */
export function localServerAllowed(offline: boolean, endpoint: string): boolean {
  return !offline || classifyAiLocalEndpoint(endpoint) === "localhost";
}

import { createContext } from "react";

/** Shared synchronous offline switch for all desktop article tabs.
 * This is a UI request gate, not an OS-level cancellation of HTTP already
 * in progress. Native transport must still enforce offline requests itself.
 */
export class ReaderOfflineMode {
  private offline = false;
  private readonly listeners = new Set<() => void>();

  getSnapshot = (): boolean => this.offline;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  setOffline(next: boolean): void {
    if (this.offline === next) return;
    this.offline = next;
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

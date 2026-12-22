import { invoke } from "@tauri-apps/api/core";

/**
 * REM-014.4: counts calls that may have changed what installed-pack and
 * saved articles show (pack, image-volume and saved-article installs and
 * removals), finished or failed. Each reader tab reopens its current
 * offline article when it changes, so figures whose image volume arrives
 * later appear without leaving the article.
 */
export class LibraryChanges {
  private revision = 0;
  private readonly listeners = new Set<() => void>();

  getSnapshot = (): number => this.revision;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  changed(): void {
    this.revision += 1;
    for (const listener of this.listeners) listener();
  }
}

/** The app's one library-change signal. */
export const libraryChanges = new LibraryChanges();

/** Commands that change library content; only {@link invokeChanging} runs them. */
export const LIBRARY_CHANGING_COMMANDS = [
  "install_offline_packs",
  "remove_offline_pack",
  "remove_legacy_offline_packs",
  "builder_install_official",
  "save_offline_article",
  "save_pack_offline_article",
  "remove_saved_offline_article",
] as const;
export type LibraryChangingCommand = typeof LIBRARY_CHANGING_COMMANDS[number];

/** Run a library-changing command, then signal the change (even on failure:
 * a failed install may have replaced or removed something first). */
export async function invokeChanging<T>(command: LibraryChangingCommand, args?: Record<string, unknown>,
  signal: LibraryChanges = libraryChanges): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } finally {
    signal.changed();
  }
}

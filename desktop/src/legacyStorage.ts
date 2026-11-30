/** Rename of the app's localStorage keys (foundation-wikipedia.* -> foundation-library.*). */

export type KeyValueStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

/**
 * Read `key`; if it is absent, fall back once to `legacyKey`. A legacy value
 * is accepted only when `accept` says so (default: any string); an accepted
 * one is written under `key` and the legacy key removed. Storage failures
 * never throw: they yield `null` (read) or leave the legacy key in place.
 */
export function readWithLegacy(
  storage: KeyValueStorage,
  key: string,
  legacyKey: string,
  accept: (value: string) => boolean = () => true,
): string | null {
  try {
    const current = storage.getItem(key);
    if (current !== null) return current;
  } catch {
    return null;
  }
  let legacy: string | null;
  try {
    legacy = storage.getItem(legacyKey);
  } catch {
    return null;
  }
  if (legacy === null || !accept(legacy)) return null;
  try {
    storage.setItem(key, legacy);
    if (storage.getItem(key) === legacy) storage.removeItem(legacyKey);
  } catch {
    // The old key stays so a later start can retry the move.
  }
  return legacy;
}

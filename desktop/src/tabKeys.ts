/** REM-016.3: the tab a key press in a tab list chooses, or null. */
export function tabKeyTarget<T extends string>(names: readonly T[], current: T, key: string): T | null {
  const at = names.indexOf(current);
  if (at < 0) return null;
  if (key === "ArrowRight") return names[(at + 1) % names.length];
  if (key === "ArrowLeft") return names[(at + names.length - 1) % names.length];
  if (key === "Home") return names[0];
  if (key === "End") return names[names.length - 1];
  return null;
}

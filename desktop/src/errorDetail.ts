// REM-021.6: a failure's message may carry, on a last line of its own, what
// failed (the SQLite or operating-system code). It is shown quietly under the
// plain sentence, to be selected and copied into a report.

const DETAIL = "\nDetails: ";

export function splitErrorDetail(message: string): { sentence: string; detail: string | null } {
  const at = message.lastIndexOf(DETAIL);
  if (at < 0) return { sentence: message, detail: null };
  return { sentence: message.slice(0, at), detail: message.slice(at + 1) };
}

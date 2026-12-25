import { splitErrorDetail } from "./errorDetail";

/** A message and, if it has one, its detail line. */
export function ErrorMessage({ message }: { message: string }) {
  const { sentence, detail } = splitErrorDetail(message);
  return <>{sentence}{detail && <span className="error-detail">{detail}</span>}</>;
}

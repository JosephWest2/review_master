import { owner } from "../public/session.js";
import type { Side } from "./api";

export interface Hit {
  path: string;
  side: Side;
  line: number;
  start: number;
  end: number;
  preview?: string;
  // How many characters of the preview come before the match.
  offset?: number;
  // For an old line, the new line it comes before.
  before?: number;
}
export async function search<T>(
  input: object,
  signal: AbortSignal,
  receive: (hits: T[], percent: number) => void,
) {
  const response = await owner("search", input, signal);
  if (!response.ok || !response.body)
    throw Error(
      (await response.json()).error?.message ?? "Cannot search this snapshot",
    );
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = "";
  try {
    while (!signal.aborted) {
      const { value, done } = await reader.read();
      if (done) break;
      const lines = (buffer + value).split("\n");
      buffer = lines.pop() ?? "";
      for (const line of lines) {
        const batch = JSON.parse(line);
        if (batch.error) throw Error(batch.error);
        if (batch.done)
          return [
            batch.limited ? "Result limit reached" : "",
            batch.skipped
              ? `${batch.skipped} ${batch.skipped === 1 ? "file" : "files"} too large to search`
              : "",
          ]
            .filter(Boolean)
            .join(" · ");
        receive(batch.hits, batch.percent);
      }
    }
    throw Error("Search interrupted");
  } finally {
    await reader.cancel().catch(() => {});
  }
}

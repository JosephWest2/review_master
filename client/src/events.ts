import { createSignal } from "solid-js";
import { unpaired } from "../public/session.js";
import type { ShowAction, ViewerSession } from "./agents";
import { OwnerError, request } from "./api";

export interface Notice {
  id: number;
  name: string;
  by: string;
  changes?: { key: string; scope: string; after: unknown }[];
  file_diagnostics?: boolean;
  repo?: string;
  warnings?: unknown[];
}

interface Update {
  indexes: number;
  index_repo?: string;
  show?: ShowAction;
  annotations: number;
  registered: boolean;
  version: number;
  after: number;
  events: Notice[];
  /** Missing from a daemon older than this page. */
  listening?: [watch: "review" | "session" | "repo", name: string][];
}

/** What agents wait on now. */
export const [listening, setListening] = createSignal<
  NonNullable<Update["listening"]>
>([]);

// No outstanding second poll, including while restoring state after a
// disconnect. Advance both positions only after applying the update.
export async function stream(
  signal: AbortSignal,
  refresh: () => Promise<void>,
  notice: (n: Notice) => void,
  connection: (message: string) => void,
  session: ViewerSession,
  indexesChanged: (repo?: string) => void,
) {
  let indexes = 0;
  let version: number | undefined;
  const cursor = sessionStorage.getItem("rvw.after");
  let after = cursor === null ? undefined : Number(cursor);
  let retry = 250;
  while (!signal.aborted) {
    try {
      const started = performance.now();
      const view = session.view;
      const data: Update = await request<Update>(
        "events",
        {
          version,
          after,
          view,
          annotations: session.epoch(),
          indexes,
          listening: listening(),
        },
        signal,
      );
      if (signal.aborted) return;
      setListening(data.listening ?? []);
      if (view !== session.view) continue;
      await session.receive(
        data.show,
        data.annotations,
        retry > 250,
        data.registered,
      );
      if (version !== data.version || retry > 250) await refresh();
      if (indexes !== data.indexes || retry > 250) {
        indexes = data.indexes;
        indexesChanged(data.index_repo);
      }
      for (const event of data.events) notice(event);
      after = data.after;
      sessionStorage.setItem("rvw.after", String(after));
      connection("");
      retry = 250;
      if (
        !data.show &&
        version === data.version &&
        performance.now() - started < 10
      )
        await new Promise((r) => setTimeout(r, 10));
      version = data.version;
    } catch (error) {
      if (signal.aborted) return;
      if (
        (error instanceof OwnerError && error.status === 401) ||
        !localStorage.getItem("rvw.browser")
      ) {
        connection(unpaired);
        return;
      }
      connection("Connection lost. Reconnecting…");
      await new Promise((r) => setTimeout(r, retry));
      retry = Math.min(5000, retry * 2);
    }
  }
}

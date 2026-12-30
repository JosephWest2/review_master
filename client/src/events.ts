import { createSignal } from "solid-js";
import { unpaired } from "../public/session.js";
import type { ShowAction, ViewerSession } from "./agents";
import { OwnerError, request } from "./api";
import { desktop } from "./commands";

export interface Notice {
  id: number;
  name: string;
  by: string;
  // From a window of this browser.
  mine?: boolean;
  changes?: {
    key: string;
    label?: string;
    // One of a few names.
    choice?: boolean;
    scope: string;
    after: unknown;
  }[];
  file_diagnostics?: boolean;
  repo?: string;
  warnings?: unknown[];
}

interface Update {
  indexes: number;
  index_repo?: string;
  /** Of the repository in this window. */
  build?: BuildState;
  show?: ShowAction;
  /** Missing from a daemon older than this page. */
  marks?: number;
  annotations: number;
  registered: boolean;
  version: number;
  /** Which run of the daemon answers. Missing from one older than this page. */
  run?: number;
  after: number;
  events: Notice[];
  /** Missing from a daemon older than this page. */
  listening?: [watch: "review" | "session" | "repo", name: string][];
}

export interface BuildState {
  repo: string;
  running: boolean;
  /** For a build of another repository to end. */
  waits: boolean;
  /** It is not built again by itself before the next edit. */
  gave_up: boolean;
  /** An index may be offered here, once. */
  offer?: boolean;
  /** `unasked` if nobody asked for the build now. */
  ended?: { id: number; attached: number; failed: number; unasked?: boolean };
}

/** What agents wait on now, or undefined without an answer of the daemon. */
export const [listening, setListening] = createSignal<Update["listening"]>();

// A browser has six connections for all tabs of one address, and a request that
// waits for news holds one. A tab that nobody sees asks without waiting, and
// again before the daemon takes it for closed.
const unseen = () => document.hidden && !desktop;
const pause = (ms: number) =>
  new Promise<void>((resolve) => {
    const seen = new AbortController();
    const end = () => {
      seen.abort();
      resolve();
    };
    document.addEventListener("visibilitychange", end, { signal: seen.signal });
    setTimeout(end, ms);
  });

// No outstanding second poll, including while restoring state after a
// disconnect. Advance both positions only after applying the update.
export async function stream(
  signal: AbortSignal,
  refresh: () => Promise<void>,
  notice: (n: Notice) => void,
  connection: (message: string) => void,
  session: ViewerSession,
  indexesChanged: (repo?: string) => void,
  build: (state: BuildState, restarted: boolean) => void,
  marked: (version: number, lost: boolean) => void = () => {},
) {
  let marks = 0;
  let indexes = 0;
  let version: number | undefined;
  let run: number | undefined;
  let builds: number | undefined;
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
          marks,
          listening: listening() ?? null,
          unseen: unseen(),
        },
        signal,
      );
      if (signal.aborted) return;
      // Between two requests of a tab that nobody sees, the daemon can be
      // replaced without one that fails. That is a lost connection all the same.
      const replaced =
        version !== undefined && retry === 250 && run !== data.run;
      run = data.run;
      if (replaced) throw Error("Another run of the daemon");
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
      marked(data.marks ?? 0, retry > 250);
      marks = data.marks ?? 0;
      // Another run of the daemon does not know this window at once.
      if (data.build) {
        build(data.build, builds !== undefined && builds !== data.run);
        builds = data.run;
      }
      for (const event of data.events) notice(event);
      after = data.after;
      sessionStorage.setItem("rvw.after", String(after));
      connection("");
      retry = 250;
      const same = !data.show && version === data.version;
      version = data.version;
      // A browser rounds this up to whole seconds in a tab that nobody sees.
      // Another `show` can wait behind the one that came.
      if (unseen() && !data.show) await pause(1900);
      else if (same && performance.now() - started < 10)
        await new Promise((r) => setTimeout(r, 10));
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
      setListening();
      await new Promise((r) => setTimeout(r, retry));
      retry = Math.min(5000, retry * 2);
    }
  }
}

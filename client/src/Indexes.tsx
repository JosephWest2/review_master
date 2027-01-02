import {
  createEffect,
  createSignal,
  For,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { opens } from "./active";
import { type Comparison, request, type Side } from "./api";
import { fades } from "./motion";
import { Keys } from "./Overlay";

interface Indexer {
  language: string;
  indexer: string;
  version: string;
  available: boolean;
  installed: boolean;
}

interface Index {
  project: string;
  language: string;
  state: string;
  /** It has an index for an earlier state of the code. */
  earlier?: boolean;
  error?: string;
  warnings?: string[];
  attached?: { skipped: number; skipped_files: string[]; misplaced?: string[] };
}

interface Report {
  indexers: Indexer[];
  indexes: Index[];
  reused: [language: string, project: string][];
  builds: (Index & { progress: string; seconds: number })[];
  /** With source here. */
  languages: string[];
  /** The code shown is not that of the working tree. */
  elsewhere: boolean;
  /** Of this repository, for any state of its code. */
  stored: [count: number, bytes: number];
  commit?: string;
  tree: string;
  repo: string;
  /** Whether indexes here are kept up to date. Missing where none can be. */
  keeps?: boolean | null;
}

const names: Record<string, string> = {
  rust: "Rust",
  typescript: "TypeScript / JavaScript",
  python: "Python",
  go: "Go",
  java: "Java",
  csharp: "C#",
  prebuilt: "Prebuilt",
};

// An action can outlive the panel that started it. Refresh whichever panel is open.
const [pending, setPending] = createSignal<string[]>([]);
const [failure, setFailure] = createSignal("");
const [generation, setGeneration] = createSignal(0);
const refresh = () => setGeneration((n) => n + 1);

export function Indexes(props: {
  snapshot: Comparison;
  side: Side;
  compared: boolean;
  changed: number;
  close: () => void;
}) {
  const [chosen, select] = createSignal(props.side);
  // The comparison can end while the panel is open.
  const side = () => (props.compared ? chosen() : "head");
  const [report, setReport] = createSignal<Report>();
  const [loadError, setLoadError] = createSignal("");
  const running = () =>
    report()?.builds.some((b) => !["failed", "cancelled"].includes(b.state));
  let close!: HTMLButtonElement;
  onMount(() => close.focus());
  onCleanup(() => setFailure(""));
  createEffect(() => {
    props.changed;
    generation();
    const controller = new AbortController();
    let timer: number | undefined;
    const input = { ...props.snapshot, side: side() };
    async function load() {
      try {
        const result = await request<Report>(
          "list_indexers",
          input,
          controller.signal,
        );
        if (controller.signal.aborted) return;
        setReport(result);
        setLoadError("");
        if (running()) timer = window.setTimeout(load, 750);
      } catch (error) {
        if (!controller.signal.aborted) setLoadError((error as Error).message);
      }
    }
    load();
    onCleanup(() => {
      controller.abort();
      clearTimeout(timer);
    });
  });

  async function act(action: string, language?: string, project?: string) {
    setFailure("");
    setPending((all) => [...all, action]);
    try {
      await request(action, {
        ...props.snapshot,
        side: side(),
        language,
        project,
      });
    } catch (error) {
      setFailure((error as Error).message);
    } finally {
      setPending((all) => all.filter((a) => a !== action));
      refresh();
    }
  }

  async function keep(box: HTMLInputElement) {
    setFailure("");
    try {
      await request("change_settings", {
        repo: report()?.repo,
        changes: [
          { key: "index.build", value: box.checked ? "always" : "never" },
        ],
      });
    } catch (error) {
      box.checked = !box.checked;
      setFailure((error as Error).message);
    } finally {
      refresh();
    }
  }

  const languages = (data: Report) => {
    const here = data.indexers.filter(
      (i) => i.installed || data.languages.includes(i.language),
    );
    return [...new Set([...data.indexes, ...here].map((i) => i.language))];
  };

  const busy = () => !!pending().length || running();

  // Projects often lack the same thing. Say that once, above them.
  const shared = (language: string) => {
    const { indexes = [], builds = [] } = report() ?? {};
    const found = new Map<string, Set<string>>();
    for (const entry of [...indexes, ...builds])
      if (entry.language === language)
        for (const warning of entry.warnings ?? [])
          found.set(
            warning,
            (found.get(warning) ?? new Set()).add(entry.project),
          );
    return [...found].filter(([, projects]) => projects.size > 1);
  };

  function languageRow(language: string) {
    const tool = () => report()?.indexers.find((i) => i.language === language);
    const projects = () => {
      const { indexes = [], builds = [] } = report() ?? {};
      const own = [...indexes, ...builds].filter(
        (i) => i.language === language,
      );
      // Without a project file, the root can still be tried.
      if (!own.length)
        return report()?.languages.includes(language) ? ["."] : [];
      return [...new Set(own.map((i) => i.project))].sort();
    };
    return (
      <section aria-label={names[language]}>
        <div class="flex">
          <strong>{names[language]}</strong>
          <span class="spacer" />
          <Show when={tool()}>
            {(item) => (
              <button
                type="button"
                disabled={busy() || (!item().installed && !item().available)}
                onClick={() =>
                  act(
                    item().installed ? "remove_indexer" : "install_indexer",
                    language,
                  )
                }
              >
                {item().installed ? "Remove indexer" : "Install"}
              </button>
            )}
          </Show>
        </div>
        <Show when={tool()}>
          {(item) => (
            <small>
              {item().indexer} {item().version} ·{" "}
              {item().installed
                ? "Installed"
                : item().available
                  ? "Not installed"
                  : "Unavailable on this platform"}
            </small>
          )}
        </Show>
        <For each={shared(language)}>
          {([warning, projects]) => (
            <p class="warning">
              {projects.size} projects · {warning}
            </p>
          )}
        </For>
        <For each={projects()}>
          {(project) => projectRow(language, project)}
        </For>
      </section>
    );
  }

  function projectRow(language: string, project: string) {
    const here = (i: Index) => i.language === language && i.project === project;
    const index = () => report()?.indexes.find(here);
    const build = () => report()?.builds.find(here);
    const available = () =>
      report()?.indexers.find((i) => i.language === language)?.available;
    const stale = () => index()?.state === "stale";
    const reused = () =>
      report()?.reused.some(([l, p]) => l === language && p === project);
    const own = (i?: Index) =>
      i?.warnings?.filter((w) => !shared(language).some(([s]) => s === w));
    const label = project === "." ? "Repository root" : project;
    return (
      <section aria-label={label}>
        <div class="flex">
          <span class="project">{label}</span>
          <span class="spacer" />
          <Show
            when={index()?.attached}
            fallback={
              index()?.earlier ? (
                <span
                  class="warning"
                  title="Built for an earlier state of the code"
                >
                  Out of date
                </span>
              ) : (
                <small>No index</small>
              )
            }
          >
            <span classList={{ warning: stale() }}>
              {stale() ? "Attached · out of date" : "Attached · current"}
            </span>
            <button
              type="button"
              class="link"
              disabled={!!pending().length}
              onClick={() => act("detach_index", language, project)}
            >
              Detach
            </button>
          </Show>
          <Show when={available() !== undefined && !report()?.elsewhere}>
            <button
              type="button"
              class="link"
              disabled={busy() || !available()}
              onClick={() => act("build_index", language, project)}
            >
              {index()?.attached || index()?.earlier ? "Rebuild" : "Build"}
            </button>
          </Show>
        </div>
        <Show when={reused()}>
          <p role="status">Reused the current working-tree index</p>
        </Show>
        <Show when={index()?.error}>
          {(message) => <p class="warning">{message()}</p>}
        </Show>
        <For each={own(index())}>
          {(warning) => <p class="warning">{warning}</p>}
        </For>
        <Show when={index()?.attached?.skipped}>
          {(n) => (
            <div class="warning">
              Files skipped · {n()}
              <For each={index()?.attached?.skipped_files}>
                {(file) => <div>{file}</div>}
              </For>
            </div>
          )}
        </Show>
        <Show when={index()?.attached?.misplaced}>
          {(lines) => (
            <div class="warning">
              Some names left to the parser
              <For each={lines()}>{(line) => <div>{line}</div>}</For>
            </div>
          )}
        </Show>
        <Show when={build()}>
          {(attempt) => (
            <div
              role="status"
              classList={{ failed: attempt().state === "failed" }}
            >
              <strong>
                Working tree · {attempt().state} · {attempt().seconds}s
              </strong>
              <div>{attempt().error || attempt().progress}</div>
              <For
                each={own(attempt())?.filter(
                  (w) => !index()?.warnings?.includes(w),
                )}
              >
                {(warning) => <p class="warning">{warning}</p>}
              </For>
            </div>
          )}
        </Show>
      </section>
    );
  }

  return (
    <section
      class="summary indexes"
      ref={(el) => {
        fades(el);
        opens(el, props.close, { scrolls: ".contents" });
      }}
      aria-label="Repository indexes"
    >
      <div class="cap bar">
        <span>Indexes</span>
        <button type="button" ref={close} onClick={props.close}>
          <Keys id="close" />
          Close
        </button>
      </div>
      <div class="contents">
        <div class="flex">
          <Show when={props.compared}>
            <div class="segment">
              <For each={["head", "base"] as const}>
                {(which) => (
                  <button
                    type="button"
                    aria-pressed={side() === which}
                    onClick={() => {
                      if (side() !== which) {
                        setReport();
                        select(which);
                      }
                    }}
                  >
                    {which}
                  </button>
                )}
              </For>
            </div>
          </Show>
          <Show when={report()}>
            {(data) => (
              <strong>
                {data().commit
                  ? `Commit ${data().commit?.slice(0, 9)}`
                  : "Saved working tree"}{" "}
                ·{" "}
                {data().tree
                  ? `tree ${data().tree.slice(0, 9)}`
                  : "incomplete snapshot"}
              </strong>
            )}
          </Show>
        </div>
        <p>
          Indexes give precise definitions, uses and hover text where the parser
          can only suggest matches.
        </p>
        <p>
          Builds use the working tree on disk, can run project code and may take
          minutes. Each covers a limited number of projects, largest first.
          Build again for the rest.
        </p>
        <Show when={loadError()}>
          <p role="alert">
            {loadError()}
            {report() && " · This may be the state of an older version."}{" "}
            <button type="button" class="link" onClick={refresh}>
              Retry
            </button>
          </p>
        </Show>
        <Show when={failure()}>
          <p role="alert">{failure()}</p>
        </Show>
        <Show when={report()} fallback={!loadError() && "Loading indexes…"}>
          {(data) => (
            <>
              <Show when={data().elsewhere}>
                <p>
                  This code differs from the working tree, so a build would not
                  help here.
                </p>
              </Show>
              <div class="flex" hidden={data().elsewhere}>
                <button
                  type="button"
                  class="btn"
                  disabled={
                    running()
                      ? pending().includes("cancel_index_build")
                      : !!pending().length
                  }
                  onClick={() =>
                    act(running() ? "cancel_index_build" : "build_index")
                  }
                >
                  {running() ? "Cancel build" : "Build all projects"}
                </button>
                <Show when={pending().length}>
                  <small role="status">
                    {pending().includes("install_indexer")
                      ? "Installing…"
                      : "Working…"}
                  </small>
                </Show>
              </div>
              <Show when={typeof data().keeps === "boolean"}>
                <label>
                  <input
                    type="checkbox"
                    checked={!!data().keeps}
                    onChange={(e) => keep(e.currentTarget)}
                  />{" "}
                  Build indexes here automatically and keep them up to date
                </label>
              </Show>
              <For each={languages(data())}>{languageRow}</For>
              <Show when={data().stored[0]}>
                <small>
                  {data().stored[0]} stored{" "}
                  {data().stored[0] === 1 ? "index" : "indexes"} for this
                  repository · {Math.ceil(data().stored[1] / 1e6)} MB
                </small>
              </Show>
            </>
          )}
        </Show>
      </div>
    </section>
  );
}

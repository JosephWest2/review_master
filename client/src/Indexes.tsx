import {
  createEffect,
  createSignal,
  For,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { type Comparison, request, type Side } from "./api";

interface Indexer {
  language: string;
  indexer: string;
  version: string;
  available: boolean;
  installed: boolean;
}

interface Index {
  language: string;
  state: string;
  error?: string;
  warnings?: string[];
  attached?: { skipped: number; skipped_files: string[] };
}

interface Report {
  indexers: Indexer[];
  indexes: Index[];
  builds: (Index & { progress: string; seconds: number })[];
  commit?: string;
  tree: string;
}

const names: Record<string, string> = {
  rust: "Rust",
  typescript: "TypeScript / JavaScript",
  python: "Python",
  go: "Go",
  prebuilt: "Prebuilt",
};

// An action can outlive the panel that started it. Refresh whichever panel is open.
const [pending, setPending] = createSignal("");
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
  const [side, select] = createSignal(props.side);
  const [report, setReport] = createSignal<Report>();
  const [reused, setReused] = createSignal<string[]>([]);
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

  async function act(action: string, language?: string) {
    setFailure("");
    setReused([]);
    setPending(action);
    try {
      const result = await request<{ builds?: Index[] }>(action, {
        ...props.snapshot,
        side: side(),
        language,
      });
      if (action === "build_index")
        setReused(
          result.builds
            ?.filter((b) => b.state === "attached")
            .map((b) => b.language) ?? [],
        );
    } catch (error) {
      setFailure((error as Error).message);
    } finally {
      setPending("");
      refresh();
    }
  }

  const languages = (data: Report) => {
    return [
      ...new Set([...data.indexes, ...data.indexers].map((i) => i.language)),
    ];
  };

  function languageRow(language: string) {
    const tool = () => report()?.indexers.find((i) => i.language === language);
    const index = () => report()?.indexes.find((i) => i.language === language);
    const build = () => report()?.builds.find((i) => i.language === language);
    const busy = () => !!pending() || running();
    const stale = () => index()?.state === "stale";
    return (
      <section aria-label={names[language]}>
        <div class="flex">
          <strong>{names[language]}</strong>
          <span class="spacer" />
          <Show when={index()?.attached} fallback={<small>No index</small>}>
            <span classList={{ warning: stale() }}>
              {stale() ? "Attached · out of date" : "Attached · current"}
            </span>
            <button
              type="button"
              class="link"
              disabled={!!pending()}
              onClick={() => act("detach_index", language)}
            >
              Detach
            </button>
          </Show>
        </div>
        <Show when={tool()}>
          {(item) => (
            <>
              <small>
                {item().indexer} {item().version} ·{" "}
                {item().installed
                  ? "Installed"
                  : item().available
                    ? "Not installed"
                    : "Unavailable on this platform"}
              </small>
              <div class="flex">
                <button
                  type="button"
                  class="link"
                  disabled={busy() || !item().available}
                  onClick={() => act("build_index", language)}
                >
                  {index()?.attached ? "Rebuild" : "Build"}
                </button>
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
              </div>
            </>
          )}
        </Show>
        <Show when={reused().includes(language)}>
          <p role="status">Reused the current working-tree index</p>
        </Show>
        <Show when={index()?.error}>
          {(message) => <p class="warning">{message()}</p>}
        </Show>
        <For each={index()?.warnings}>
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
        <Show when={build()}>
          {(attempt) => (
            <div role="status">
              <strong>
                Working tree · {attempt().state} · {attempt().seconds}s
              </strong>
              <div>{attempt().error || attempt().progress}</div>
              <For each={attempt().warnings}>
                {(warning) => <p class="warning">{warning}</p>}
              </For>
            </div>
          )}
        </Show>
      </section>
    );
  }

  return (
    <section class="summary indexes" aria-label="Repository indexes">
      <div class="cap">
        <span>Indexes</span>
        <button type="button" ref={close} onClick={props.close}>
          <kbd>Esc</kbd> Close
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
                        setReused([]);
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
                {data().commit?.slice(0, 9) ?? "Saved working tree"} ·{" "}
                {data().tree.slice(0, 9) || "Incomplete snapshot"}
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
          minutes.
        </p>
        <Show when={loadError()}>
          <p role="alert">
            {loadError()}{" "}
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
              <div class="flex">
                <button
                  type="button"
                  class="btn"
                  disabled={!!pending()}
                  onClick={() =>
                    act(running() ? "cancel_index_build" : "build_index")
                  }
                >
                  {running()
                    ? "Cancel build"
                    : "Build all recognized languages"}
                </button>
                <Show when={pending()}>
                  <small role="status">
                    {pending() === "install_indexer"
                      ? "Installing…"
                      : "Working…"}
                  </small>
                </Show>
              </div>
              <For each={languages(data())}>{languageRow}</For>
            </>
          )}
        </Show>
      </div>
    </section>
  );
}

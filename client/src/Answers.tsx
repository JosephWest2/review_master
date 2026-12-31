import {
  createEffect,
  createSignal,
  For,
  Index,
  type JSX,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { opens } from "./active";
import {
  type Answer,
  type Choice,
  checked,
  type Entry,
  type Revision,
  type Rubric,
  request,
  type View,
} from "./api";
import { is, pressed, silent, types, writable } from "./commands";
import { storage } from "./comments/Feedback";
import { Icon } from "./Icon";
import { Markdown } from "./Markdown";
import { fades } from "./motion";
import { Keys, Overlay } from "./Overlay";

const answers = ([1, 2, 3, 4, 5, 6, 7, 8, 9] as const).map(
  (n) => `answer_${n}` as const,
);
export function required(view: View) {
  return (
    view.revision.rules?.policy?.require_read &&
    view.revision.items.some((item) => !checked(view.checks, item))
  );
}
// The lists and the bar name a response by its answer.
export const answerName = (answer?: Answer | null) =>
  answer ? (answer.option?.label ?? "Responded") : undefined;
export function Hold(props: {
  entry: Entry;
  // Whether to say which revision the answer is to.
  named: boolean;
  undo: () => void;
  children?: JSX.Element;
}) {
  const [now, setNow] = createSignal(Date.now());
  const timer = setInterval(() => setNow(Date.now()), 250);
  onCleanup(() => clearInterval(timer));
  const held = () => props.entry.held;
  const left = () => Math.ceil(((held()?.due ?? 0) - now()) / 1000);
  return (
    <>
      <Show when={left() > 0}>{props.children}</Show>
      <div class="hold">
        <span class="cut">
          <Show when={held()}>
            {(h) => (
              <>
                <span class="heldLabel" title={answerName(h().response)}>
                  {answerName(h().response)}
                </span>
                <Show when={props.named}>
                  <span> · Revision {h().response.revision}</span>
                </Show>
              </>
            )}
          </Show>
        </span>
        <Show when={held()?.due} fallback={<span>Unsent</span>}>
          <Show when={left() > 0} fallback={<span>Awaiting delivery</span>}>
            <button type="button" class="link" onClick={props.undo}>
              Undo · {left()}s
            </button>
          </Show>
        </Show>
      </div>
    </>
  );
}

// What was written with an answer, for the next time the dialog opens. It outlasts
// the window like a comment that is not sent.
const noteKey = (id: string) => `rvw.note.${id}`;
const answerKey = (id: string) => `rvw.undone.${id}`;
function store(key: string, text?: string | null) {
  try {
    if (text) storage.setItem(key, text);
    else storage.removeItem(key);
  } catch {
    // Storage can be full. The text stays in the field.
  }
}
// An answer that was undone. A newer note stays.
export function putBack(
  id: string,
  { response: { option, note, revision }, flag }: NonNullable<Entry["held"]>,
) {
  if (storage.getItem(noteKey(id))) return;
  store(noteKey(id), note);
  store(answerKey(id), JSON.stringify({ revision, option: option?.id, flag }));
}
// It belongs to its own revision only.
function undone({ entry, revision }: View) {
  const saved = storage.getItem(answerKey(entry.review.id));
  const answer = saved && JSON.parse(saved);
  if (answer?.revision === revision.revision)
    return answer as { option?: string; flag: boolean };
}

export function Respond(props: {
  view: View;
  unsent: number;
  drafts: () => void;
  close: () => void;
  saved: () => Promise<unknown>;
  sent: (submitted: View) => void;
}) {
  const id = props.view.entry.review.id;
  const before = undone(props.view);
  const [choice, setChoice] = createSignal(before?.option);
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const selected = () =>
    props.view.revision.options.find((o) => o.id === choice());
  const says = () => {
    const label = selected()?.label;
    return label
      ? `The agent gets “${label}” and what you wrote.`
      : "No answer chosen. The agent hears that you are done and goes by what you wrote. This approves nothing.";
  };
  let list!: HTMLElement;
  let note!: HTMLTextAreaElement;
  let submit!: HTMLButtonElement;
  const [flag, setFlag] = createSignal<boolean | undefined>(
    before?.flag || undefined,
  );
  const flagged = () => flag() ?? props.view.entry.flagged;
  function choose(next?: string) {
    setChoice(next);
    // The answer that Undo gave back comes back only while it is chosen.
    if (before)
      store(
        answerKey(id),
        JSON.stringify({
          ...before,
          option: next === before.option ? next : undefined,
        }),
      );
  }
  const toggle = ({ id }: Choice) => choose(choice() === id ? undefined : id);
  // What was typed so far outside the comment and can be the start of a text: a
  // number that chose an answer, or the key that opened this window once more.
  let start:
    | { text: string; number?: { before?: string; at: number } }
    | undefined;
  // Whether nothing was done here yet, so that the key that opened this window can
  // be pressed twice by mistake.
  let fresh = true;
  // Whether the key that is down writes in the comment. One that did something else
  // does not begin to when it is held.
  let writing = false;
  const forget = () => {
    start = undefined;
    fresh = false;
  };
  // The browser adds the character of the key that is down.
  function write(text = "") {
    forget();
    writing = true;
    note.focus();
    note.setRangeText(text, note.value.length, note.value.length, "end");
  }
  function key(e: KeyboardEvent) {
    const { target } = e;
    // On the answers these press one, whatever else they are for.
    const presses =
      target instanceof Element &&
      list.contains(target) &&
      ["Enter", "Space"].includes(pressed(e));
    if (is(e, "post") && !presses) {
      e.preventDefault();
      if (!e.repeat) submit.click();
      return;
    }
    if (e.repeat) {
      if (!writing && (types(e) || e.key === "Enter")) {
        e.preventDefault();
        e.stopImmediatePropagation();
      }
      return;
    }
    if (silent.test(e.key) || e.isComposing) return;
    const now = performance.now();
    const text = target instanceof Element && writable(target);
    const typed = !text && types(e);
    writing = text;
    const { text: begun = "", number } = start ?? {};
    // Within a second, a number and anything but a letter are the start of a text,
    // such as "11 files" or "1. Rename". Later the answer stays.
    if (typed && number && now - number.at < 1000 && !/^\p{L}$/u.test(e.key)) {
      choose(number.before);
      e.stopImmediatePropagation();
      return write(begun);
    }
    const name = answers.find((name) => is(e, name));
    const option = name && props.view.revision.options[answers.indexOf(name)];
    if (option) {
      e.preventDefault();
      fresh = false;
      start = typed
        ? {
            text: (number ? "" : begun) + e.key,
            number: { before: choice(), at: now },
          }
        : undefined;
      toggle(option);
      if (!text) list.focus();
      return;
    }
    // With an answer chosen, Enter goes on to the comment.
    const chosen =
      target instanceof Element &&
      target.matches('.option[aria-pressed="true"]');
    if (
      (chosen && (e.key === "Enter" || e.key === " ")) ||
      (target === list && e.key === "Enter" && selected())
    ) {
      e.preventDefault();
      forget();
      note.focus();
      return;
    }
    // Any other text is for the comment, also a letter that closes a window.
    if (!typed || (e.key === " " && !start)) return forget();
    e.stopImmediatePropagation();
    if (is(e, "respond") && !number && fresh) {
      e.preventDefault();
      start = { text: begun + e.key };
      return;
    }
    write(number ? "" : begun);
  }
  // Outside the comment nothing else takes it.
  function paste(e: ClipboardEvent) {
    const text = e.clipboardData?.getData("text/plain");
    if (!text || (e.target instanceof Element && writable(e.target))) return;
    e.preventDefault();
    write(text);
    store(noteKey(id), note.value);
  }
  onMount(() => {
    document.addEventListener("keydown", key);
    document.addEventListener("paste", paste);
  });
  onCleanup(() => {
    document.removeEventListener("keydown", key);
    document.removeEventListener("paste", paste);
  });
  async function send(e: SubmitEvent) {
    e.preventDefault();
    const option = selected();
    if (busy()) return;
    setBusy(true);
    try {
      const submitted = props.view;
      // Required reading is judged on the checks the reader sees.
      await props.saved();
      await request("respond", {
        review_id: submitted.entry.review.id,
        revision: submitted.revision.revision,
        option: option?.id ?? null,
        displayed: option ?? null,
        note: note.value || null,
        flag: flag(),
      });
      store(noteKey(id));
      store(answerKey(id));
      props.sent(submitted);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Overlay
      title={`Respond to revision ${props.view.revision.revision}`}
      writes
      close={props.close}
    >
      <form onSubmit={send}>
        <Show
          when={
            props.view.entry.review.latest_revision !==
            props.view.revision.revision
          }
        >
          <div class="warning">
            A newer revision is waiting. This answer applies only to revision{" "}
            {props.view.revision.revision}.
          </div>
        </Show>
        <Show when={required(props.view)}>
          <div class="warning">Read every listed item before answering.</div>
        </Show>
        <Show when={props.view.entry.held}>
          <div class="warning">
            Recording this response replaces your held answer to revision{" "}
            {props.view.entry.held?.response.revision}.
          </div>
        </Show>
        {/* It has the focus first, so that no key chooses or clears an answer
            except its number. */}
        <section
          class="choosing"
          aria-label="Answers"
          tabindex="-1"
          data-first
          ref={list}
        >
          <For each={props.view.revision.options}>
            {(option, index) => (
              <button
                type="button"
                class="option"
                aria-pressed={choice() === option.id}
                // A double click chooses.
                onClick={(e) => {
                  forget();
                  if (e.detail > 1) choose(option.id);
                  else toggle(option);
                }}
              >
                <Show when={answers[index()]}>
                  {(id) => <Keys id={id()} />}
                </Show>
                <span>
                  <bdi>{option.label}</bdi>
                  <Show when={option.detail}>
                    <Markdown plain text={option.detail ?? ""} />
                  </Show>
                </span>
              </button>
            )}
          </For>
        </section>
        <label>
          Comment (optional)
          <textarea
            ref={note}
            value={storage.getItem(noteKey(id)) ?? ""}
            onInput={() => store(noteKey(id), note.value)}
          />
        </label>
        <small role="status">{says()}</small>
        <Show when={props.view.held_comments > 0}>
          <small id="held-hint">
            Agents can read your {props.view.held_comments} held{" "}
            {props.view.held_comments === 1 ? "comment" : "comments"} once this
            response is recorded.
          </small>
        </Show>
        <Show when={props.unsent}>
          <small>
            {props.unsent} {props.unsent === 1 ? "draft" : "drafts"} not sent.{" "}
            <button type="button" class="link" onClick={props.drafts}>
              Show in Feedback
            </button>
          </small>
        </Show>
        <div role="alert">{error()}</div>
        <div class="flex">
          <Flag
            label="Flag this review"
            pressed={flagged()}
            toggle={() => {
              forget();
              setFlag(!flagged());
            }}
          />
          <span class="spacer" />
          <button
            type="submit"
            ref={submit}
            class="btn primary"
            aria-describedby={
              props.view.held_comments > 0 ? "held-hint" : undefined
            }
            disabled={busy() || !!required(props.view)}
          >
            <Keys id="post" first />
            Record response
          </button>
        </div>
      </form>
    </Overlay>
  );
}

// Text over the code, until it is closed.
export function Box(props: {
  title: string;
  label: string;
  // The name a person's stylesheet has for it.
  area: string;
  close: () => void;
  children: JSX.Element;
}) {
  return (
    <section
      class="summary"
      data-area={props.area}
      ref={(el) => {
        fades(el);
        opens(el, props.close, { scrolls: ".contents" });
      }}
      aria-label={props.label}
    >
      <div class="cap bar">
        <span class="cut">{props.title}</span>
        <button type="button" onClick={props.close}>
          <Keys id="close" />
          Close
        </button>
      </div>
      <div class="contents" tabindex="-1">
        {props.children}
      </div>
    </section>
  );
}

function Given(props: { answer: Answer; title: string }) {
  return (
    <>
      <h3>
        {props.title} ·{" "}
        <bdi>{props.answer.option?.label ?? "No answer chosen"}</bdi>
      </h3>
      <Show when={props.answer.agent_session}>
        <small>
          Recorded by agent session <bdi>{props.answer.agent_session}</bdi>
        </small>
      </Show>
      <Markdown atOnce text={props.answer.note ?? ""} />
    </>
  );
}

type ReviewMode = Entry["review"]["mode"];

// What Summary shows, to read before it opens.
export const summaryTexts = ({
  revision: r,
  answered,
  since,
  response,
}: View) => [
  answered?.note ?? "",
  r.notes_why,
  r.notes,
  ...since.flatMap((sent) => [sent.why, sent.notes]),
  r.why,
  r.summary,
  ...r.options.map((option) => option.detail ?? ""),
  response?.note ?? "",
];

// Whether the agent says anything there of why the change is needed.
export const explains = ({ revision: r, since }: View) =>
  [
    ...[r.why, r.summary, r.notes_why, r.notes],
    ...since.flatMap((sent) => [sent.why, sent.notes]),
  ].some((text) => text.trim());

// Two different things: what changed since a revision, and a revision itself.
function Revisions(props: {
  view: View;
  unfold: boolean;
  since: number;
  shown: boolean;
  // Whether the revision is on screen as the agent sent it.
  asSent: boolean;
  back: string;
  whole: () => void;
  changes: (since: number) => void;
  read: (revision: number) => void;
}) {
  const now = () => props.view.revision.revision;
  const latest = () => props.view.entry.review.latest_revision;
  let list!: HTMLDetailsElement;
  createEffect(() => {
    if (!props.unfold) return;
    list.open = true;
    list.querySelector("summary")?.focus();
  });
  return (
    <div class="revisions">
      <Show when={now() > 1}>
        <button
          type="button"
          class="btn"
          onClick={() =>
            props.shown ? props.whole() : props.changes(props.since)
          }
        >
          {props.shown
            ? props.back
            : `What changed since revision ${props.since}`}
        </button>
      </Show>
      <details ref={list}>
        <summary>All {latest()} revisions</summary>
        <ul>
          <For each={Array.from({ length: latest() }, (_, i) => latest() - i)}>
            {(n) => (
              <li>
                <span class="spacer">
                  Revision {n}
                  {n === latest() ? " · Newest" : ""}
                  {n === now() && props.asSent ? " · On screen" : ""}
                </span>
                <Show when={n < now()}>
                  <button
                    type="button"
                    class="link"
                    aria-label={`What changed since revision ${n}`}
                    onClick={() => props.changes(n)}
                  >
                    What changed since
                  </button>
                </Show>
                <Show when={n !== now() || !props.asSent}>
                  <button
                    type="button"
                    class="link"
                    aria-label={`Open revision ${n}`}
                    onClick={() => props.read(n)}
                  >
                    Open
                  </button>
                </Show>
              </li>
            )}
          </For>
        </ul>
      </details>
    </div>
  );
}

export function Summary(props: {
  view: View;
  revisions: boolean;
  since: number;
  shown: boolean;
  // Whether the revision is on screen as the agent sent it.
  asSent: boolean;
  back: string;
  whole: () => void;
  changes: (since: number) => void;
  read: (revision: number) => void;
  close: () => void;
  changeMode: (mode: ReviewMode) => Promise<void>;
}) {
  const revision = () => props.view.revision;
  const review = () => props.view.entry.review;
  const blocking = () => review().mode === "blocking";
  const targetMode = (): ReviewMode =>
    blocking() ? "non_blocking" : "blocking";
  const [changing, setChanging] = createSignal(false);
  async function changeMode(mode: ReviewMode) {
    if (changing()) return;
    setChanging(true);
    try {
      await props.changeMode(mode);
    } finally {
      setChanging(false);
    }
  }
  return (
    <Box
      title={`Summary · From ${props.view.entry.review.agent}`}
      label="Review summary"
      area="summary"
      close={props.close}
    >
      <h2>{revision().title}</h2>
      <Show
        when={
          review().status === "pending" &&
          review().latest_revision === revision().revision &&
          !props.view.entry.held
        }
      >
        <div class="flex reviewMode">
          <Show
            when={!blocking() || revision().blocking_required === false}
            fallback={
              <small>
                {revision().blocking_required
                  ? "Policy requires a blocking review for this revision."
                  : "The saved policy for this revision is unavailable."}
              </small>
            }
          >
            <small class="spacer" role="status">
              {blocking()
                ? "The agent waits for your answer."
                : "The agent can continue without an answer."}
            </small>
            {/* A press in progress belongs to the action the reader saw. */}
            <Show when={targetMode()} keyed>
              {(mode) => (
                <button
                  type="button"
                  class="btn"
                  disabled={changing()}
                  onClick={() => changeMode(mode)}
                >
                  {mode === "blocking" ? "Make blocking" : "Make non-blocking"}
                </button>
              )}
            </Show>
          </Show>
        </div>
      </Show>
      <Show when={review().latest_revision > 1}>
        <Revisions
          view={props.view}
          unfold={props.revisions}
          since={props.since}
          shown={props.shown}
          asSent={props.asSent}
          back={props.back}
          whole={props.whole}
          changes={props.changes}
          read={props.read}
        />
      </Show>
      <Show when={revision().revision > 1}>
        <Show when={props.view.answered}>
          {(answer) => (
            <Given
              answer={answer()}
              title={`${answer().agent_session ? "Answer" : "Your answer"} to revision ${answer().revision}`}
            />
          )}
        </Show>
        <Index
          each={[
            {
              revision: revision().revision,
              why: revision().notes_why,
              notes: revision().notes,
            },
            ...props.view.since,
          ]}
        >
          {(sent) => (
            <>
              <h3>New in revision {sent().revision}</h3>
              <Show when={sent().why.trim()}>
                <div class="reason">
                  <Markdown atOnce text={sent().why} />
                </div>
              </Show>
              <Show
                when={sent().notes.trim() || sent().why.trim()}
                fallback={<small>The agent did not say what changed.</small>}
              >
                <Markdown atOnce text={sent().notes} />
              </Show>
            </>
          )}
        </Index>
        <h3>The whole review</h3>
      </Show>
      <Show when={revision().why.trim()}>
        <div class="reason">
          <Markdown atOnce text={revision().why} />
        </div>
      </Show>
      <Markdown atOnce text={revision().summary} />
      <h3>
        {revision().repository_options ? "Repository answers" : "Answers"}
      </h3>
      <For each={revision().options}>
        {(option) => (
          <div class="option">
            <span>
              <bdi>{option.label}</bdi>
              <Markdown atOnce text={option.detail ?? ""} />
            </span>
          </div>
        )}
      </For>
      <Show when={props.view.response}>
        {(answer) => (
          <Given
            answer={answer()}
            title={answer().agent_session ? "Response" : "Your response"}
          />
        )}
      </Show>
      <small>
        <Show when={revision().payload.stats}>
          {(stats) => (
            <>
              {stats().files} files ·{" "}
              {/* Past a limit only the files are counted. */}
              <Show when={typeof stats().added === "number"}>
                +{stats().added} −{stats().removed} ·{" "}
              </Show>
            </>
          )}
        </Show>
        Revision {revision().revision}
      </small>
    </Box>
  );
}
function Advice(props: { title: string; rubric?: Rubric | null }) {
  // A rubric file contains Markdown. Settings give each piece of advice a name.
  const advice = (): Record<string, string> => {
    const value = props.rubric;
    return typeof value === "string" ? { "": value } : (value ?? {});
  };
  const names = () => Object.keys(advice());
  return (
    <Show when={names().length}>
      <h3>{props.title}</h3>
      <For each={names()}>
        {(name) => (
          <>
            <Show when={name}>
              <h4>
                <bdi>{name}</bdi>
              </h4>
            </Show>
            <Markdown text={advice()[name] ?? ""} />
          </>
        )}
      </For>
    </Show>
  );
}

export function ReviewPolicy(props: { revision: Revision; first: boolean }) {
  const rev = () => props.revision;
  const rules = () => rev().rules ?? {};
  return (
    <section class="reviewPolicy">
      <h2 tabindex="-1" data-first={props.first ? "" : undefined}>
        Rubric and policy
      </h2>
      <p>Revision {rev().revision} · Read-only</p>
      <Show when={!rev().rules}>
        <p>No rules were saved with this revision.</p>
      </Show>
      <Show when={rev().payload.policy_notice}>
        {(notice) => (
          <div class="warning">
            Repository policy files changed
            <pre>{notice().paths.join("\n")}</pre>
          </div>
        )}
      </Show>
      <Show when={rev().warnings.length}>
        <div class="warning">
          <h3>Review warnings</h3>
          <pre>{JSON.stringify(rev().warnings, null, 2)}</pre>
        </div>
      </Show>
      <Show
        when={
          JSON.stringify(rules().rubric) !==
          JSON.stringify(rules().repository_rubric)
        }
      >
        <Advice title="Rubric at submission" rubric={rules().rubric} />
      </Show>
      <Advice title="Repository rubric" rubric={rules().repository_rubric} />
      <Show when={rev().rules}>
        <h3>Rules at submission</h3>
        <pre>
          {JSON.stringify(
            {
              ...rules(),
              rubric: undefined,
              repository_rubric: undefined,
            },
            null,
            2,
          )}
        </pre>
      </Show>
      <Show when={rev().payload.head.untracked?.length}>
        <h3>Untracked files</h3>
        <pre>{JSON.stringify(rev().payload.head.untracked, null, 2)}</pre>
      </Show>
    </section>
  );
}
export function Flag(props: {
  pressed: boolean;
  toggle: () => void;
  label: string;
  compact?: boolean;
}) {
  return (
    <button
      type="button"
      class="reviewFlag"
      aria-pressed={props.pressed}
      title={props.label}
      aria-label={props.label}
      onClick={props.toggle}
    >
      <Icon name="flag" />
      {!props.compact && props.label}
    </button>
  );
}

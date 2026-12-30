import {
  createEffect,
  createMemo,
  createSignal,
  Index,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { called } from "../api";
import { closes, is, types, writable } from "../commands";
import { Icon } from "../Icon";
import { Markdown } from "../Markdown";
import { fadeOut } from "../motion";
import { Keys } from "../Overlay";
import {
  type Anchor,
  agentName,
  answer,
  describe,
  heldAt,
  moved,
  outsideReview,
  type standing,
  type Thread,
} from "./model";
import { Sign } from "./Sign";

export function Blurb(props: {
  anchor: Anchor;
  rect?: DOMRect;
  thread?: Thread;
  // The code of this draft is not in the snapshot on screen.
  lost?: boolean;
  // The file of this thread is not the one on screen.
  alone?: boolean;
  draft: string;
  // The text of the held comment that the field opened with.
  held?: string;
  hold: boolean;
  canPush: boolean;
  push: boolean;
  // Of the discussion, or of a new comment once it is sent.
  stands: ReturnType<typeof standing>;
  togglePush: (value: boolean, body: string) => void;
  active: boolean;
  // Why nothing can be sent any more.
  ended?: string;
  pending: boolean;
  // It is saved when all files of a very large repository are listed.
  lists: boolean;
  close: () => void;
  change: (body: string) => void;
  send: (body: string) => void;
  discard: () => void;
  state: (resolved: boolean) => void;
  next?: () => void;
  original?: () => void;
}) {
  let box!: HTMLElement, input!: HTMLTextAreaElement, log!: HTMLDivElement;
  const [body, setBody] = createSignal(props.draft);
  const answered = createMemo(() => (props.thread ? answer(props.thread) : -1));
  const initial = props.thread?.comments.length ?? 0;
  const published = () => props.thread?.comments.some((c) => !c.draft);
  const held = () => props.hold || (!!props.thread && !published());
  const label = () => describe(props.anchor);
  const edited = createMemo(() => heldAt(props.thread, props.held));
  const ready = () =>
    props.active &&
    !props.pending &&
    (props.push || (!!body().trim() && body() !== props.held));
  // Of a review that takes no more comments, a draft can still be read,
  // copied and discarded. One that is being written keeps its field.
  const written = props.active || !!props.draft || props.push;
  const submit = () => {
    if (ready()) props.send(body());
  };
  onMount(() => {
    const point = props.rect;
    const position = () => {
      if (point)
        box.style.maxHeight = `min(36rem,calc(100dvh - 16px),max(18rem,${Math.max(point.top, innerHeight - point.bottom) - 22}px))`;
      const left = point?.x ?? (innerWidth - box.offsetWidth) / 2;
      const above = point && point.y > innerHeight / 2;
      const top = point
        ? above
          ? point.y - box.offsetHeight - 12
          : point.bottom + 6
        : (innerHeight - box.offsetHeight) / 2;
      box.style.left = `${Math.max(8, Math.min(left, innerWidth - box.offsetWidth - 8))}px`;
      box.style.top = `${Math.max(8, Math.min(top, innerHeight - box.offsetHeight - 8))}px`;
    };
    position();
    onCleanup(() => fadeOut(box));
    const observer = new ResizeObserver(position);
    observer.observe(box);
    window.addEventListener("resize", position);
    const outside = (e: PointerEvent) => {
      if (
        e.target instanceof Element &&
        !box.contains(e.target) &&
        !e.target.closest(
          "dialog,.feedbackMenu,.feedbackButton,.commandsButton,.messages",
        )
      )
        props.close();
    };
    document.addEventListener("pointerdown", outside, true);
    onCleanup(() => {
      observer.disconnect();
      window.removeEventListener("resize", position);
      document.removeEventListener("pointerdown", outside, true);
    });
    const focus = () => (input ?? box).focus({ preventScroll: true });
    // A control with the focus can go away, for example when an agent resolves the
    // thread. The field takes the focus then, and not when Tab has left the box.
    let last: Element = box;
    box.addEventListener("focusin", (e) => {
      last = e.target as Element;
    });
    const controls = new MutationObserver(() => {
      const now = document.activeElement;
      if (
        (now === document.body || now === last) &&
        (!last.isConnected || last.matches(":disabled"))
      )
        focus();
    });
    controls.observe(box, {
      childList: true,
      subtree: true,
      attributeFilter: ["disabled"],
    });
    // What is typed on the card, or on nothing, goes into the field.
    const typing = (e: KeyboardEvent) => {
      const { target } = e;
      if (!input || !(target instanceof Element) || !types(e)) return;
      const control = box.contains(target) && target !== box;
      if (
        control
          ? writable(target) || e.key === " "
          : target !== box && target !== document.body
      )
        return;
      focus();
      // A dialog can cover the card.
      if (document.activeElement === input) e.stopPropagation();
    };
    window.addEventListener("keydown", typing, true);
    onCleanup(() => {
      controls.disconnect();
      window.removeEventListener("keydown", typing, true);
    });
    focus();
    if (input) input.setSelectionRange(input.value.length, input.value.length);
  });
  createEffect(() => {
    const count = props.thread?.comments.length;
    if (count)
      queueMicrotask(() => {
        if (log) log.scrollTop = log.scrollHeight;
      });
  });
  return (
    <section
      ref={box}
      class="blurb"
      data-area="comments"
      role="dialog"
      tabindex="-1"
      aria-label={props.thread ? "Discussion" : "Comment"}
      onKeyDown={(e) => {
        if (closes(e)) {
          e.preventDefault();
          e.stopPropagation();
          props.close();
        } else if (is(e, "post")) {
          e.preventDefault();
          e.stopPropagation();
          submit();
        }
      }}
    >
      <div class="blurbTitle bar">
        <b class="cut" dir="rtl" title={label()}>
          <bdi dir="ltr">{label()}</bdi>
        </b>
        <Show when={props.next}>
          <button type="button" onClick={() => props.next?.()}>
            Next thread
          </button>
        </Show>
        <button type="button" aria-label="Close" onClick={props.close}>
          <Icon name="close" />
        </button>
      </div>
      <Show when={props.lost}>
        <div class="threadState">
          <span>Outdated</span>
          <Show when={props.anchor}>
            <button type="button" onClick={props.original}>
              Open original
            </button>
          </Show>
        </div>
      </Show>
      <Show when={props.thread}>
        {(t) => (
          <>
            <div class="threadState">
              <Sign kind={props.stands.kind} />
              <strong>{props.stands.text}</strong>
              <Show when={t().state_session}>
                {(session) => (
                  <span class="cut" title={session()}>
                    by {agentName(session()) === session() ? "agent " : ""}
                    <bdi>{agentName(session())}</bdi>
                  </span>
                )}
              </Show>
              <Show when={t().addressed_in}>
                in revision {t().addressed_in}
              </Show>
              {/* It can answer and go on. */}
              <Show when={props.stands.rank !== 1 && t().claimed_by}>
                {(session) => (
                  <span>Still taken by {agentName(session())}</span>
                )}
              </Show>
              <Show when={t().intent}>
                Original label · {t().intent?.replaceAll("_", " ")}
              </Show>
              <Show when={t().outdated}>
                <span>
                  Outdated{t().revision ? ` · Revision ${t().revision}` : ""}
                  {props.alone ? " · Not in this file" : ""}
                </span>
              </Show>
              <Show when={moved(t())}>
                <span>Moved</span>
              </Show>
              <Show when={outsideReview(t())}>
                {(source) =>
                  `Outside the review · ${source().commit?.slice(0, 8) ?? "Working tree"}`
                }
              </Show>
              <Show when={props.original}>
                <button type="button" onClick={props.original}>
                  Open original
                </button>
              </Show>
              <div class="spacer" />
              <Show when={published() && props.active}>
                <Show when={t().state !== "resolved"}>
                  <button type="button" onClick={() => props.state(true)}>
                    Resolve
                  </button>
                </Show>
                <Show when={t().state !== "open"}>
                  <button type="button" onClick={() => props.state(false)}>
                    Reopen
                  </button>
                </Show>
              </Show>
            </div>
            <div ref={log} class="threadLog" aria-live="polite">
              <Show
                when={
                  (t().outdated || outsideReview(t())) && t().original.quote
                }
              >
                <pre>{t().original.quote}</pre>
              </Show>
              <Index each={t().comments}>
                {(comment, i) => (
                  <div class="reply">
                    <b>
                      {comment().by === "agent"
                        ? called(comment().session ?? "")
                        : "You"}
                      {comment().push ? " · Push" : ""}
                      {i === answered() ? " · Answer" : ""}
                      {comment().draft ? " · Held" : ""}
                    </b>
                    <Show when={i !== edited()}>
                      <Show
                        when={
                          !t().comments[0].push &&
                          i >= initial &&
                          comment().by === "agent"
                        }
                        fallback={<Markdown text={comment().body} />}
                      >
                        <details>
                          <summary class="cut">{comment().body}</summary>
                          <Markdown text={comment().body} />
                        </details>
                      </Show>
                    </Show>
                  </div>
                )}
              </Index>
            </div>
          </>
        )}
      </Show>
      <Show when={written}>
        <textarea
          ref={input}
          rows={props.thread ? 2 : 4}
          aria-label={
            edited() >= 0 ? "Held comment" : props.thread ? "Reply" : "Comment"
          }
          placeholder={
            props.thread
              ? "Write a reply…"
              : props.push
                ? "Ask a question (optional)…"
                : "Write a comment…"
          }
          value={body()}
          readOnly={props.pending}
          onInput={(e) => {
            const value = e.currentTarget.value;
            setBody(value);
            props.change(value);
          }}
        />
        <Show when={props.active && !props.thread}>
          <div class="threadState" role="status">
            <Sign kind={props.stands.kind} />
            <span>
              <strong>{props.stands.text}</strong>
              {props.stands.kind === "held"
                ? " until you publish or answer"
                : props.stands.kind === "comment"
                  ? " once you post it"
                  : ""}
            </span>
          </div>
        </Show>
        <Show when={props.held !== undefined && edited() < 0 && !props.ended}>
          <div class="ended" role="status">
            This comment is no longer held. What you write is a reply to it.
          </div>
        </Show>
        <Show when={props.ended}>
          <div class="ended" role="status">
            This review was {props.ended}. Nothing more can be sent to it.
          </div>
        </Show>
        <div class="blurbActions">
          <Show
            when={props.pending && props.lists}
            fallback={
              <span>
                <Keys id="close" first />
                Keep draft
              </span>
            }
          >
            <span role="status">Saving when all files are listed…</span>
          </Show>
          <div class="spacer" />
          <Show when={props.canPush}>
            <label title="Send this code immediately, even while holding other comments">
              <input
                type="checkbox"
                checked={props.push}
                disabled={props.pending}
                onChange={(e) =>
                  props.togglePush(e.currentTarget.checked, body())
                }
              />{" "}
              Push
            </label>
          </Show>
          <Show when={props.active && edited() >= 0}>
            <button
              type="button"
              class="btn"
              disabled={props.pending}
              onClick={props.discard}
            >
              Discard
            </button>
          </Show>
          <button
            type="button"
            class="btn primary"
            disabled={!ready()}
            onClick={submit}
          >
            <Keys id="post" first />
            {props.push
              ? "Send now"
              : edited() >= 0
                ? "Save"
                : held()
                  ? "Hold"
                  : props.thread
                    ? "Reply"
                    : "Post"}
          </button>
        </div>
      </Show>
    </section>
  );
}

// Keep browser pairing and request policy in the same module used by handoff.js.
import { bytes, owner, room, unpaired } from "../public/session.js";
import type { Thread } from "./comments/model";
import type { MarkdownEvent } from "./Markdown";

export class OwnerError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

// How many requests for rows were answered.
export let rowReplies = 0;

export function transient(error: unknown) {
  return (
    error instanceof TypeError ||
    (error instanceof OwnerError && error.status >= 500)
  );
}

export async function request<T>(
  action: string,
  input: object = {},
  signal?: AbortSignal,
): Promise<T> {
  return (await response(action, input, signal)).json();
}

export async function response(
  action: string,
  input: object,
  signal?: AbortSignal,
) {
  const response = await owner(action, input, signal);
  if (action === "file_rows") rowReplies++;
  if (!response.ok) {
    const body = await response.json().catch(() => null);
    throw new OwnerError(
      response.status === 401
        ? unpaired
        : (body?.error?.message ??
            `Cannot complete ${action} (${response.status})`),
      response.status,
    );
  }
  return response;
}
type Outcome = { answer: unknown } | { error: string };
interface Unanswered {
  action: string;
  input: Record<string, unknown>;
  // Its part of the answer to all of them.
  left?: Promise<unknown>;
}
/** The fields that all of them have alike. They are sent once, to leave room for more. */
function alike(all: Unanswered[]) {
  const same = ([key, value]: [string, unknown]) =>
    all.every(
      ({ input }) => JSON.stringify(input[key]) === JSON.stringify(value),
    );
  return Object.fromEntries(Object.entries(all[0].input).filter(same));
}
/** What a choice is about, whatever was chosen. */
function subject({ input }: Unanswered) {
  const { repo, review_id, revision, base_revision, exploration_id } = input;
  const mark = input.mark as { path: string } | undefined;
  return JSON.stringify(
    mark
      ? [review_id, revision, base_revision, exploration_id, mark.path]
      : [repo, review_id, revision, input.item],
  );
}
/**
 * The choices to send with a page that goes away, each with the one that speaks for it:
 * itself, or a later one that replaces it. If the browser does not take them all, those
 * with little to send go first, as most are saved that way. For one entry the newest go
 * first, and nothing older than one that has to stay behind.
 */
function fitting(
  all: Unanswered[],
  left: number,
  size: (choice: Unanswered) => number,
) {
  const subjects = new Map<string, Unanswered[]>();
  for (const choice of [...all].reverse()) {
    const about = subject(choice);
    subjects.set(about, [...(subjects.get(about) ?? []), choice]);
  }
  const speaks = new Map<Unanswered, Unanswered>();
  for (const choices of [...subjects.values()].sort(
    ([a], [b]) => size(a) - size(b),
  )) {
    let whole: Unanswered | undefined;
    for (const choice of choices) {
      if (!whole) {
        const needs = size(choice);
        if (needs > left) break;
        left -= needs;
        if (!choice.input.range) whole = choice;
      }
      speaks.set(choice, whole ?? choice);
    }
  }
  return speaks;
}
// What a person ticks off goes out one after another, with a number of this page. When
// the page goes away, all that has no answer goes out together, in order. It is one
// request, as the browser has six connections, and the daemon leaves out what comes late.
export function inTurn() {
  const page = crypto.randomUUID();
  let turn = 0;
  let last: Promise<unknown> = Promise.resolve();
  const open = new Set<Unanswered>();
  window.addEventListener("pagehide", () => {
    const all = [...open];
    if (all.every(({ left }) => left)) return;
    const shared = alike(all);
    const short = ({ action, input }: Unanswered) => {
      const own = Object.entries(input).filter(([key]) => !(key in shared));
      return { action, input: Object.fromEntries(own) };
    };
    const size = (value: object) => bytes(JSON.stringify(value)) + 1;
    const left = room() - size({ shared, choices: [] });
    const speaks = fitting(all, left, (choice) => size(short(choice)));
    const sent = all.filter((choice) => speaks.get(choice) === choice);
    const choices = sent.map(short);
    const answers = request<Outcome[]>("choices", { shared, choices });
    for (const choice of all) {
      const by = speaks.get(choice);
      choice.left = answers.then((outcomes) => {
        if (!by) throw Error("The page closed before this was saved.");
        const one = outcomes[sent.indexOf(by)];
        if ("error" in one) throw Error(one.error);
        return one.answer;
      });
      // Nobody asks for it if the choice gets an answer of its own.
      choice.left.catch(() => {});
    }
  });
  return {
    send<T>(action: string, input: object) {
      const choice: Unanswered = {
        action,
        input: { ...input, page, turn: ++turn },
      };
      open.add(choice);
      const go = () =>
        choice.left ??
        request(action, choice.input).catch((error) => {
          // The page came back, and the browser had ended this one.
          if (choice.left) return choice.left;
          throw error;
        });
      const answer = last
        .then(go)
        .finally(() => open.delete(choice)) as Promise<T>;
      last = answer.catch(() => {});
      return answer;
    },
    /** When all of them have an answer. */
    done: () => last,
  };
}
export type Interval = [number, number];
export type Side = "head" | "base";
export interface Target {
  path: string;
  lines?: Interval[];
  base_lines?: Interval[];
  // Each checked stop has its own identity, even on a repeated visit to
  // the same lines. Browser history clones the target.
  checked?: { id: string; side: Side };
  missing?: boolean;
  // The ranges whose lines are not in this version, head ranges first. They have
  // their old numbers.
  gone?: number[];
}
/** Whether these lines are in the target. All of a file is in one without lines. */
export function covers(target: Target, side: Side, [first, last]: Interval) {
  const { lines = [], base_lines = [] } = target;
  if (!lines.length && !base_lines.length) return true;
  return (side === "base" ? base_lines : lines).some(
    ([a, b]) => a <= first && last <= b,
  );
}
export interface Item {
  id: string;
  section?: string;
  added_by?: { by: "agent" | "human"; session?: string };
  note: string;
  // The note's document without code colours. Absent past the list's allowance.
  note_events?: MarkdownEvent[];
  target: Target;
}
export interface Choice {
  id: string;
  label: string;
  detail?: string;
}
export interface Answer {
  revision: number;
  agent_session?: string;
  // Null when the reader finished without choosing one.
  option: Choice | null;
  note: string | null;
  answered_at: number;
}
export interface Entry {
  flagged: boolean;
  // The latest revision was opened, in any window.
  opened: boolean;
  review: {
    id: string;
    scope: string;
    title: string;
    agent: string;
    session: string;
    mode: "blocking" | "non_blocking";
    status: "pending" | "closed" | "withdrawn" | "responded";
    latest_revision: number;
    response: Answer | null;
    items: { read: number; unread: number };
    updated: number;
  };
  held: { response: Answer; flag: boolean; due: number | null } | null;
  new_activity: boolean;
  hold_comments: boolean;
}
export interface Inbox {
  queue: Entry[];
  history: Entry[];
  repositories: string[];
}
interface Snapshot {
  compare?: "direct" | "merge_base";
  requested_commit?: string;
  live?: boolean;
  // The files that it has, while all are being listed.
  partial?: string[];
  // The one that is checked out in the working tree, if any.
  branch?: string;
  requested: string;
  requested_ref?: string;
  commit: string | null;
  tree: string | null;
  untracked?: string[];
  // The first paths it left out.
  omitted?: string[];
  omitted_count?: number;
}
export type Rubric = string | Record<string, string>;
export interface Revision {
  revision: number;
  title: string;
  why: string;
  summary: string;
  notes_why: string;
  notes: string;
  items: Item[];
  changed: string[];
  options: Choice[];
  repository_options?: boolean;
  blocking_required?: boolean;
  rules: {
    policy?: { require_read: boolean };
    rubric?: Rubric;
    repository_rubric?: Rubric | null;
    [key: string]: unknown;
  } | null;
  warnings: unknown[];
  payload: {
    head: Snapshot;
    base: Snapshot | null;
    stats: { files: number; added?: number; removed?: number } | null;
    policy_notice?: { paths: string[] } | null;
  };
}
export type Checks = Record<string, { at: number; carried: boolean }>;
// The ticked ranges of items that are only partly read, by their position in
// the target's lines (head) or base_lines (base).
export type RangeRef = { side: Side; index: number };
export type Ticks = Record<string, RangeRef[]>;
export interface View {
  held_comments: number;
  entry: Entry;
  revision: Revision;
  checks: Checks;
  partial?: Ticks;
  response: Answer | null;
  answered: Answer | null;
  since: { revision: number; why: string; notes: string }[];
  threads: Thread[];
  pin_pending: boolean;
}
export type Destination = { review_id: string; revision: number };
// Immutable viewer input. A custom comparison can retain its parent review.
export interface Comparison {
  review_id?: string;
  revision?: number;
  base_revision?: number | null;
  exploration_id?: string;
}
export type ListDestination = Destination | { repo: string };
export function checked(checks: Checks, item: Item) {
  return Object.hasOwn(checks, item.id);
}
export function checkItem(
  send: ReturnType<typeof inTurn>["send"],
  destination: ListDestination,
  item: Item,
  read: boolean,
  range?: RangeRef,
) {
  // An older daemon refuses the range action instead of checking the item.
  return send(range ? "check_range" : "check_item", {
    ...destination,
    item: item.id,
    target: item.target,
    range,
    read,
  });
}
export interface ItemRange extends RangeRef {
  first: number;
  last: number;
  read: boolean;
  gone: boolean;
}
/** The target with only the ranges that are in this version. */
export function present(target: Target): Target {
  const { gone, lines, base_lines, ...rest } = target;
  if (!gone?.length) return target;
  const before = lines?.length ?? 0;
  return {
    ...rest,
    lines: lines?.filter((_, i) => !gone.includes(i)),
    base_lines: base_lines?.filter((_, i) => !gone.includes(before + i)),
  };
}
// The ranges to tick one by one. An item with fewer than two has none.
export function itemRanges(
  item: Item,
  checks: Checks,
  partial: Ticks = {},
): ItemRange[] {
  const { lines = [], base_lines = [], missing, gone = [] } = item.target;
  if (missing || lines.length + base_lines.length < 2) return [];
  const all = checked(checks, item);
  // An id can be the name of something every object inherits.
  const ticks = Object.hasOwn(partial, item.id) ? partial[item.id] : [];
  const rows = (side: Side, ranges: Interval[], before = 0) =>
    ranges.map(([first, last], index) => ({
      side,
      index,
      first,
      last,
      read: all || ticks.some((r) => r.side === side && r.index === index),
      gone: gone.includes(before + index),
    }));
  return [...rows("head", lines), ...rows("base", base_lines, lines.length)];
}
export function removeItem(destination: ListDestination, item: Item) {
  return request("remove_own_item", {
    ...destination,
    item: item.id,
    key: crypto.randomUUID(),
  });
}
// One without a name of its own gets a session of 32 random digits.
const madeUp = /^session-[0-9a-f]{32}$/;
/** An agent by its name, if it gave one. */
export const called = (agent: string) =>
  madeUp.test(agent) ? "An agent" : agent;
/** An agent, and its session when that has another name. */
export function by(author: { agent?: string; session?: string } = {}) {
  const [agent, session] = [author.agent, author.session].map((name) =>
    name?.replace(/^(session-[0-9a-f]{8})[0-9a-f]{24}$/, "$1"),
  );
  return agent === session ? agent : `${agent} · ${session}`;
}
export function basename(path: string) {
  return path.split("/").at(-1) || path;
}

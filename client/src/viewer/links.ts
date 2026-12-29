import {
  type Comparison,
  type Interval,
  request,
  response,
  type Side,
  transient,
} from "../api";
import { provisional, sameIndex, settled } from "./index-id";
import type { Page, Query } from "./rows";
import { type CodeTarget, ordered, units } from "./target";

export interface Span {
  line: number;
  columns: Interval;
}
export interface Destination extends Span {
  skipped?: boolean;
  path: string;
  changed: boolean;
  signature?: string;
  excerpt?: string;
  kind?: string;
  container?: string;
}
export const badges = {
  scip: "Definition",
  scip_uses: "Where used",
  scoped: "Scoped",
  resolved: "Resolved",
  best_matches: "Best matches",
  syntactic: "Possible uses",
  external: "External",
};
export type Badge = keyof typeof badges;
export type Answer =
  | { kind: "jump"; badge: Badge; target: Destination }
  | {
      kind: "matches";
      badge: Badge;
      targets: Destination[];
      truncated: boolean;
      /** Streamed lists hold the first choices of `total`. */
      preview?: boolean;
      total?: number;
    }
  | {
      kind: "outside";
      path: string | null;
      line: number | null;
      statement: string;
      reference?: string;
    }
  | {
      kind: "external";
      origin: string;
      signature?: string | null;
      /** Its package is in this repository. */
      saved?: boolean;
    }
  | { kind: "none" | "name_only" };
export interface Lookup {
  answer: Answer;
  attachment: string | null;
  columns?: Interval | null;
  pending: boolean;
  incomplete: boolean;
  /** Of a method that the index has no place for. */
  type?: Destination | null;
}
export interface Link extends Span {
  doc?: number;
  documentation?: string;
  answer: Answer;
  provisional?: boolean;
  unavailable?: boolean;
  /** A file the index could not read may change this answer. */
  incomplete?: boolean;
}
type EncodedLink = Omit<Link, "answer"> & {
  answer: Answer | { kind: "candidates"; id: number };
};
interface Batch {
  docs?: string[];
  scip?: boolean;
  attachment: string | null;
  links: Link[];
  next: number | null;
  pending: boolean;
  incomplete: boolean;
  /** Why the parser's index has no names for this file. */
  left_out: string | null;
}
// Indices are local to this page. Resolve them before merging pages.
type Encoded = Omit<Batch, "links"> & {
  links: EncodedLink[];
  candidates?: Answer[];
};
// An export may omit a local definition. Only an actual attached
// destination is final before the parser has checked the saved tree.
export function attachedDefinition(answer: Answer) {
  return "badge" in answer && answer.badge === "scip";
}
function attach(batch: Encoded): Batch {
  for (const link of batch.links) {
    if (link.answer.kind === "candidates")
      link.answer = batch.candidates?.[link.answer.id] ?? { kind: "none" };
    if (batch.pending && !attachedDefinition(link.answer))
      link.provisional = true;
    if (
      (batch.pending || batch.incomplete || link.incomplete) &&
      link.answer.kind === "outside"
    )
      link.answer.reference = undefined;
    if (link.doc !== undefined) link.documentation = batch.docs?.[link.doc];
  }
  return {
    links: batch.links as Link[],
    attachment: batch.attachment,
    pending: batch.pending,
    incomplete: batch.incomplete,
    left_out: batch.left_out,
    next: batch.next,
    scip: batch.scip,
  };
}
type Answers = Record<Side, Batch | null>;

export function subject({
  review_id,
  revision,
  base_revision,
  exploration_id,
}: Comparison): Comparison {
  return { review_id, revision, base_revision, exploration_id };
}

// Decode complete records, including a split multibyte character or two
// records delivered together. Never await links before returning the rows.
export async function* records(body: NonNullable<Response["body"]>) {
  const reader = body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = "";
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) return;
      const parts = (buffer + value).split("\n");
      buffer = parts.pop() ?? "";
      for (const record of parts) yield JSON.parse(record);
    }
  } finally {
    await reader.cancel().catch(() => {});
  }
}

export class FileLinks {
  private answers?: Answers;
  private updated?: (refresh?: boolean) => void;
  private active?: AbortController;
  private tail?: AbortController;
  private failed = new Map<Side, unknown>();
  private version = 0;
  private waiting = new Set<() => void>();
  private priority: Partial<Record<Side, () => void>> = {};
  private readonly published: Partial<Record<Side, string | null>> = {};
  private input?: Query;
  private page?: Page;
  private checking?: AbortSignal;
  attachmentChanged?: (side: Side, id: string | null) => void;

  attachment(side: Side) {
    return this.published[side];
  }

  // Reads the links again if they are from an old index. While that index is
  // being built again this isn't known, and the server may no longer know which
  // one the page holds. So ask until it is ready, but only while the page has
  // the focus, which one page at most can have. The server takes this as a
  // question of the person and builds the index for it first. A page that
  // loses the focus checks when it has it again.
  async check() {
    const { input, version } = this;
    const signal = this.active?.signal;
    if (!input || !signal || signal.aborted || this.checking === signal) return;
    this.checking = signal;
    try {
      for (let delay = 250; ; delay = Math.min(1500, delay * 2)) {
        const ids = await request<Record<Side, string | null>>(
          "navigation",
          {
            ...subject(input),
            path: input.path,
            side: "head",
            action: "attachments",
          },
          signal,
        );
        if (signal.aborted || this.version !== version) return;
        let wait = false;
        for (const side of ["head", "base"] as const) {
          const held = this.published[side];
          const id = ids[side];
          if (held === undefined) continue;
          // Links of an index that was being built can be old too, if reading
          // them failed before it was ready.
          if (!sameIndex(held, id) || settled(held, id) !== held) {
            this.invalidate();
            return;
          }
          wait ||= this.unsettled(side, id);
        }
        if (!wait) return;
        await new Promise((resolve) => setTimeout(resolve, delay));
        if (!document.hasFocus()) return;
      }
    } finally {
      if (this.checking === signal) this.checking = undefined;
    }
  }

  /** The page holds links of a finished index, and `id` can become another. */
  private unsettled(side: Side, id: string | null) {
    return provisional(id) && !provisional(this.published[side]);
  }

  /** Any other answer can be the first to show that the index was dropped. */
  answered(side: Side, id: string | null) {
    if (this.unsettled(side, id)) this.check().catch(() => {});
  }

  invalidate() {
    this.version++;
    this.answers = { head: null, base: null };
    this.updated?.(true);
  }

  private notify(refreshed?: Side) {
    // Where used can answer before the first file links arrive. Compare a
    // refresh with the pinned answer even when there is no previous batch.
    for (const side of ["head", "base"] as const) {
      const batch = this.answers?.[side];
      if (!batch) continue;
      const previous = this.published[side];
      const same =
        previous !== undefined && sameIndex(previous, batch.attachment);
      const id = same ? settled(previous, batch.attachment) : batch.attachment;
      this.published[side] = id;
      if (refreshed === side || (previous !== undefined && previous !== id))
        this.attachmentChanged?.(side, batch.attachment);
    }
    for (const resume of this.waiting) resume();
  }

  // A comparison opens as a pair. Wake both pending halves together so
  // switching sides doesn't leave the other file on its old polling timer.
  private prioritize() {
    this.priority.head?.();
    this.priority.base?.();
  }

  async open(input: Query): Promise<Page> {
    const version = this.version;
    const tail = new AbortController();
    const result = await response(
      "file_rows",
      { ...input, limit: 96, marks: true, navigation: true },
      tail.signal,
    );
    if (!result.body) throw Error("Missing file rows");
    const stream = records(result.body);
    const first = await stream.next();
    if (first.done) throw Error("Missing file rows");
    const page: Page = first.value;
    this.tail = tail;
    // Even a buffered, multi-megabyte answer must yield a paint to the page.
    requestAnimationFrame(() =>
      setTimeout(async () => {
        try {
          const answers = (await stream.next()).value;
          if (this.version !== version) return;
          this.answers = {
            head: attach(answers.head),
            base: answers.base && attach(answers.base),
          };
        } catch {
          // A broken tail can be recovered independently of the row cache.
        } finally {
          this.tail = undefined;
          await stream.return();
        }
        if (this.version !== version) return;
        this.answers ??= { head: null, base: null };
        this.updated?.();
      }, 0),
    );
    return page;
  }

  // Only a mounted viewer polls. A prefetched or revisited file already
  // holds its first batch, and resumes any unfinished side on attachment.
  watch(
    input: Query,
    page: Page,
    paint: () => void,
    signal: AbortSignal,
    fail: (error: unknown) => void,
  ) {
    this.input = input;
    this.page = page;
    this.active?.abort();
    let controller: AbortController;
    const start = (refresh = false) => {
      controller?.abort();
      controller = new AbortController();
      this.active = controller;
      const running = controller.signal;
      this.priority = {};
      this.failed.clear();
      if (!this.answers) {
        // Rows may already be usable while the second record is stuck.
        // Give it a head start, then recover both sides once, as for a
        // broken stream. An ordinary move never sends a point request.
        this.priority.head = () => {
          delete this.priority.head;
          setTimeout(() => {
            if (running.aborted || this.answers) return;
            this.tail?.abort();
            this.invalidate();
          }, 500);
        };
        return;
      }
      for (const side of ["head", "base"] as const) {
        if (!page[side].lines) continue;
        const path = side === "head" ? page.path : (page.previous ?? page.path);
        this.finish(subject(input), path, side, paint, running).catch((e) => {
          if (!running.aborted) {
            // A failed continuation doesn't invalidate the finished
            // prefix or any answer from the other side of a comparison.
            this.failed.set(side, e);
            delete this.priority[side];
            paint();
            this.notify();
            fail(e);
          }
        });
      }
      // Install the wake-ups before a stationary hover or queued Go sees
      // a provisional answer, including when the first tail arrives late.
      // Leave the painted links in place while new answers load. A jump
      // already waits for the new batch because invalidate cleared answers.
      if (!refresh) paint();
      this.notify();
    };
    this.updated = start;
    start();
    signal.addEventListener(
      "abort",
      () => {
        controller.abort();
        this.notify();
        if (this.active === controller) this.updated = undefined;
      },
      { once: true },
    );
  }

  private async finish(
    at: Comparison,
    path: string,
    side: Side,
    paint: () => void,
    signal: AbortSignal,
  ) {
    const answers = this.answers;
    if (!answers) return;
    let batch = answers[side];
    let delay = 100;
    let failures = 0;
    // The first hover promotes the already running file lookup, even if it
    // has backed off. Subsequent pointer movement never starts more requests.
    let urgent = false;
    let wake: (() => void) | undefined;
    this.priority[side] = () => {
      urgent = true;
      wake?.();
      delete this.priority[side];
    };
    while (!batch || batch.pending || batch.next !== null) {
      if (batch?.pending) {
        await new Promise<void>((resolve) => {
          const timer = setTimeout(
            resolve,
            urgent ? Math.min(delay, 180) : delay,
          );
          wake = () => {
            clearTimeout(timer);
            resolve();
          };
        });
        wake = undefined;
        delay = Math.min(1500, delay * 2);
      }
      if (signal.aborted) return;
      const first = !batch;
      const offset = batch && !batch.pending ? batch.next : 0;
      let more: Encoded;
      try {
        more = await request<Encoded>(
          "navigation",
          { ...at, action: "links", path, side, offset },
          signal,
        );
        failures = 0;
      } catch (e) {
        if (signal.aborted) return;
        if (!transient(e) || ++failures > 2) throw e;
        await new Promise((resolve) => setTimeout(resolve, failures * 150));
        continue;
      }
      if (signal.aborted) return;
      // The server may evict an idle index between chunks. Restart at
      // zero instead of appending provisional results to a finished prefix.
      if (offset && (more.pending || more.attachment !== batch?.attachment))
        batch = null;
      else {
        const decoded = attach(more);
        if (offset && batch) {
          for (const link of decoded.links) batch.links.push(link);
          decoded.links = batch.links;
        }
        batch = decoded;
      }
      answers[side] = batch;
      paint();
      this.notify(first ? side : undefined);
    }
    if (!signal.aborted) delete this.priority[side];
  }

  // Both the keyboard and the pointer consume the same stream. A semantic
  // answer is ready as soon as it arrives, even on a large, cold snapshot.
  async definition(
    side: Side,
    line: number,
    column: number,
    signal: AbortSignal,
  ): Promise<Lookup | undefined> {
    while (!signal.aborted && this.active && !this.active.signal.aborted) {
      const link = this.at(side, line, column);
      const batch = this.answers?.[side];
      if (link && !link.provisional)
        return {
          answer: link.answer,
          attachment: batch?.attachment ?? null,
          columns: link.columns,
          pending: false,
          incomplete:
            (!!batch?.incomplete || !!link.incomplete) &&
            !attachedDefinition(link.answer),
        };
      if (batch && !batch.pending && batch.next === null)
        return this.leftOut(side)
          ? {
              answer: { kind: "none" },
              attachment: batch.attachment,
              pending: false,
              incomplete: true,
            }
          : undefined;
      if (this.failed.has(side)) throw this.failed.get(side);
      this.prioritize();
      await new Promise<void>((resolve) => {
        const resume = () => {
          this.waiting.delete(resume);
          signal.removeEventListener("abort", resume);
          resolve();
        };
        this.waiting.add(resume);
        signal.addEventListener("abort", resume, { once: true });
      });
    }
  }

  hover(target: CodeTarget): Link | undefined {
    const link = this.occurrence(target);
    if (!link) return;
    this.prioritize();
    return link.provisional && this.failed.has(target.side)
      ? { ...link, unavailable: true }
      : link;
  }

  occurrence(target: CodeTarget): Link | undefined {
    const { side, cell, column } = target;
    const link = this.at(side, cell.line, column);
    if (link) return link;
    // Colours without a grammar say nothing about what is a name.
    if (this.page?.[side].syntax) return;
    const batch = this.answers?.[side];
    const complete = !!batch && !batch.pending && batch.next === null;
    if (complete && !batch.left_out) return;
    // The row can paint before the index has reached the file. Only use
    // identifier tokens here, never infer a destination from their spelling.
    const token = cell.tokens.find(
      ([a, b, kind]) =>
        a <= column &&
        column <= b &&
        /^(function|variable|parameter|method|property|type|constant|constructor|field|module|namespace)(\.|$)/.test(
          kind,
        ),
    );
    if (!token) return;
    return {
      line: cell.line,
      columns: [token[0], token[1]],
      answer: { kind: complete ? "none" : "name_only" },
      provisional: !complete,
      incomplete: complete,
    };
  }

  /** The limit that kept the names of this file out of the index. */
  leftOut(side: Side) {
    return this.answers?.[side]?.left_out;
  }

  loaded(side: Side) {
    return !!this.answers?.[side];
  }

  attached(side: Side) {
    return !!this.answers?.[side]?.scip;
  }

  // The server supplies file order, including names without definitions.
  // Use that order for both pointer hit testing and keyboard navigation.
  private lowerBound(links: Link[], line: number, column: number) {
    let lo = 0,
      hi = links.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1,
        item = links[mid];
      if (item.line < line || (item.line === line && item.columns[1] < column))
        lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  at(side: Side, line: number, column: number) {
    const links = this.answers?.[side]?.links;
    if (!links) return;
    const link = links[this.lowerBound(links, line, column)];
    if (link?.line === line && link.columns[0] <= column) return link;
  }

  names(side: Side, line: number) {
    const links = this.answers?.[side]?.links;
    if (!links) return [];
    const start = this.lowerBound(links, line, 1);
    return links.slice(start, this.lowerBound(links, line + 1, 1));
  }

  name(target: CodeTarget) {
    const { side, cell, selection } = target;
    let column = target.column;
    let selected: Interval | undefined;
    if (selection && !selection.whole) {
      const [first, last] = ordered(selection);
      if (first.row === last.row && first.side === last.side) {
        const link = this.at(side, cell.line, first.column);
        if (
          link
            ? link.columns[0] === first.column &&
              link.columns[1] + 1 === last.column
            : /^[\p{ID_Start}_$][\p{ID_Continue}$]*$/u.test(
                cell.text.slice(
                  units(cell.text, first.column),
                  units(cell.text, last.column),
                ),
              )
        ) {
          column = first.column;
          selected = [first.column, last.column - 1];
        }
      }
    }
    const link = this.at(side, cell.line, column);
    const batch = this.answers?.[side];
    return {
      link,
      column,
      selected,
      pending: batch?.pending,
      incomplete: batch?.incomplete || link?.incomplete,
      complete: batch && !batch.pending && batch.next === null,
    };
  }
}

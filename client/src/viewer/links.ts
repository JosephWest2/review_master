import {
  type Comparison,
  type Interval,
  request,
  response,
  type Side,
} from "../api";
import type { Page, Query } from "./rows";
import { type CodeTarget, ordered, units } from "./target";

export interface Span {
  line: number;
  columns: Interval;
}
export interface Destination extends Span {
  path: string;
  changed: boolean;
  signature?: string;
  container?: string;
}
export const badges = {
  scoped: "Scoped",
  resolved: "Resolved",
  best_matches: "Best matches",
  syntactic: "Syntactic uses",
};
export type Badge = keyof typeof badges;
export type Answer =
  | { kind: "jump"; badge: Badge; target: Destination }
  | {
      kind: "matches";
      badge: Badge;
      targets: Destination[];
      truncated: boolean;
    }
  | {
      kind: "outside";
      path: string | null;
      line: number | null;
      statement: string;
      reference?: string;
    }
  | { kind: "none" | "name_only" };
export interface Lookup {
  answer: Answer;
  columns?: Interval | null;
  pending: boolean;
  incomplete: boolean;
}
export interface Link extends Span {
  doc?: number;
  documentation?: string;
  answer: Answer;
}
interface Batch {
  docs?: string[];
  links: Link[];
  next: number | null;
  pending: boolean;
  incomplete: boolean;
}
// Indices are local to this page. Resolve them before merging pages.
function attach(batch: Batch | null) {
  if (!batch) return;
  if (batch.pending || batch.incomplete)
    for (const { answer } of batch.links)
      if (answer.kind === "outside") answer.reference = undefined;
  if (!batch.docs?.length) return;
  for (const link of batch.links)
    if (link.doc !== undefined) link.documentation = batch.docs[link.doc];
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
async function* records(body: NonNullable<Response["body"]>) {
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
  private updated?: () => void;
  private active?: AbortController;

  async open(input: Query, signal?: AbortSignal): Promise<Page> {
    const result = await response(
      "file_rows",
      {
        ...input,
        limit: 96,
        marks: true,
        navigation: true,
      },
      signal,
    );
    if (!result.body) throw Error("Missing file rows");
    const stream = records(result.body);
    const first = await stream.next();
    if (first.done) throw Error("Missing file rows");
    const page: Page = first.value;
    // Even a buffered, multi-megabyte answer must yield a paint to the page.
    requestAnimationFrame(() =>
      setTimeout(async () => {
        try {
          const answers: Answers = (await stream.next()).value;
          attach(answers.head);
          attach(answers.base);
          this.answers = answers;
        } catch {
          // A broken tail can be recovered independently of the row cache.
        } finally {
          await stream.return();
        }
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
    const controller = new AbortController();
    this.active?.abort();
    this.active = controller;
    const start = () => {
      paint();
      for (const side of ["head", "base"] as const) {
        if (!page[side].lines) continue;
        const path = side === "head" ? page.path : (page.previous ?? page.path);
        this.finish(subject(input), path, side, paint, controller.signal).catch(
          (e) => {
            if (!controller.signal.aborted) fail(e);
          },
        );
      }
    };
    this.updated = start;
    if (this.answers) start();
    signal.addEventListener(
      "abort",
      () => {
        controller.abort();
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
    while (!batch || batch.pending || batch.next !== null) {
      if (batch?.pending) {
        await new Promise((resolve) => setTimeout(resolve, delay));
        delay = Math.min(1500, delay * 2);
      }
      if (signal.aborted) return;
      const offset = batch && !batch.pending ? batch.next : 0;
      const more = await request<Batch>(
        "navigation",
        { ...at, action: "links", path, side, offset },
        signal,
      );
      if (signal.aborted) return;
      // The server may evict an idle index between chunks. Restart at
      // zero instead of appending provisional results to a finished prefix.
      if (offset && more.pending) batch = null;
      else {
        attach(more);
        if (offset && batch) {
          for (const link of more.links) batch.links.push(link);
          more.links = batch.links;
        }
        batch = more;
      }
      answers[side] = batch;
      paint();
    }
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
      incomplete: batch?.incomplete,
      complete: batch && !batch.pending && batch.next === null,
    };
  }
}

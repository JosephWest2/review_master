import type { FileInfo } from "./viewer/rows";

export function candidate({ path, status }: FileInfo) {
  // Keep native string searches for ASCII. Otherwise each position is one
  // code point, including when lowercasing would expand it (İ becomes i + dot).
  const chars = /^\p{ASCII}*$/u.test(path) ? path : Array.from(path);
  const lower =
    typeof chars === "string"
      ? chars.toLowerCase()
      : chars.map((ch) => (ch === "İ" ? "i" : ch.toLowerCase()));
  return {
    path,
    status,
    chars,
    lower,
    base: chars.lastIndexOf("/") + 1,
  };
}
export type File = ReturnType<typeof candidate>;

// A match counts for more at the start of a word.
function start(prev: string, ch: string) {
  if (/\s/.test(prev)) return 10;
  if (prev === "/") return 9;
  if (/[^\p{L}\p{N}]/u.test(prev)) return 8;
  const word = /[a-z]/.test(prev) && /[A-Z]/.test(ch);
  return word || (!/\d/.test(prev) && /\d/.test(ch)) ? 7 : 0;
}
// Each pair of ASCII characters is worked out once. Holding the answers with the
// paths would take several times the memory of the paths.
const starts = new Int8Array(128 * 128).fill(-1);
function bonusAt(chars: string | string[], at: number) {
  if (!at) return 10;
  if (typeof chars !== "string") return start(chars[at - 1], chars[at]);
  const pair = chars.charCodeAt(at - 1) * 128 + chars.charCodeAt(at);
  if (starts[pair] < 0) starts[pair] = start(chars[at - 1], chars[at]);
  return starts[pair];
}

function term(raw: string) {
  const exclude = raw.startsWith("!") && raw.length > 1;
  if (exclude) raw = raw.slice(1);
  const prefix = raw.startsWith("^") && raw.length > 1;
  const exact = raw.startsWith("'") && raw.length > 1;
  if (prefix || exact) raw = raw.slice(1);
  const suffix = raw.endsWith("$") && raw.length > 1 && !exact;
  const word = suffix ? raw.slice(0, -1) : raw;
  return {
    word: Array.from(word),
    raw: word,
    sensitive: word !== word.toLowerCase(),
    prefix,
    suffix,
    exclude,
    literal: prefix || suffix || exact || exclude,
  };
}

interface Hit {
  at: number;
  score: number;
  run: number;
  prev?: Hit;
}

// One row per query letter, one cell per occurrence. Keep the best earlier
// gap open as we scan, so each row takes at most one pass over the path.
function best(file: File, t: ReturnType<typeof term>) {
  const path = t.sensitive ? file.chars : file.lower;
  const word = t.word;
  if (t.literal && typeof path === "string") {
    if (!path.includes(t.raw)) return;
  } else {
    let i = -1;
    for (let j = 0; j < word.length; j++) {
      i = path.indexOf(word[j], i + 1);
      if (i < 0) return;
    }
  }
  let row: Hit[] = [];
  let winner: Hit | undefined;
  for (let j = 0; j < word.length; j++) {
    const next: Hit[] = [];
    let k = 0,
      gap: Hit | undefined;
    winner = undefined;
    for (
      let at = path.indexOf(word[j], j);
      at >= 0;
      at = path.indexOf(word[j], at + 1)
    ) {
      if (t.prefix && at !== j) break;
      if (t.suffix && at !== path.length - word.length + j) continue;
      while (k < row.length && row[k].at < at - 1) {
        const h = row[k++];
        if (!gap || h.score + h.at > gap.score + gap.at) gap = h;
      }
      const bonus = bonusAt(file.chars, at);
      let prev: Hit | undefined,
        run = bonus;
      let score = 16 + 2 * bonus + Number(at >= file.base) * 4;
      if (j) {
        prev = t.literal ? undefined : gap;
        score = prev
          ? prev.score + 16 + bonus - 3 - (at - prev.at - 2)
          : -Infinity;
        const adjacent = row[k];
        if (adjacent?.at === at - 1) {
          const start =
            bonus >= 8 && bonus > adjacent.run ? bonus : adjacent.run;
          const consecutive = adjacent.score + 16 + Math.max(4, start, bonus);
          if (consecutive >= score) {
            score = consecutive;
            run = start;
            prev = adjacent;
          }
        }
        if (!prev) continue;
      }
      const hit = { at, score, run, prev };
      if (j + 1 < word.length) next.push(hit);
      if (!winner || score > winner.score) winner = hit;
    }
    if (!winner) return;
    row = next;
  }
  return winner;
}

export function find(files: File[], query: string, selected?: File) {
  const terms = query.trim().split(/\s+/).filter(Boolean).map(term);
  function score(file: File, marks?: Set<number>) {
    let total = file.status ? 1 : 0;
    for (const t of terms) {
      let hit = best(file, t);
      if (t.exclude ? hit : !hit) return;
      if (hit) total += hit.score;
      while (marks && hit) {
        marks.add(hit.at);
        hit = hit.prev;
      }
    }
    return total;
  }
  const results = [];
  for (const file of files) {
    const rank = score(file);
    if (rank !== undefined) results.push({ file, rank });
  }
  results.sort(
    (a, b) =>
      Number(a.file.status === "Deleted") -
        Number(b.file.status === "Deleted") ||
      b.rank - a.rank ||
      a.file.path.length - b.file.path.length,
  );
  const shown = results.slice(0, 100).map((m) => m.file);
  if (selected && !shown.includes(selected)) shown[99] = selected;
  return shown.map((file) => {
    const marks = new Set<number>();
    score(file, marks);
    return { file, marks };
  });
}

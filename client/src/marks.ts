import { batch, createEffect, createSignal, untrack } from "solid-js";
import { type Comparison, request } from "./api";
import { sameSnapshot } from "./locations";

export interface Marks {
  read: Set<string>;
  // How many files the comparison changes.
  total?: number;
}
interface Known extends Marks {
  at: Comparison;
  of: string;
  version: number;
}
interface Reply {
  files: string[];
  total: number;
  // Counts the changes to all marks, in one run of the daemon.
  version: number;
}

// The changed files that a person has read, for the comparison on screen and the one
// in the explorer. The daemon knows a change by its contents, so each version of a
// working tree is asked for again.
export function fileMarks(
  // None until the code is on screen.
  shown: () => Comparison[],
  // What was chosen to look at, which stays while the working tree changes.
  chosen: () => string,
) {
  const [all, setAll] = createSignal<Known[]>([]);
  // They show at once, and go out one after another.
  const [writes, setWrites] = createSignal<
    { at: Comparison; path: string; read: boolean }[]
  >([]);
  let saving: Promise<unknown> = Promise.resolve();
  let heard = 0;
  const asking = new Set<string>();

  const known = (at: Comparison) =>
    all().find((marks) => sameSnapshot(marks.at, at));
  function take(at: Comparison, of: string, reply: Reply) {
    // A mark was set since it was asked for.
    if (reply.version < (untrack(() => known(at))?.version ?? 0)) return;
    const next = {
      ...{ at, of, total: reply.total, version: reply.version },
      read: new Set(reply.files),
    };
    // The last comparisons, of which two can be on screen.
    setAll((all) => [
      next,
      ...all.filter((marks) => !sameSnapshot(marks.at, at)).slice(0, 3),
    ]);
  }
  async function load(at: Comparison) {
    const key = JSON.stringify(at);
    if (asking.has(key)) return;
    asking.add(key);
    const of = untrack(chosen);
    let missed = false;
    try {
      const reply = await request<Reply>("read_files", at);
      missed = reply.version < heard;
      take(at, of, reply);
    } catch {
      // The files stay without marks. Setting one says what is wrong.
    } finally {
      asking.delete(key);
    }
    // Not at once, in case it is another run of the daemon, which will be heard of.
    if (missed) setTimeout(() => void load(at), 100);
  }
  createEffect(() => {
    for (const at of shown()) if (!untrack(() => known(at))) void load(at);
  });

  /** Those of a comparison. With `earlier`, those of its last version until they are there. */
  function marks(at: Comparison, earlier = false): Marks {
    const found =
      known(at) ??
      (earlier ? all().find((marks) => marks.of === chosen()) : undefined);
    const read = new Set(found?.read);
    for (const write of writes())
      if (sameSnapshot(write.at, at))
        if (write.read) read.add(write.path);
        else read.delete(write.path);
    return { read, total: found?.total };
  }
  async function mark(at: Comparison, path: string, read: boolean) {
    const write = { at, path, read };
    const of = chosen();
    setWrites((all) => [...all, write]);
    const save = saving.then(() =>
      request<Reply>("read_files", { ...at, mark: { path, read } }),
    );
    saving = save.catch(() => {});
    const done = () => setWrites((all) => all.filter((w) => w !== write));
    try {
      const reply = await save;
      batch(() => {
        take(at, of, reply);
        done();
      });
    } finally {
      done();
    }
  }
  /** Another window, or this one, set a mark. A lost connection can hide some. */
  function changed(version: number, lost: boolean) {
    if (!lost && version <= heard) return;
    heard = version;
    // Another run of the daemon counts from the start.
    if (lost) setAll((all) => all.map((marks) => ({ ...marks, version: 0 })));
    const now = shown();
    const here = (marks: Known) => now.some((at) => sameSnapshot(at, marks.at));
    setAll((all) =>
      all.filter((marks) => marks.version >= version || here(marks)),
    );
    for (const at of now)
      if ((known(at)?.version ?? -1) < version || lost) void load(at);
  }
  return { marks, mark, changed };
}

import assert from "node:assert/strict";
import { test } from "node:test";
import { candidate, find } from "../src/fuzzy.ts";

const paths = [
  "docs/parser-support/rust.md",
  "docs/parser-support.md",
  "crates/server/tests/navigation/rust/crate-root-of-binaries/src/parser/mod.rs",
  "crates/core/tests/review.rs",
  "crates/core/src/reviews.rs",
  "client/src/DefinitionResults.tsx",
  "client/src/Answers.tsx",
  "client/src/Finder.tsx",
  "README.md",
  "docs/README.md",
];
const files = paths.map((path) => candidate({ path, status: null }));
test("file finder ranks paths, combining independent terms", () => {
  for (const [query, first] of [
    ["rust parser", 0],
    ["parser rust", 0],
    ["'review.", 3],
    ["^docs read", 9],
    ["^readme", 8],
    ["^crates/server", 2],
    ["rust mod.rs$", 2],
    ["review !tests", 4],
    ["DR", 5],
    ["dr", 9],
    ["answers", 6],
    ["Answers", 6],
    ["ANSWERS", undefined],
    ["readme", 8],
    ["!docs parser", 2],
    ["fndr", 7],
    ["'fndr", undefined],
    ["^src", undefined],
    ["tsx$", 7],
    ["src", 7],
    ["ts$", undefined],
    // A letter after a slash counts for more than one after another mark.
    ["ca", 6],
    // The p after the best a, in `src/parser`, not after the first one.
    ["apm", 2],
    // Letters that occur only apart do not exclude a file.
    ["review !rvw", 4],
  ])
    assert.equal(find(files, query)[0]?.file.path, paths[first], query);
});
test("the best run is marked even after an earlier scattered match", () => {
  const [result] = find(
    [
      candidate({
        path: "crates/server/tests/navigation/go/package-name-from-path/go-lib/lib.go",
      }),
    ],
    "lib",
  );
  assert.deepEqual(
    [...result.marks].sort((a, b) => a - b),
    [64, 65, 66],
  );
});
test("a changed file wins a near tie but loses to a better run", () => {
  const changed = candidate({ path: "docs/README.md", status: "Added" });
  const list = [...files.slice(0, -1), changed];
  assert.equal(find(list, "")[0].file, changed);
  assert.equal(find(list, "read")[0].file.path, "README.md");
  assert.equal(find(list, "md$")[0].file, changed);
});

test("prefer the file name and retain an arrow selection past the visible limit", () => {
  const folder = candidate({
    path: "crates/server/tests/navigation/js/reexport/lib/a.ts",
  });
  const name = candidate({
    path: "crates/server/tests/navigation/js/untracked-writes/lib.js",
  });
  assert.equal(find([folder, name], "lib")[0].file, name);
  const page = Array.from({ length: 100 }, (_, i) =>
    candidate({ path: `lib${i}.js` }),
  );
  const shown = find([folder, ...page], "lib", folder);
  assert.equal(shown.length, 100);
  assert.equal(shown.at(-1).file, folder);
});

test("runs, word starts and literal terms choose different occurrences", () => {
  const list = [
    "crates/git/src/lib.rs",
    "crates/server/src/navigation/rust_sources.rs",
    "client/src/DefinitionResults.tsx",
    "client/src/DefinitionResults.tsx".toLowerCase(),
  ].map((path) => candidate({ path }));
  assert.equal(find(list, "rs")[0].file, list[0]);
  assert.equal(find([list[3], list[2]], "dr")[0].file, list[2]);
  const stars = candidate({
    path: "crates/server/tests/navigation/python/uncertain-exports/two_stars.py",
  });
  const [{ marks }] = find([stars], "'ts");
  assert.equal(Math.max(...marks) - Math.min(...marks), 1);
});

test("folding and matching preserve whole characters and their positions", () => {
  const file = candidate({ path: "İstanbul.ts" });
  assert.deepEqual(find([file], "^i")[0].marks, new Set([0]));
  assert.deepEqual([...find([file], "s")[0].marks], [1]);
  assert.deepEqual(find([file], "ts$")[0].marks, new Set([9, 10]));
  const emoji = candidate({ path: "😀𐈂.txt" });
  assert.equal(find([emoji], "😂").length, 0);
  assert.deepEqual(find([emoji], "𐈂.")[0].marks, new Set([1, 2]));
});

test("a deleted file comes after the others, however well it matches", () => {
  const list = [
    candidate({ path: "plan.md", status: "Deleted" }),
    candidate({ path: "docs/old/planning-of-meals.md" }),
  ];
  assert.deepEqual(
    find(list, "plan.md").map((m) => m.file.path),
    ["docs/old/planning-of-meals.md", "plan.md"],
  );
});

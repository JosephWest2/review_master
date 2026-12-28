// Where a link in a document leads: a file of the same snapshot, by its path in the
// repository, and a heading or a line in it.
export interface Linked {
  path: string;
  heading?: string;
  line?: number;
}

const decoded = (text: string) => {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
};

// Undefined for one that leads out of the repository. A folder stands for its README.
export function linked(from: string, destination: string): Linked | undefined {
  const [, file = "", hash = ""] =
    /^([^?#]*)(?:\?[^#]*)?(?:#(.*))?$/s.exec(destination) ?? [];
  const heading = decoded(hash);
  const line = /^L(\d+)/.exec(heading)?.[1];
  const place = line ? { line: Number(line) } : heading ? { heading } : {};
  if (!file) return { path: from, ...place };
  const path = file.startsWith("/") ? [] : from.split("/").slice(0, -1);
  for (const part of decoded(file).split("/"))
    if (part === "..") {
      if (path.pop() === undefined) return;
    } else if (part && part !== ".") path.push(part);
  if (!path.length || /(^|\/)\.{0,2}$/.test(file)) path.push("README.md");
  return { path: path.join("/"), ...place };
}

// The name of a heading in links, as GitHub makes it. The second one of a name gets a
// number. `taken` counts those of one document.
export function headingName(text: string, taken: Map<string, number>) {
  const name = text
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{N}\p{Pc}\- ]/gu, "")
    .replaceAll(" ", "-");
  const count = taken.get(name) ?? 0;
  taken.set(name, count + 1);
  return count ? `${name}-${count}` : name;
}

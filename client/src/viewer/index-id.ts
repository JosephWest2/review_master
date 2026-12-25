type Id = string | null | undefined;

// The ids of the attached indexes, then what the parser's index is like.
const parser = /:?(?:pending|failed|without-\w+)$/;
const pending = (id: Id) => !!id?.endsWith("pending");
const attached = (id: Id) => (id ?? "").replace(parser, "");

/**
 * Whether two answers can come from the same index. While the parser's index is
 * being built it can still turn out like any other, so only the attached
 * indexes count then.
 */
export function sameIndex(a: Id, b: Id) {
  if (a === b) return true;
  if (a === undefined || b === undefined) return false;
  return (pending(a) || pending(b)) && attached(a) === attached(b);
}

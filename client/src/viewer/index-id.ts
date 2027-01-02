export type IndexId = string | null | undefined;

// The ids of the attached indexes, then what the parser's index is like.
const parser = /:?(?:pending|failed|without-\w+)$/;
const attached = (id: IndexId) => (id ?? "").replace(parser, "");

/** Whether the attached indexes are the same, whatever the parser left out. */
export const sameAttached = (a: IndexId, b: IndexId) =>
  attached(a) === attached(b);

/** The parser's index is being built and can still turn out like any other. */
export const provisional = (id: IndexId) => !!id?.endsWith("pending");

/**
 * Whether two answers can come from the same index. For a provisional id only
 * the attached indexes count, so compare again when the index is ready.
 */
export function sameIndex(a: IndexId, b: IndexId) {
  if (a === b) return true;
  if (a === undefined || b === undefined) return false;
  return (provisional(a) || provisional(b)) && sameAttached(a, b);
}

/**
 * The id to keep of two for which `sameIndex` holds. Whoever keeps an id has to
 * use this, or two different indexes both match a provisional one.
 */
export const settled = <T extends IndexId>(kept: T, id: T) =>
  provisional(kept) ? id : kept;

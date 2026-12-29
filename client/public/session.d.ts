/** What to do when the daemon does not know this page. */
export const unpaired: string;

export function owner(
  action: string,
  input: object,
  signal?: AbortSignal,
): Promise<Response>;

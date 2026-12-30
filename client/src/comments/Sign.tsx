import type { Kind } from "./model";

// Where a comment stands, as its mark beside the line shows it.
export const Sign = (props: { kind: Kind }) => (
  <i class="sign-of" data-kind={props.kind} aria-hidden="true" />
);

import {
  type Comparison,
  type Interval,
  request,
  type Target,
  type View,
} from "./api";

export interface Exploration
  extends Omit<View, "entry" | "response" | "held_comments" | "pin_pending"> {
  entry?: never;
  held_comments?: never;
  response?: never;
  repo: string;
  target?: Target;
  git: boolean;
  list_id?: string;
  list_title?: string;
}
export type Workspace = View | Exploration;

export interface Capture {
  exploration_id: string;
  changed?: boolean;
  unchanged?: boolean;
  // The repository is so large that each look costs seconds of work.
  large?: boolean;
  // Where the lines that were seen begin now, if those very lines are there.
  seen_at?: number;
  // Why it opened without the comparison that the settings name.
  notice?: string;
}
export function capture(input: {
  repo?: string;
  from?: Comparison;
  restore?: Comparison;
  at?: string;
  compare?: string | null;
  refresh?: boolean;
  watching?: string;
  seen?: Interval;
}) {
  return request<Capture>("explore", input);
}
// The page goes on to a version that a refresh found, and its index is built
// from the one of the version before. Without this it only takes longer.
export function goesOn(from: Comparison, { exploration_id }: Comparison) {
  const follows = exploration_id;
  return request("explore", { from, follows }).catch(() => {});
}
// With the reading list of the repository that is open, or the newest one.
export async function loadView(route: Comparison, list_id?: string) {
  const [review, shot] = await Promise.all([
    route.review_id
      ? request<View>("get_review", {
          review_id: route.review_id,
          revision: route.revision,
          exploration_id: route.exploration_id,
        })
      : undefined,
    route.exploration_id
      ? request<Exploration>("get_exploration", {
          exploration_id: route.exploration_id,
          list_id,
        })
      : undefined,
  ]);
  const view = review ?? shot;
  if (!view || (review && shot && review.entry.review.scope !== shot.repo))
    throw Error("Choose a snapshot of this repository.");
  return { view, shot };
}

// entry: js.imp.export-clause-not-exported
//
// An export list makes a declaration of the module exported, under its own
// name or under the name after `as`.
import { read, limit, save, hidden } from "./store";

export const data = read();
//                  ^ jump read

export const most = limit;
//                  ^ jump limit

export const saved = save();
//                   ^ jump write

// The module declares `hidden` but does not export it. The import cannot
// bind it, so the reader gets the declarations of that name to choose from.
export const secret = hidden();
//                    ^ list hidden, other-hidden

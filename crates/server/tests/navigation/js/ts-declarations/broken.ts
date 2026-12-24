// entry: ts.mem.namespace-members
// A file with a parse error does not show every member.
export enum B { One, Two }
//              ^ def b-one
export const after = B.One + ;
//                     ^ jump b-one; known failure: gets list b-one

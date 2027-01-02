// entry: ts.mem.namespace-members
export namespace N {
//               ^ def n
  export const x = 1;
  //           ^ def x
  const hidden = 2;
  export function f() { return hidden; }
  //              ^ def f
  export namespace Inner { export const y = 1; }
  //                                    ^ def y
}
export abstract class Base {
//                    ^ def base
  abstract go(): void;
  //       ^ def go
  // A member is no bare name, yet the best match for one.
  stop() { return go(); }
  //              ^ list go
  run() { return this.go && this.go(); }
  //                  ^ jump go
  //                             ^ jump go
}
export enum Color { Red }
//                  ^ def red
export class K { static Red = 1; }
//                      ^ def k-red

// A namespace adds members to the class, function or enum of its name.
export class Foo { static s = 1; }
//           ^ def foo
export namespace Foo { export const x = 2; }
//                                  ^ def foo-x
export enum E { A }
//          ^ def e
//              ^ def e-a
export namespace E { export function parse() { return E.A; } }
//                                   ^ def e-parse
//                                                      ^ jump e-a
export namespace Q { export namespace Q { export const x = 1; } }
//                                                     ^ def q-x
export namespace A.B { export const deep = 1; }
export declare namespace Ambient { const k: number; }
//                                       ^ def ambient-k
export enum Order { First = "first" }
//          ^ def order
export namespace Order { export function from(s: string) { return s; } }
// A class's type parameter, not another class's.
export class Box<T> { item?: T; }
//               ^ def box-t
//                           ^ jump box-t
export class Crate<T> { item?: T; }
// A local in a method is no member of the class.
export class Svc { run() { const label = 1; return label; } }
// An inner namespace's member is not the outer one's.
export namespace P { export namespace P { export const y = 2; } }

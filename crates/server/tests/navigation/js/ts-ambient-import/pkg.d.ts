// entry: ts.mem.namespace-members
declare module "pkg" {
  export class C {}
  //           ^ def c
  import { C as Local } from "pkg";
  //       ^ jump c
  export type A = Local;
  //              ^ jump c
}
declare module "different" {
  export class C {}
}
declare module "implicit" {
  class Item {}
  //    ^ def item
}
declare module "explicit" {
  class Item {}
  export {};
}
declare module "runtime" {
  var live: number;
  //  ^ def live
  global { var live: number; }
}
declare module "mixed" {
  export const kept: number;
  //           ^ def kept
  export {};
}

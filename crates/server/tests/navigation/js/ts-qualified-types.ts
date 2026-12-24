// entry: ts.mem.namespace-members
enum E { x }
//   ^ def enum
//       ^ def member
class C<E> { m(a: E.x) { return E.x } }
//                ^ jump enum
//                  ^ jump member
//                              ^ jump enum
type F<T> = T extends infer E ? E.x : never;
//                              ^ jump enum
//                                ^ jump member
interface P { prop: number }
//            ^ def field
declare const Lib: P;
declare namespace Lib { interface prop {} }
//                                ^ def type
const v = Lib.prop;
//            ^ list field
let t: Lib.prop;
//         ^ jump type
namespace M {
  export class Model {}
  //           ^ def model
  export const value = 1;
}
const instance = new M.Model();
//                     ^ jump model
let invalid: M.value;
//             ^ nothing
// From Prisma: the grammar reads this comparison as type arguments.
function half(buf: number[]) { for (let i = 0; i < buf.length >> 1; i++) {} }
//            ^ def buf
//                                                 ^ jump buf

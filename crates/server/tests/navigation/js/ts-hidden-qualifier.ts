// entry: ts.mem.namespace-members
// From @types/google-apps-script. Only a namespace or an enum qualifies a type,
// so the nearer declarations of these names do not hide the namespace.
declare namespace Tasks {
  namespace Schema {
    interface Task { id: 1 }
    //        ^ def task
    interface Tasks { items: Tasks.Schema.Task[] }
    //                                    ^ jump task
  }
}
declare namespace Lists {
  interface Item { id: 1 }
  //        ^ def item
  namespace Aliases { type Lists = 1; let a: Lists.Item; }
  //                                               ^ jump item
  namespace Classes { class Lists { a: Lists.Item } }
  //                                         ^ jump item
  namespace Values { const Lists: 1; let a: Lists.Item; }
  //                                              ^ jump item
  namespace Functions { function Lists(Lists: Lists.Item): Lists.Item; }
  //                                                ^ jump item
  //                                                             ^ jump item
  interface Parameters<Lists> { a: Lists.Item }
  //                                     ^ jump item
  namespace Nested { namespace Lists { interface Item { b: 1 } } let a: Lists.Item; }
  //                                             ^ def nested-item
  //                                                                          ^ jump nested-item
}
// A value read skips an interface or an alias in the same way.
namespace Codes { export const ok = 1; }
//                             ^ def ok
function read() { interface Codes { ok: 2 } return Codes.ok; }
//                                                       ^ jump ok

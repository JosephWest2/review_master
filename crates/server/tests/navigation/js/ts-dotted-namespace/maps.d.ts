// entry: ts.mem.namespace-members
// From @types/google.maps.
declare namespace google.maps {
//                ^ def google
//                       ^ def maps
  interface Landmark { a: 1 }
  //        ^ def landmark
  interface Area { near: google.maps.Landmark; none: google.Landmark }
  //                     ^ jump google
  //                            ^ jump maps
  //                                 ^ jump landmark
  //                                                        ^ nothing
  class Data {}
  //    ^ def data
  interface Layer { Data: google.maps.Data }
  //                                  ^ jump data
}
// From @types/kendo-ui: a plain block and dotted ones share the first name.
declare namespace kendo {
  const version: string;
  //    ^ def version
}
declare namespace kendo.data {
  class Model { id: number }
  //    ^ def model
  namespace schema { type Kind = 1 }
  //                      ^ def kind
}
declare namespace kendo.data.schemas {
  //                         ^ def schemas
  interface Store { model: kendo.data.Model; kind: data.schema.Kind; at: kendo.data.schemas.Place }
  //                                  ^ jump model
  //                                                           ^ jump kind; known failure: gets nothing
  //                                                                                        ^ jump place
  interface Place { b: 1 }
  //        ^ def place
}
declare const text: typeof kendo.version;
//                               ^ jump version

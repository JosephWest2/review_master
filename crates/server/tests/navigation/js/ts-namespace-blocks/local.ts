// entry: ts.mem.namespace-members
// A local of a function in the inner block is no member of the outer one.
namespace App.Models.User {
  //          ^ def app-models
  export function load() {
    const Models = 1;
    return Models;
  }
}
namespace App.Models { export interface Row { a: 1 } export let r: App.Models.Row }
//            ^ def app-models-again
//                                      ^ def row
//                                                                     ^ list app-models, app-models-again
//                                                                            ^ jump row

// entry: go.def.new-expression
//
// The grammar reads another package's constant as a type where only the
// name's declaration tells them apart.
package app

import user_model "example.org/app/user"

var limit = new(user_model.Limit)
//                         ^ jump user-limit

var cell = grid[user_model.Limit][user_model.Limit]
//                         ^ jump user-limit
//                                           ^ jump user-limit

var user = new(user_model.User)
//                        ^ jump user-type

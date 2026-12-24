// entry: go.imp.module-path-from-root-go-mod
package agent

import "ex.org/c/agent/structs"

var limit = structs.DurationToProto(0)
//                  ^ jump root-to-proto

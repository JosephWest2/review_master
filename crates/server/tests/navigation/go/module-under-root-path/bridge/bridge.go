// entry: go.imp.module-path-from-root-go-mod
package bridge

import (
    "ex.org/o/attribute"
    "ex.org/o/sdk/trace"
)

var span = trace.Start()
//               ^ jump start
var kv attribute.KeyValue
//               ^ jump key-value

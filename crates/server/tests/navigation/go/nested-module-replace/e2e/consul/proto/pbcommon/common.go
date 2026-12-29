// entry: go.imp.module-replace-directory
package pbcommon

import (
    "time"

    "ex.org/c/agent/structs"
)

func options(max time.Duration, min uint64) structs.QueryOptions {
    _ = structs.DurationToProto(max)
    //          ^ jump to-proto
    return structs.QueryOptions{
        //         ^ jump query-options
        MaxQueryTime:  max,
        // ^ jump max-time
        MinQueryIndex: min,
        // ^ jump min-index
    }
}

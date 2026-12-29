package structs

import "time"

type QueryOptions struct {
//   ^ def query-options
    MinQueryIndex uint64
//  ^ def min-index
    MaxQueryTime  time.Duration
//  ^ def max-time
}

func DurationToProto(d time.Duration) int64 { return int64(d) }
//   ^ def to-proto

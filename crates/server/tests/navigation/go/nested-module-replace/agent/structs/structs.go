package structs

import "time"

type QueryOptions struct {
    MinQueryIndex uint64
    MaxQueryTime  time.Duration
}

func DurationToProto(d time.Duration) int64 { return int64(d) }
//   ^ def root-to-proto

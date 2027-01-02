// entry: go.def.struct-literal-key
//go:build !windows

package app

type Pair struct{ width int }
//                ^ def pair-width

type Tall struct{ width int }
//                ^ def tall-width

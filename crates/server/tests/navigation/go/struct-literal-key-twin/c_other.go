// entry: go.def.struct-literal-key
//go:build windows

package app

type Wide struct{ width string }
//                ^ def wide-width

type Pair Wide

package archive

type Reader struct{}

type Options struct{ Level int }

type Map[T any] map[string]T

const Raw = 1

func Open(o Options) *Reader { return nil }

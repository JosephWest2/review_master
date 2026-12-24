// entry: go.imp.module-path-from-root-go-mod
package trace

import "ex.org/o/attribute"

type Span struct{ attrs []attribute.KeyValue }
//                                  ^ jump key-value

func Start() Span { return Span{} }
//   ^ def start

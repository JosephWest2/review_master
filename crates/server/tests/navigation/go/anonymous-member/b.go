// entry: go.def.anonymous-struct-field
package m

func use() int { return limit }
//                      ^ jump limit-var

// A parameter list of ten or more names declares only its last nine
// (#470), so `alpha` below has nothing to name but the interface's method.
func ten(alpha, b, c, d, e, f, g, h, i, j int) int { return alpha }
//                                                          ^ nothing

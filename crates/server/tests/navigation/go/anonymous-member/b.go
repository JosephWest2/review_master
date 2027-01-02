// entry: go.def.anonymous-struct-field
package m

func use() int { return limit }
//                      ^ jump limit-var

// In a parameter list of ten or more names, `alpha` is still the parameter,
// not the interface's method.
func ten(alpha, b, c, d, e, f, g, h, i, j int) int { return alpha }
//       ^ def ten-alpha
//                                                          ^ jump ten-alpha

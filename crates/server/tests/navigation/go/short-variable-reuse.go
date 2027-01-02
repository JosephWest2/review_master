// entry: go.def.short-var-redeclaration
//
// `:=` declares only the names that are new in its scope. The others are
// assigned, so they lead to their first declaration.
package shop

func f(int) (int, error) { return 0, nil }

func (own *store) open(name int) (n int, err error) {
//      ^ def receiver
//                        ^ def param
//                                         ^ def result
    val, err := f(name)
    //^ def first
    //     ^ jump result
    b, name := f(val)
    //    ^ jump param
    c, own := b, own
    //   ^ jump receiver
    val, d := c, name
    //^ jump first
    //              ^ jump param
    if e, err := f(d); err != nil {
    //      ^ def head
    //                   ^ jump head
        g, err := f(e)
        //   ^ def block
        return g, err
        //          ^ jump block
    }
    for step, err := f(val); err == nil; {
    //     ^ def loop
        step, x := step, err
        // ^ def body
        //            ^ jump loop
        _, _ = step, x
        //        ^ jump body
    }
    h := func(val int) error {
    //          ^ def literal
        x, val := val, err
        //   ^ jump literal
        //               ^ jump result
        y, err := f(x + val)
        //   ^ def closure
        _ = y
        return err
        //       ^ jump closure
    }
    var late error
    //     ^ def late
    k, late := f(val)
    //    ^ jump late
    _, _, _ = h, k, late
    //                 ^ jump late
    return val, err
    //            ^ jump result
}

type store struct{}

func cases(v any, in chan int, n int) {
    switch n, err := f(n); {
    //          ^ def switch
    case n > 0:
        m, err := f(n)
        //   ^ def clause
        l, err := f(m)
        //   ^ jump clause
        _, _ = l, err
        //          ^ jump clause
    default:
        _ = err
    }
    switch v := v.(type) {
    //     ^ def alias
    case int:
        o, v := f(v)
        // ^ jump alias
        _, _ = o, v
        //        ^ jump alias
    case string:
        if v, err := f(n); err != nil {
        // ^ def last
            p, v := v, err
            // ^ def nested
            //      ^ jump last
            _, _ = p, v
            //        ^ jump nested
        }
    }
    select {
    case v, ok := <-in:
    //       ^ def ok
        q, ok := v, ok
        //  ^ jump ok
        _, _ = q, ok
        //         ^ jump ok
    }
}

func assigns(xs map[int]int, in chan int) (last int) {
    //                                     ^ def last-result
    var k, v int
    //  ^ def range-key
    //     ^ def range-value
    for k, v = range xs {
    //  ^ jump range-key
    //     ^ jump range-value
    }
    for last = range in {
    //  ^ jump last-result
        _ = last
        //  ^ jump last-result
    }
    select {
    case v = <-in:
    //   ^ jump range-value
        _ = v
        //  ^ jump range-value
    case w, ok := <-in:
    //      ^ def labeled
    again:
        n, ok := w, ok
        // ^ jump labeled
        _, _ = n, ok
        //        ^ jump labeled
        goto again
    }
    return k
    //     ^ jump range-key
}

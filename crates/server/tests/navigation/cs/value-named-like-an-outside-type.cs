// entry: cs.def.value-named-like-an-outside-type
//
// With no type of the name in the tree, a value named like its type is read
// as the value, which is wrong before a static member of a type outside.
using System;

class Timer {
    TimeSpan TimeSpan;
    //       ^ def time
    bool Idle() => TimeSpan == TimeSpan.Zero;
    //              ^ jump time
    //                         ^ nothing; known failure: gets jump time
}

// entry: cs.def.value-named-like-an-outside-type-unseen
//
// Where the tree writes the access only beside a value of the name, nothing
// shows that the member is reached through the type.
using System;

class Span {
    TimeSpan TimeSpan;
    //       ^ def span-time
    bool Longest() => TimeSpan == TimeSpan.MaxValue;
    //                            ^ nothing; known failure: gets jump span-time
}

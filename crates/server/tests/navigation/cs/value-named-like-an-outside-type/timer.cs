// entry: cs.def.value-named-like-an-outside-type
//
// A value named like a type the tree lacks, with the type written as its
// name, is the type before a member the tree also reaches through the type's
// name where no value of the name is in scope (clock.cs). Before any other
// member it stays the value.
using System;
using System.Net.Http;
using System.Threading.Tasks;

class Timer {
    TimeSpan TimeSpan;
    //       ^ def time
    bool Idle() => TimeSpan == TimeSpan.Zero;
    //             ^ jump time
    //                         ^ nothing
    double Seconds() => TimeSpan.TotalSeconds;
    //                  ^ jump time
    double Hours() => TimeSpan.TotalHours;
    //                ^ jump time

    // An initializer, nameof, a parameter (clock.cs), an inherited property
    // and code past a parse error (fetcher.cs) are no sign of the type.
    HttpClient HttpClient;
    //         ^ def client
    TimeSpan Wait() => HttpClient.Timeout;
    //                 ^ jump client
    Uri Base() => HttpClient.BaseAddress;
    //            ^ jump client
    void Reset() => HttpClient.DefaultRequestHeaders.Clear();
    //              ^ jump client
    void Cancel() => HttpClient.CancelPendingRequests();
    //               ^ jump client
    QueryAsserter QueryAsserter;
    //            ^ def asserter
    Task Check(bool flag) => QueryAsserter.AssertQuery(flag);
    //                        ^ jump asserter

    // A qualified type may not be the one its simple name reaches here.
    Contoso.Units.Duration Duration;
    //                     ^ def duration
    bool Off() => Duration == Duration.Zero;
    //                        ^ jump duration
}

record Delay(TimeSpan TimeSpan) {
    //                ^ def delay-time
    bool None() => TimeSpan == TimeSpan.Zero;
    //             ^ jump delay-time
    //                         ^ nothing
}

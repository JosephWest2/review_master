using System.Linq;
using System.Net.Http;
using System.Threading.Tasks;

abstract class QueryTestBase {
    protected QueryAsserter QueryAsserter { get; } = new();
}

// The grammar misreads the `async` argument; the inherited property is still
// the value it names.
abstract class FilteredQueryTestBase : QueryTestBase {
    public Task AssertFilteredQuery(bool async) => QueryAsserter.AssertQuery(async);
}

// The query ends the class early for the grammar, so `Reset` reads as code
// outside any type, where the inherited property is not seen.
class Fetcher : Remote {
    public virtual Task Join_with_skip_navigation(bool async)
        => AssertQuery(
            async,
            ss => from t in ss.Set<EntityTwo>()
                  join s in ss.Set<EntityTwo>()
                      on t.Id equals s.SelfSkipSharedRight.OrderBy(e => e.Id).FirstOrDefault()!.Id
                  select new { t, s },
            elementSorter: e => (e.t.Id, e.s.Id),
            elementAsserter: (e, a) =>
            {
                AssertEqual(e.t, a.t);
                AssertEqual(e.s, a.s);
            });

    void Reset() => HttpClient.DefaultRequestHeaders.Clear();
}

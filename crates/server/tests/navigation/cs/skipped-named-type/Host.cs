// entry: cs.mem.named-type-access
//
// A skipped part of the enclosing type may add a base whose member hides the
// type, and a skipped `global using` may import a namesake.
namespace Shop {
  public partial class Host {
    int Run() => Counter.Total;
//                       ^ list total, gtotal
    int Gears() => Gear.Teeth;
//                      ^ list teeth, teeth2
  }
}

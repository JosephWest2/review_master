// entry: cs.mem.named-type-access
namespace Bases {
  class Use {
    void Calls() {
      MyTask.Run(() => {});
//           ^ list trun
      Failure.Print("x");
//            ^ list fprint
      Failure.Count = 1;
//            ^ jump fcount
      Lower.Start(() => {});
//          ^ list lrun
      Read.Go("x");
//         ^ jump rrun
      Kept.Keep("x");
//         ^ jump krun
      Pair.Join("x");
//         ^ jump prun
      Outer.Inner.Wait(() => {});
//                ^ list irun
      Loop1.Spin("x");
//          ^ list l1run
      OnDamaged.Mend("x");
//              ^ list drun
    }
  }
}

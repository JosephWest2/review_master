// entry: cs.mem.named-type-access
//
// This part of Ticket does not parse, so it may hide another Print.
namespace Shop {
  public partial class Ticket { public static Ticket Print(int copies) => ; }
  class Desk { void Run() => Ticket.Print(); }
}

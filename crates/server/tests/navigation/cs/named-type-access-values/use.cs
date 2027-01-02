// entry: cs.mem.named-type-access
//
// A value the index does not see can hide the type: a property inherited from
// a class outside the snapshot, or a member of the value a pattern matches.
// Only a static member, a constant or a nested type surely belongs to the
// type, and any member in `nameof`.
using Microsoft.AspNetCore.Mvc;
using App.Entities;

namespace App {
  public class ClaimsController : Controller {
    void Run() {
      var c = User.Claims;
//                 ^ list claims, bclaims
      User.Save();
//         ^ list save
      User.Guest = null;
//         ^ jump guest
      User.Load();
//         ^ jump load
      User.Left += null;
//         ^ jump left
      var r = typeof(User.Role);
//                        ^ jump role
      var n = nameof(User.Claims);
//                        ^ jump claims
      var m = nameof(App.Entities.User.Claims);
//                                     ^ jump claims
    }
  }
  public class Matcher {
    void Run(object o) {
      var p = o is Order { Owner.Name: "x" };
//                               ^ list pname, oname
      var q = o is Order { Owner.Name.Length: 1 };
//                               ^ list pname, oname
    }
  }
}

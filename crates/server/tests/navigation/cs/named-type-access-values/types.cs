namespace App.Entities {
  public class User {
    public int Claims { get; }
//             ^ def claims
    public static User Guest;
//                     ^ def guest
    public void Save() {}
//              ^ def save
    public static User
      Load() => null;
//    ^ def load
    public static event System.Action Left;
//                                    ^ def left
    public class Role { }
//               ^ def role
  }
  public class Badge { public int Claims; public static int Guest, Load, Left, Role; public void Save() {} }
//                                ^ def bclaims
//                                                          ^ def bguest
  public class Person { public string Name; }
//                                    ^ def pname
  public class Order { public Person Owner; }
  public class Owner { public static string Name; }
//                                          ^ def oname
}

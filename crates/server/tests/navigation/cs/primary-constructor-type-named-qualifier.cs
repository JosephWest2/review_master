// entry: cs.def.primary-constructor-type-named-qualifier
//
// A primary-constructor parameter named like its type, before a member: the
// compiler reads the parameter for an instance member and the type for a
// static member, constant, nested type or enum member. Where the member is
// not in the tree, either may be meant.
namespace N {
    class Device {
        //    ^ def device
        public double Latitude;
        public static Device Parse(string s) => new Device();
        public const int Size = 2;
        public class Part {}
    }
    enum Kind { On }
    //   ^ def kind
    class B(double d) {}

    record V(Device Device, Kind Kind, System.TimeSpan TimeSpan) : B(Device.Latitude) {
        //          ^ def device-param
        //                       ^ def kind-param
        //                                             ^ def time-param
        //                                                           ^ jump device-param
        public Device Copy() => Device.Parse("x");
        //                      ^ jump device
        public int Bytes() => Device.Size;
        //                    ^ jump device
        public Device.Part Piece() => new Device.Part();
        //                                ^ jump device
        public string Text() => Device.ToString();
        //                      ^ list device-param, device
        public Kind First() => Kind.On;
        //                     ^ jump kind
        public string Name() => Kind.ToString();
        //                      ^ list kind-param, kind
        public double Ticks() => TimeSpan.TotalSeconds;
        //                       ^ list time-param
    }
}

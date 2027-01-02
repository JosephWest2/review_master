// entry: cs.def.value-named-like-its-type
//
// A field, property, local or parameter named like its type, before a
// member, is the type for a static member or enum member and the value for
// an instance member. With no such type in the tree, it is the value.
namespace N {
    enum Status { Open, Closed }
    //   ^ def status
    class Clock {
        //    ^ def clock
        public static Clock Now = new Clock();
        public int Hour;
    }

    class Order {
        public Status Status { get; set; }
        //            ^ def status-property
        Clock Clock = new Clock();
        //    ^ def clock-field
        System.Resources.ResourceManager ResourceManager;
        //                               ^ def manager

        bool Done() => Status == Status.Closed;
        //              ^ jump status-property
        //                        ^ jump status
        int Hour() => Clock.Hour;
        //             ^ jump clock-field
        Clock Reset() => Clock.Now;
        //               ^ jump clock
        string Text() => ResourceManager.GetString("x");
        //               ^ jump manager
        int Local(Clock other) {
            Clock Clock = other;
            //    ^ def clock-local
            return Clock.Hour + Clock.Now.Hour;
            //     ^ jump clock-local
            //                  ^ jump clock
        }
    }
}

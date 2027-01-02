// entry: rust.imp.glob-use
use crate::timed::Clock;

fn tick() {
    assert_eq!(Clock::<u8>::TICK, 1);
//             ^ jump clock
}

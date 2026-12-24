// entry: rust.imp.glob-use
mod model;
mod other;
mod made;
//  ^ def made-module
mod ring_a;
mod ring_b;
mod single;
mod two;
mod shadow;
mod unseen;
mod cycle;
mod cards;
mod seats;
mod ledger;
//  ^ def ledger-module
mod hub;
mod loose;
mod mixed;
mod relay;
mod wrapper;
mod cover;
mod veil;
mod quiet;
mod alias;
mod inner;
mod maybe;
mod deeper;
mod unsure;
mod nested;
mod covered;
mod veiled;
mod quieted;
mod aliased;
mod paths;
mod named_paths;
mod err;
mod renamed;
mod dups;
mod grouped;
mod nest;
mod nested_items;
mod selfvis;
mod relay2;
mod opened;
mod patterns;
mod badge;
mod badges;
mod gate;
mod gated;
mod local_use;
mod orders;
mod checks;
mod relay3;
mod orders_use;
mod visible;
mod timed;
mod timed_use;
mod strays;
// `stray` is this inline module; `src/stray.rs` is declared by no `mod`.
mod stray {
    pub fn s() {}
//         ^ def inline-s
}
mod visits;
mod repeated;
mod bound;
mod bound_use;
mod sup;
mod sup_use;
#[cfg(unix)]
mod twin;
#[cfg(windows)]
mod twin {
    pub fn launch() {}
//         ^ def launch-inline
}
mod twin_use;
mod ops;
mod io_glob;
pub(crate) type Sum = u32;
//              ^ def sum-alias
pub fn total() {}
//     ^ def total-fn

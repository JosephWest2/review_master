// entry: ts.mem.namespace-members
// From Effect: a variable named as makes a value look like a cast's type.
function poll(self: { size: number }) { let as = self.size === 0 ? 1 : 2; }
//            ^ def self
//                                               ^ jump self

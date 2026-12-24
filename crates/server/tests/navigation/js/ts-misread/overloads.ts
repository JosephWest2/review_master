// entry: ts.def.type-level-declarations
// Reduced from Effect: lists in an error node may be another list's uses.
  <Item, E, R>(effect: Effect.Effect<Item, E, R>, values: Record<string, unknown>): Effect.Effect<Item, E, R>
  // ^ def item
  // ^ jump item; known failure: gets list item, second-item
  <Item, E, R>(
  // ^ def second-item

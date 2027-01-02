// entry: c.def.enum-constants
//
// Control: macro invocations and an #if inside an enum body, which the
// grammar reads as enumerators, are not enum constants, so each name keeps
// the list of its namesakes.
#define K 1
enum e {
  X(A_B, K, 2),
  //     ^ def first-k
  //     ^ list first-k, second-k
  X(A_C, K, 3),
  //     ^ def second-k
  //     ^ list first-k, second-k
};

enum etharp_state {
  ETHARP_STATE_EMPTY = 0,
  ETHARP_STATE_STABLE
#if ETHARP_SUPPORT_STATIC_ENTRIES
//  ^ def misread-entries
  , ETHARP_STATE_STATIC
#endif
};

int entries(void) { return ETHARP_SUPPORT_STATIC_ENTRIES; }
//                         ^ list misread-entries

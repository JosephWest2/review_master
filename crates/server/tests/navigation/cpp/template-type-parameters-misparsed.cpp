// entry: cpp.def.template-type-parameters-misparsed
//
// An unexpanded macro before a constructor template stretches that template
// over the next one. A template that does not parse cleanly declares no
// parameters, so U gets no answer rather than the other constructor's U.
#define CONSTEXPR_M constexpr

template <typename T>
struct civil_time {
  template <typename U>
  //                 ^ def first
  CONSTEXPR_M civil_time(const civil_time<U>& ct) noexcept : f_(ct.f_) {}
//                                        ^ jump first; known failure: gets nothing
  template <typename U>
  //                 ^ def second
  explicit CONSTEXPR_M civil_time(const civil_time<U>& ct, int) noexcept : f_(ct.f_) {}
//                                                 ^ jump second; known failure: gets nothing
  T f_;
};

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

// Reduced from libstdc++'s simd_mask.h: an attribute on a lambda breaks the
// first template, which then runs over the second. The grammar reads a
// constrained parameter such as `__abi_tag _Ap` as a value parameter.
template <class X> concept __abi_tag = true;
  template <size_t _Bytes, __abi_tag _Ap>
    requires (_Ap::_S_nreg == 1)
    class basic_mask<_Bytes, _Ap>
	basic_mask(_Tp __val) noexcept
	: _M_data([&] [[__gnu__::__always_inline__]] () {
	    if constexpr (_S_use_bitmask)
  template <size_t _Bytes, __abi_tag _Ap>
  //                                 ^ def second-ap
    requires (_Ap::_S_nreg > 1)
      using _VecType = _Base<_Ap>::_VecType;
//                           ^ jump second-ap; known failure: gets nothing

// entry: cpp.def.global-hides-enclosing-scope
template <typename Float> constexpr int num_significand_bits() { return 52; }
//                                      ^ def global-bits
template <typename F> struct basic_fp {
  static constexpr const int num_significand_bits = sizeof(F) * 8;
};
template <int SHIFT = 0, typename F>
FMT_CONSTEXPR basic_fp<F> normalize(basic_fp<F> value) {
  return F(1) << num_significand_bits<double>();
//               ^ jump global-bits
}


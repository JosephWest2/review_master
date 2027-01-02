// entry: cpp.def.namespace-members
// The macro lines make the parser drop the range overload of ksum, so ksum
// is in a misread item of the namespace and can have a declaration the index
// does not see. folly's kahan_sum has this shape. A name used only in a
// function body that closes is not in doubt.
#include <ranges>
namespace folly {
double zero();
//     ^ def zero
FOLLY_FLOAT_PRECISE_BEGIN
template <std::input_iterator I, std::sentinel_for<I> S>
  requires std::floating_point<std::iter_value_t<I>>
[[gnu::flatten]] std::iter_value_t<I> ksum(I first, S last) { return 0; }
//                                    ^ def ksum-iterators
FOLLY_FLOAT_PRECISE_END
template <std::ranges::input_range R>
  requires std::floating_point<std::ranges::range_value_t<R>>
std::ranges::range_value_t<R> ksum(R&& range) {
  return zero() + ksum(std::ranges::begin(range), std::ranges::end(range));
}
}

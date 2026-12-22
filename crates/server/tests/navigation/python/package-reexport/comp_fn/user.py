# entry: py.imp.package-reexport
#
# The package calls `__import__` only inside a function, which the walk does
# not follow, and nothing else loads this module early.
from comp_fn import x
#                   ^ jump comp-fn-x

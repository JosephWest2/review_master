# entry: py.imp.package-reexport
#
# The package calls `__import__` inside a function.
from comp_fn import x
#                   ^ list comp-fn-x, comp_fn/x.py

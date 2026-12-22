# entry: py.imp.package-reexport
#
# A module the package loads calls a function of another one it loaded
# earlier, and that function imports this module before `x` is bound.
from fn_late import x
#                   ^ list fn-late-x, fn_late/x.py

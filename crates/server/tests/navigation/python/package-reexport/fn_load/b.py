# entry: py.imp.package-reexport
#
# A function from another module, called before `x` is bound, imports this one.
from fn_load import x
#                   ^ list fn-load-x, fn_load/x.py

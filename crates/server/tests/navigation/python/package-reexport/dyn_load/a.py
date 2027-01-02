# entry: py.imp.package-reexport
#
# The package loads this module by a computed name before it binds `x`.
from dyn_load import x
#                    ^ list dyn-load-x, dyn_load/x.py

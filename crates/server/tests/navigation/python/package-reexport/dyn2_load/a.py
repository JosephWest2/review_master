# entry: py.imp.package-reexport
#
# The package loads this module by a computed name before it binds `x`.
from dyn2_load import x
#                     ^ list dyn2-load-x, dyn2_load/x.py

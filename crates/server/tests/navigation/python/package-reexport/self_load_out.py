# entry: py.imp.package-reexport
#
# A module outside the package that x.py imports.
from self_load import x
#                     ^ list self-load-x, self_load/x.py

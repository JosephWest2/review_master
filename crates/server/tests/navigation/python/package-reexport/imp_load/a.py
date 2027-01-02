# entry: py.imp.package-reexport
#
# The package loads this module by `__import__` before it binds `x`.
from imp_load import x
#                    ^ list imp-load-x, imp_load/x.py

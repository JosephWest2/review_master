# entry: py.imp.package-reexport
#
# A star import in the package loads this module before it binds `x`.
from star_load import x
#                     ^ list star-load-x, star_load/x.py

__all__ = []

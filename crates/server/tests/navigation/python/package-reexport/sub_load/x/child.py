# entry: py.imp.package-reexport
#
# The subpackage `x` loads this module while its parent binds `x`.
from sub_load import x
#                    ^ list sub-load-x, sub_load/x/__init__.py

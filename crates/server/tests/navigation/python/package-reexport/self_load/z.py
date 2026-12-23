# entry: py.imp.package-reexport
#
# x.py loads this module by `import self_load.z`.
from self_load import x
#                     ^ list self-load-x, self_load/x.py

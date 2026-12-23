# entry: py.imp.package-reexport
#
# A class body in the package imports this module before it binds `x`.
from cls_load import x
#                    ^ list cls-load-x, cls_load/x.py

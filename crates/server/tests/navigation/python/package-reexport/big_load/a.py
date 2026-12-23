# entry: py.imp.package-reexport
#
# big.py has an import too long to read, so the modules it loads are not known.
from big_load import x
#                    ^ list big-load-x, big_load/x.py

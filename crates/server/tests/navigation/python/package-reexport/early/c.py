# entry: py.imp.package-reexport
#
# The package imports this module after binding `x`.
from early import x
#                 ^ jump early-x


def bar():
    return 1

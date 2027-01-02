# entry: py.imp.package-reexport
#
# The package imports this module before it binds `x`, so here `x` is still
# the submodule.
from early import x
#                 ^ list early-x, early/x.py
from . import x as x2
#             ^ list early-x, early/x.py
#                  ^ list early-x, early/x.py

from . import b
import early_side.inner


def foo():
    return 1

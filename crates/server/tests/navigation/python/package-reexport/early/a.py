# entry: py.imp.package-reexport
#
# The package imports this module before it binds `x`, so here `x` is still
# the submodule.
from early import x
#                 ^ jump early/x.py; known failure: gets list early-x, deep-impl-x, loaded-impl-x, starlate-impl-x, staronly-impl-x
from . import x as x2
#             ^ jump early/x.py; known failure: gets list early-x, deep-impl-x, loaded-impl-x, starlate-impl-x, staronly-impl-x
#                  ^ jump early/x.py; known failure: gets nothing

from . import b
import early_side.inner


def foo():
    return 1

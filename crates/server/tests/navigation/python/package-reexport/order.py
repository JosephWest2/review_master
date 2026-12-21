# entry: py.imp.package-reexport
#
# Loading a submodule sets the package's attribute of that name, whoever
# loads it and whatever the package bound before, so which binding an import
# from the package takes depends on the order the program runs in.
import loaded.x
from loaded import x
#                  ^ jump loaded/x.py; known failure: gets list deep-impl-x, early-x, loaded-impl-x, starlate-impl-x, staronly-impl-x

# The package loads its submodule `x/` after binding `x`.
from deep import x as deep_x
#                ^ jump deep/x/__init__.py; known failure: gets list deep-impl-x, early-x, loaded-impl-x, starlate-impl-x, staronly-impl-x

# A star import supplies `x`, then the package loads its submodule `x`.
from starlate import x as starlate_x
#                    ^ jump starlate/x.py; known failure: gets list deep-impl-x, early-x, loaded-impl-x, starlate-impl-x, staronly-impl-x

# From outside, `early` has run: `x` is the function it bound last.
import early.a
from early import x as early_x
#                 ^ jump early-x
early.a.x
#       ^ jump early/x.py; known failure: gets outside

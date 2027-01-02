# entry: py.imp.package-reexport
#
# Loading a submodule sets the package's attribute of that name, whoever
# loads it and whatever the package bound before, so which binding an import
# from the package takes depends on the order the program runs in.
import loaded.x
from loaded import x
#                  ^ list loaded-impl-x, loaded/x.py

# The package loads its submodule `x/` after binding `x`.
from deep import x as deep_x
#                ^ list deep-impl-x, deep/x/__init__.py

# A star import supplies `x`, then the package loads its submodule `x`.
from starlate import x as starlate_x
#                    ^ list starlate-impl-x, starlate/x.py

# From outside, `early` has run: `x` is the function it bound last.
import early.a
from early import x as early_x
#                 ^ list early-x, early/x.py
early.a.x
#       ^ list early-x, early/x.py

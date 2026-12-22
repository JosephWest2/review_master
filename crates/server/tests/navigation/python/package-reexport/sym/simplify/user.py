# entry: py.imp.package-reexport
#
# The package binds `simplify` only by importing it from its submodule of
# that name, as SymPy's packages do, so a module inside it gets the function.
from sym.simplify import simplify
#                        ^ list simplify-function, sym/simplify/simplify.py

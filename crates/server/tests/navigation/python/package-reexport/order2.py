# entry: py.imp.package-reexport
#
# Another module loads the submodule first.
import loadfirst
from loaded import x
#                  ^ jump loaded/x.py; known failure: gets list deep-impl-x, early-x, loaded-impl-x, starlate-impl-x, staronly-impl-x

# entry: py.imp.package-reexport
#
# The subpackage `x` loads this module while its parent binds `x`.
from sub_load import x
#                    ^ jump sub_load/x/__init__.py; known failure: gets list sub-load-x, cls-load-x, deep-impl-x, dyn-load-x, early-x, fn-load-x, libpkg-x, loaded-impl-x, outer-x, self-load-x, star-load-x, starlate-impl-x, staronly-impl-x, top-impl-x

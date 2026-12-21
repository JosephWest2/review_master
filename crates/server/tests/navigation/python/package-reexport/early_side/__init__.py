# entry: py.imp.package-reexport
#
# `import early_side.inner`, run before `early` binds `x`, runs this file too.
from early import x
#                 ^ jump early/x.py; known failure: gets list deep-impl-x, early-x, loaded-impl-x, starlate-impl-x, staronly-impl-x

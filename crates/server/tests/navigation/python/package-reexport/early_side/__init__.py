# entry: py.imp.package-reexport
#
# `import early_side.inner`, run before `early` binds `x`, runs this file too.
from early import x
#                 ^ list early-x, early/x.py

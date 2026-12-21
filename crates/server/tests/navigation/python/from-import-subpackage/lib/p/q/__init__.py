# entry: py.imp.import-line-names
#
# A package under lib/ that renames its member to the last name of its own
# path. The path still names this module, never the member, and never an
# outside answer.
import sys as _sys

if _sys:
    q = _sys
#   ^ def q-sys
else:
    from p.q import _q as q
    #      ^ jump lib/p/q/__init__.py; known failure: gets list q-sys

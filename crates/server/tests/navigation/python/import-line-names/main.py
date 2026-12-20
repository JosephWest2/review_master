# entry: py.imp.import-line-names
#
# The name a `from` import takes is what that statement imports, never what
# another statement binds to the same name.
from a import types
#             ^ jump a/types/__init__.py

# `b` does not declare `types` but re-exports it (#322): a list that holds it.
from b import types as btypes
#             ^ jump b-types; known failure: gets list b-types

# A module the snapshot holds only as a stub is not outside.
from stubs._rust import openssl
#                       ^ jump stubs/_rust/openssl.pyi; known failure: gets nothing
from stubs._rust import openssl as rust_openssl
#                       ^ jump stubs/_rust/openssl.pyi; known failure: gets nothing

# A module the snapshot does not hold is outside, unless the import renames
# the name: a module under another directory, such as `backend/`, looks the
# same, so a renamed name gets a list or nothing.
from time import monotonic
#                ^ outside
from time import monotonic as clock
#                ^ nothing

print(btypes, rust_openssl, clock)

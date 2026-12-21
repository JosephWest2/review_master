# entry: py.imp.package-reexport
#
# `shop/__init__.py` imports names from its submodules, as
# `django/db/models/__init__.py` does. A name imported from the package
# follows that import to the declaration, and `other/models.py` declares a
# namesake that must not compete.
from shop import Model
#                ^ jump model; known failure: gets list model, other-model
from shop import Model as Renamed
#                ^ jump model; known failure: gets list model, other-model

Model()
# ^ jump model; known failure: gets list model, other-model
Renamed()
# ^ jump model; known failure: gets outside

import shop

shop.Model()
#    ^ jump model; known failure: gets outside

# Through two packages, and through a relative import in a subpackage.
from shop import Order
#                ^ jump order; known failure: gets list order, other-order
from shop import api

api.Model()
#   ^ jump model; known failure: gets list model, other-model

# Two imports under try and except give a list of both, and so does an
# import only a type checker runs.
from shop import encode
#                ^ list fast-encode, slow-encode
from shop import Hint
#                ^ list hint

# A stub beside its module: a list of both, as for a direct import.
from shop import Typed
#                ^ list typed-py, typed-pyi

# A declaration in the package itself wins, as it did before imports were
# followed.
from shop import Draft
#                ^ jump package-draft

# An import cycle binds nothing.
from shop import Loop
#                ^ nothing

# The package deletes the name it imported.
from shop import Retired
#                ^ nothing; known failure: gets list retired

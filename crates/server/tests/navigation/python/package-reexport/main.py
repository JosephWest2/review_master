# entry: py.imp.package-reexport
#
# `shop/__init__.py` imports names from its submodules, as
# `django/db/models/__init__.py` does. A name imported from the package
# follows that import to the declaration, and `other/models.py` declares a
# namesake that must not compete.
from shop import Model
#                ^ jump model
from shop import Model as Renamed
#                ^ jump model

Model()
# ^ jump model
Renamed()
# ^ jump model

import shop

shop.Model()
#    ^ jump model

# Through two packages, and through a relative import in a subpackage.
from shop import Order
#                ^ jump order
from shop import api

api.Model()
#   ^ jump model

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

# A segment of a module path names a module, never a name of the same
# spelling that the package re-exports.
from web.apps import apps
#         ^ jump web/apps/__init__.py; known failure: gets list apps-class
#                     ^ jump apps-class
import web.apps
#           ^ jump web/apps/__init__.py; known failure: gets list apps-class
from sym.simplify import simplify
#        ^ jump sym/simplify/__init__.py; known failure: gets list simplify-function
#                        ^ jump simplify-function

# In code, `web.apps` is the submodule and `sym.simplify.simplify` the
# function the package binds over its submodule of that name.
web.apps
#   ^ jump web/apps/__init__.py; known failure: gets list apps-class
import sym.simplify
#          ^ jump sym/simplify/__init__.py; known failure: gets list simplify-function

sym.simplify.simplify()
#   ^ jump sym/simplify/__init__.py; known failure: gets list simplify-function
#            ^ jump simplify-function

# From outside, the package has run: `mapper` is what it bound last. A
# package that binds a submodule's name from another module is not followed.
from orm import mapper
#               ^ jump mapper-fn; known failure: gets nothing

# Loading the submodule after binding its name sets the name to the submodule.
from late import tool
#                ^ jump late/tool.py; known failure: gets list impl-tool

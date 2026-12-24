# entry: py.imp.package-reexport
#
# The submodule is imported before the package rebinds its name, as in
# SQLAlchemy's `orm/__init__.py`, so here `mapper` is the submodule.
from . import mapper as mapperlib
#             ^ list mapper-fn, orm/mapper.py
from . import events
from .constructors import mapper_fn as mapper

mapperlib.Mapper
# ^ list mapper-fn, orm/mapper.py
#         ^ jump mapper-class; known failure: gets list mapper-class

# The package takes its submodule `query` by name, then binds `query` to the
# submodule's member, as SQLAlchemy's `postgresql/__init__.py` does with `array`.
from . import query as querylib
from .query import query

querylib
# ^ list query-function, orm/query.py

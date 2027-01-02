# entry: py.imp.from-import-submodule
#
# A package that imports its own submodule binds that same module, so the
# name still means the module file, here and in every importer.
from . import part
#             ^ jump selfpkg/part.py
from selfpkg import whole
#                   ^ jump selfpkg/whole.py

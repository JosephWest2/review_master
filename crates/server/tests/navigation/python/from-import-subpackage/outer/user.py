# entry: py.imp.from-import-submodule
#
# A vendored subpackage that re-exports a member, and the same name imported
# for type checkers. The member is not in kit/__init__.py, so neither import
# alone answers, and the list keeps the one Python uses at run time.
import typing

from . import kit
#             ^ jump outer/kit/__init__.py

if typing.TYPE_CHECKING:
    import kit
    #      ^ jump kit/__init__.py; known failure: gets nothing

print(kit.Factory())
#         ^ list kit-factory, top-factory

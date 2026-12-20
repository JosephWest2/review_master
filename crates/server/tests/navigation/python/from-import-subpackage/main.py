# entry: py.imp.from-import-submodule
#
# A subpackage is a module too: `from pkg import inner` imports
# pkg/inner/__init__.py, which is the file to open, even when it is empty.
# With both pkg/twin.py and pkg/twin/__init__.py the package wins, as in
# Python.
from pkg import inner, hollow, twin
#               ^ jump pkg/inner/__init__.py
#                      ^ jump pkg/hollow/__init__.py
#                              ^ jump pkg/twin/__init__.py

print(inner.f(), twin.g())
#           ^ jump inner-f
#                     ^ jump twin-package-g

# entry: py.imp.import-line-names
#
# A name in another import's module path names that module, never the
# `inner` bound above. A binding of the same module can answer for it.
from other.inner import g
#          ^ jump other/inner.py; known failure: gets nothing
#                       ^ jump other-g
from pkg.inner import f
#        ^ jump pkg/inner/__init__.py

# The name a `from` import takes still resolves through the `inner` bound
# above, as before subpackages were followed.
from other import inner as other_inner
#                 ^ jump other/inner.py; known failure: gets outside

# entry: py.imp.from-import-submodule
#

# A package that imports its own submodule binds the same module.
from selfpkg import part, whole
#                   ^ jump selfpkg/part.py
#                         ^ jump selfpkg/whole.py

print(part.run())
#          ^ jump part-run

# Two statements that import the same module still name one file.
def pick(kind):
    if kind:
        from pkg import inner
        return 0
    from pkg import inner
    return inner.f()
    #      ^ jump pkg/inner/__init__.py
    #            ^ jump inner-f

# A package that may bind the name to something else as well still declines,
# even when one of its imports is its own submodule. Following the import is
# a re-export (#322).
from mixed import tool
#                 ^ list fast-tool, mixed/tool.py; known failure: gets list fast-tool

# entry: py.imp.from-import-submodule
#
# `from pkg import sub` imports the module pkg/sub.py, which is in this
# snapshot. The reader should jump to that module file, not get an answer
# that says it is outside this repository.
# Naming the file accepts only the module file itself, so a jump to f in
# it does not count.
from pkg import sub
#               ^ jump pkg/sub.py
import pkg.sub

print(sub.f())
#     ^ jump pkg/sub.py
#         ^ jump sub-f

# Control: the same module imported by its full name.
print(pkg.sub.f())
#             ^ jump sub-f

# A name the package itself declares wins over a module file of that name,
# and so does its member. A method through a class is a list today (#370),
# but never pkg/shadow.py or its run.
from pkg import shadow
#               ^ jump package-shadow

print(shadow.run())
#     ^ jump package-shadow
#            ^ jump package-run; known failure: gets list package-run, module-run

# A package that imports the name rebinds it, so the module file is not the
# answer: the import is followed to the declaration it re-exports.
from rebind import tool
#                  ^ jump rebind-tool

# So can a star import in the package, but the package has a submodule
# `helper` too, and whichever module loads it sets the name to the module.
from star import helper
#                ^ list star-helper

# Two submodules bound to one name give a list of both files.
try:
    from pkg import fast as impl
except ImportError:
    from pkg import slow as impl

print(impl)
#     ^ list pkg/fast.py, pkg/slow.py

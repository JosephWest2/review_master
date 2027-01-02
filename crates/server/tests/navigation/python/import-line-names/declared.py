# entry: py.imp.import-line-names
#
# An import under `global` binds the module-level name, but the name it
# takes is still what that statement imports. A use still sees the
# module-level name.
types = None
#   ^ def module-types
perf_counter = None
#   ^ def module-perf-counter


def setup():
    global types, perf_counter
    from a import types
#                 ^ jump a/types/__init__.py
    from time import perf_counter
#                    ^ outside; known failure: gets list module-perf-counter
    return types
#          ^ jump module-types

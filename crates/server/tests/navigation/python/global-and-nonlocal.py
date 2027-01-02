# entry: py.def.global-nonlocal-del
#
# After `global count`, every `count` in the function is the module's
# binding, including the targets of its assignments. After `nonlocal`, the
# name is the enclosing function's.
from os import sep
count = 0
# ^ def module
def bump():
    global count
    #      ^ jump module
    print(count)
    #     ^ jump module
    count = count + 1
    #       ^ jump module
    # ^ jump module
    count += 1
    # ^ jump module

    def show():
        return count
        #      ^ jump module

# An update alone reads the binding it rebinds.
def tick():
    global count
    count += 1
    # ^ jump module
    return count
    #      ^ jump module

# A module-level import is the module's binding too.
def configure():
    global sep
    sep = "/"
    # ^ outside
    return sep
    #      ^ outside

# An import inside the function rebinds the module's name too.
def kind_thunk(mode):
    global kind
    kind = None
    # ^ jump kind-module
    from os import stat as kind
    return kind(mode)
    #      ^ jump kind-module
kind = kind_thunk
# ^ def kind-module

# Without `global`, an assignment makes a new local.
def fresh():
    count = 1
    # ^ def fresh-local
    return count
    #      ^ jump fresh-local

# A nested function's own assignment is not affected by the outer `global`.
def outer():
    global count
    def inner():
        count = 2
        # ^ def inner-local
        return count
        #      ^ jump inner-local

# A global that no module-level statement binds is created by the
# function that assigns it, so its uses jump to that assignment.
def setup():
    global cache
    cache = {}
    # ^ def created
    return cache
    #      ^ jump created

def counter():
    total = 0
    # ^ def enclosing
    def add():
        nonlocal total
        #        ^ jump enclosing
        total = total + 1
        #       ^ jump enclosing
        # ^ jump enclosing
        return total
        #      ^ jump enclosing
    return add

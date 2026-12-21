# entry: py.imp.star-import-and-all
#
# A star import after a declaration replaces it.
def early():
#   ^ def own-early
    return 0


early()
# ^ jump own-early


# A function's own binding hides the star import's, even one written later.
def own():
    early = 0
#   ^ def own-local
    return early
    #      ^ jump own-local


from .helpers import *

early()
# ^ jump helpers-early; known failure: gets jump own-early


def use():
    return early()
    #      ^ jump helpers-early; known failure: gets jump own-early

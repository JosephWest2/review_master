# entry: py.imp.import-line-names
#
# The package `app` is under backend/, not at the root or under src/, so the
# statement cannot find it. A renamed name is never outside.
from app.models import User as U
#                      ^ jump app-user; known failure: gets list app-user
from app.util import http as h
#                    ^ jump backend/app/util/http.py; known failure: gets nothing

# Nor is an unrenamed name: when its module cannot be placed, it answers as
# any other name does.
def load():
    try:
        from app.models import Gone
#                              ^ list fallback-gone
    except ImportError:
        class Gone:
#             ^ def fallback-gone
            pass
    return Gone


print(U, h, load)

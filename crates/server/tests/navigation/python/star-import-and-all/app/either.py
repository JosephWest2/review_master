# entry: py.imp.star-import-and-all
#
# Star imports under try and except: either can bind the name.
try:
    from .speed import *
except ImportError:
    from .slow import *

fast_path()
# ^ list speed-fast-path, slow-fast-path


# A star import that may fail binds the name only possibly.
try:
    from .faster import *
except ImportError:
    pass

faster_path()
# ^ list faster-path

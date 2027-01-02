from .v1 import common
if V2:
    from .v2 import Url as Url
else:
    from .v1 import Url as Url

try:
    from .v2 import Handle
except ImportError:
    from .v1 import Handle

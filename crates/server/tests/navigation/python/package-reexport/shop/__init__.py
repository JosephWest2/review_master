from typing import TYPE_CHECKING

from .models import Draft, Model, Retired
from .orders import Order
from .typed import Typed
from .loop import Loop

try:
    from .speedups import encode
except ImportError:
    from .slow import encode

if TYPE_CHECKING:
    from .hints import Hint


def Draft():
#   ^ def package-draft
    return 1


del Retired

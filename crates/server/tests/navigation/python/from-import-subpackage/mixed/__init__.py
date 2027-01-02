try:
    from ._fast import tool
except ImportError:
    from . import tool

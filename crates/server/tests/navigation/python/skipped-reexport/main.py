# entry: all.def.skipped-file-marks-side-incomplete
from pkg import Model, helper
Model()
#  ^ jump model; marked without pkg/__init__.py
#  ^ jump model; marked without pkg/models.py
#  ^ jump model; clear without other.py
helper()
#  ^ jump helper; marked without pkg/tools.py
#  ^ jump helper; clear without other.py

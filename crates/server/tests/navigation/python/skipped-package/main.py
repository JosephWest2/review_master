# entry: all.def.skipped-file-marks-side-incomplete
from pkg import sub
sub.run()
#   ^ list run
from pkg.sub import run
result = run()
#        ^ jump run; marked without elsewhere.py

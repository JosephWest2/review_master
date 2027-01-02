# entry: py.imp.stub-and-source-compete
#
# m.py and its stub m.pyi both define f. The reader gets a list of both.
from m import f

print(f())
#     ^ list source, stub

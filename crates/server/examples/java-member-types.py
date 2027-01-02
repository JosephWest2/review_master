"""In an empty directory, generate the 5,000-line fixture for the navigation example."""
from pathlib import Path

with Path("T.java").open("x") as source:
    source.write("package bench;\nclass T extends A11 {\n")
    source.writelines(f"    C f{i};\n" for i in range(4997))
    source.write("}\n")
with Path("A.java").open("x") as source:
    source.write("package bench;\nclass C {}\nclass A0 { static class C {} }\n")
    source.writelines(f"class A{i} extends A{i - 1} {{}}\n" for i in range(1, 12))

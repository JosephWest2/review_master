#!/usr/bin/env python3
"""Temporary. Build a Maven and a Gradle project with the release binary, open one
definition in each, then cancel a Gradle build and look for its daemon.
Usage: java-check.py <rvw> <empty work directory>"""
import json, os, re, subprocess, sys, time, urllib.request
from pathlib import Path

rvw, work = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
mac = sys.platform == "darwin"
fake, home, opened = work / "fake", work / "h", work / "opened"
for d in (fake, home):
    d.mkdir(parents=True)
for name in ("open", "xdg-open"):
    (fake / name).write_text(f"#!/bin/sh\nprintf '%s\\n' \"$1\" >> '{opened}'\n")
    (fake / name).chmod(0o755)
env = {k: v for k, v in os.environ.items() if not k.startswith(("XDG_", "RVW_"))}
env.update(HOME=str(home), RVW_PORT="0", PATH=f"{fake}:{'/bin:' if mac else ''}{os.environ['PATH']}")
if not mac:
    env["XDG_DATA_HOME"] = str(home / "Application Support")
    env["XDG_RUNTIME_DIR"] = str(home)
data = home / ("Library/Application Support" if mac else "Application Support") / "review-master"


def run(*args, **more):
    r = subprocess.run([str(rvw), *args], env={**env, **more}, capture_output=True, text=True)
    try:
        return json.loads(r.stdout)
    except ValueError:
        return r.stdout + r.stderr


def repo(name, project, files):
    root = work / name
    pick = "package t;\npublic class Pick {\n  public int pick(int a) { return a; }\n  public int pick(String a) { return 2; }\n}\n"
    main = "package t;\npublic class Main { int run() { return new Pick().pick(\"x\"); } }\n"
    files = {**files, "src/main/java/t/Pick.java": pick, "src/main/java/t/Main.java": main}
    for file, text in files.items():
        at = root / project / file
        at.parent.mkdir(parents=True, exist_ok=True)
        at.write_text(text)
    for args in (["init", "-q"], ["add", "."], ["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "first"]):
        subprocess.run(["git", *args], cwd=root, check=True)
    return root


def processes():
    out = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,pgid=,command="], capture_output=True, text=True).stdout
    return [l.strip() for l in out.splitlines() if "GradleDaemon" in l]


def build(root, **more):
    print(run("index", "build", "--repo", str(root), **more), flush=True)
    while True:
        b = run("index", "list", "--repo", str(root), "--wait")["builds"][0]
        if b["state"] not in ("queued", "installing", "running", "attaching"):
            print(json.dumps(b, indent=1), flush=True)
            return b


def pair():
    run("open", "--browser")
    for _ in range(100):
        if opened.exists() and opened.read_text().strip():
            break
        time.sleep(0.1)
    page = Path(re.sub("^file://", "", opened.read_text().split("\n")[0])).read_text()
    origin, ticket = re.search(r'replace\("(http[^/]+//[^/]+)/pair#([^/]+)/', page).groups()

    def post(path, body, key=None):
        h = {"Origin": origin, "Sec-Fetch-Site": "same-origin", "Content-Type": "application/json"}
        if key:
            h["x-rvw-browser"] = key
        return urllib.request.urlopen(urllib.request.Request(origin + path, data=body, headers=h)).read().decode()

    key = json.loads(post("/pair", ticket.encode()))["session"]
    return lambda name, **v: json.loads(post("/owner/" + name, json.dumps(v).encode(), key).strip().splitlines()[-1])


def jump(owner, root, project):
    path = f"{project}/src/main/java/t/Main.java".removeprefix("./")
    ask = dict(exploration_id=owner("explore", repo=str(root))["exploration_id"], path=path, side="head")
    while owner("navigation", action="links", **ask).get("pending"):
        time.sleep(0.05)
    line = (root / path).read_text().split("\n")[1]
    answer = owner("navigation", action="definition", line=2, column=line.index("pick(") + 1, **ask)["answer"]
    print(json.dumps(answer)[:600], flush=True)
    to = answer["target"]
    # Only the index knows which overload it is.
    assert to["path"] == path.replace("Main", "Pick") and to["line"] == 4, to


subprocess.run("bash --version | head -1; command -v bash java mvn gradle; uname -sr; ls /Library/Java/JavaVirtualMachines", shell=True, env=env)
print("JAVA_HOME", env.get("JAVA_HOME"), flush=True)
pom = """<project xmlns="http://maven.apache.org/POM/4.0.0"><modelVersion>4.0.0</modelVersion>
<groupId>t</groupId><artifactId>m</artifactId><version>1</version>
<properties><maven.compiler.release>17</maven.compiler.release><project.build.sourceEncoding>UTF-8</project.build.sourceEncoding></properties></project>"""
gradle = {"settings.gradle": "rootProject.name = 'g'\n", "build.gradle": "plugins { id 'java' }\n"}
maven = repo("maven", ".", {"pom.xml": pom})
spaced = repo("maven two", "we are/app", {"pom.xml": pom})
grade = repo("gradle", "we are/app", gradle)
slow = repo("slow", ".", {**gradle, "build.gradle": gradle["build.gradle"] + "Thread.sleep(180000)\n"})
bad = []
before = processes()
try:
    # Without JAVA_HOME, as for an application started from the Dock.
    env.pop("JAVA_HOME", None)
    results = [(r, p, build(r)) for r, p in ((maven, "."), (spaced, "we are/app"), (grade, "we are/app"))]
    assert data.is_dir(), data
    owner = pair()
    for root, project, b in results:
        try:
            assert b["state"] == "attached", b["error"]
            assert not any("measure" in w for w in b.get("warnings", [])), b["warnings"]
            jump(owner, root, project)
        except Exception as e:
            bad.append(f"{root.name}: {e!r}")
    run("index", "build", "--repo", str(slow))
    end = time.time() + 90
    while processes() == before and time.time() < end:
        time.sleep(0.3)
    time.sleep(3)
    print("daemon", processes(), flush=True)
    if processes() == before:
        bad.append("no Gradle daemon started")
    start = time.time()
    print(run("index", "cancel", "--repo", str(slow)), flush=True)
    while processes() != before and time.time() - start < 10:
        time.sleep(0.1)
    print(f"{time.time() - start:.1f} s after cancelling:", processes(), flush=True)
    if processes() != before:
        bad.append("the Gradle daemon outlived the build")
    b = run("index", "list", "--repo", str(slow), "--wait")["builds"][0]
    if b["state"] != "cancelled":
        bad.append(f"slow: {b}")
finally:
    print(run("stop"))
left = [str(p) for p in [*home.rglob(".install-*"), *home.rglob(".build-*")]]
print("left:", left, "failed:", bad)
sys.exit(bool(bad or left))

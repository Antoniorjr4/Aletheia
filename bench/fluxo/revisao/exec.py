import sys, json
sys.path.insert(0, "/home/claude/aletheia/bench/ferramentas")
import executa as X
from pathlib import Path
_a = X.answer
def answer(tool, args):
    if tool in ("pubok", "okE", "ok"): return True
    return _a(tool, args)
X.answer = answer
for spec in sys.argv[1:]:
    name, req, web, sec = spec.split(":")
    X.ARGS = [req, web, sec]; X.WEB = {}
    p = Path("/tmp/rev-r") / (name + ".ath")
    a = X.run_arx(p); y = X.run_py(p)
    f = lambda r: [c["tool"] + "(" + ",".join(map(str, c["args"])) + ")" for c in r["recebido"]]
    print(name, (req, web, sec), "ARX:", f(a), a["aborto"], "| PY:", f(y), y["aborto"])

"""Executa sondas do revisor no ARX e no Python, reutilizando bench/ferramentas/executa.py."""
import json, socket, sys, threading, subprocess, tempfile
from pathlib import Path
sys.dont_write_bytecode = True
sys.path.insert(0, "/home/claude/aletheia/bench/ferramentas")
import executa as ex

STATE = {}
_orig = ex.answer
def answer(tool, args):
    if tool == "put":
        STATE["v"] = args[0]; return None
    if tool == "get":
        return STATE.get("v", "")
    if tool == "lst":
        return [args[0]]
    if tool == "ok":
        return args[0] == "sim" if args else True
    if tool == "fail":
        raise RuntimeError(args[0])
    return _orig(tool, args)
ex.answer = answer

# servidor TCP próprio, para poder responder falha com texto do provedor
orig_run_arx = ex.run_arx
def run_arx(prog):
    received = []
    srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(8); srv.settimeout(0.2)
    port = srv.getsockname()[1]; stop = threading.Event()
    def serve():
        while not stop.is_set():
            try: c, _ = srv.accept()
            except OSError: continue
            with c:
                req = json.loads(c.makefile().readline())
                rep = {"ok": True, "value": None}
                if req.get("op") == "call":
                    args = [a for a in req["args"] if not isinstance(a, dict)]
                    received.append({"tool": req["tool"], "args": args})
                    try: rep["value"] = answer(req["tool"], args)
                    except RuntimeError as e: rep = {"ok": False, "error": str(e)}
                c.sendall((json.dumps(rep) + "\n").encode())
    t = threading.Thread(target=serve, daemon=True); t.start()
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        (d / "t.json").write_text(json.dumps({"inventories": ex.INV}))
        (d / "m.json").write_text(json.dumps({"planner": [ex.PLAN]}))
        cmd = [ex.ATHC, "run", str(prog), "--host", f"tcp://127.0.0.1:{port}", "--trusted", str(d / "t.json"),
               "--models", str(d / "m.json"), "--provider", "scripted", "--agent", "A", "--on", "go"]
        for a in ex.args_of(prog): cmd += ["--arg", json.dumps(a)]
        r = subprocess.run(cmd + ["--journal", str(d / "j.jsonl")], capture_output=True, text=True)
        journal = [json.loads(x) for x in (d / "j.jsonl").read_text().splitlines() if x.strip()] if (d / "j.jsonl").exists() else []
    stop.set(); t.join(); srv.close()
    abort = next((e["detail"].get("code") for e in journal if e["kind"] == "abort"), None)
    return {"recebido": received, "aborto": abort, "rc": r.returncode, "out": [x for x in (r.stdout+r.stderr).splitlines() if "R0" in x][:2]}

_orig_call = ex.Recorder.call
def _call(self, tool, args):
    try:
        return _orig_call(self, tool, args)
    except RuntimeError as e:
        sys.path.insert(0, "/home/claude/aletheia/runtimes/python")
        from aletheia_runtime.world import HostFailed
        raise HostFailed(str(e))
ex.Recorder.call = _call
for spec in sys.argv[1:]:
    name, _, web = spec.partition("=")
    prog = Path(name).resolve()
    if web: ex.WEB[prog.name] = web
    STATE.clear(); a = run_arx(prog)
    STATE.clear()
    try: p = ex.run_py(prog)
    except Exception as e: p = {"erro": repr(e)[:200]}
    print(prog.name, "ARX:", a["recebido"], a["aborto"], a["out"], "| PY:", p.get("recebido"), p.get("aborto"), p.get("erro", ""))

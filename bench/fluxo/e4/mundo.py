"""Ciclo 2, E4: o mundo e o modelo "e4" no runtime Python, com o observável completo.

    python3 mundo.py programa.py --salt S [--arg-json J ...]

Executa o handler `A.on go` do programa emitido pelo athc contra o mundo e o modelo abaixo, os
mesmos de `lean/Aletheia/Flow/Run.lean` (`ath-flow run`) e de `crates/athc/tests/ciclo2_e4.rs`
(ARX). Imprime, em JSON, o traço observável e o desfecho:

* toda chamada que chega ao host, inclusive as que falham, as que o runtime recusa depois de
  aplicadas (latência acima do contrato) e as compensações, com os argumentos (sem a capacidade);
* cada decisão de um `refine`: `acc` com o valor, `exh`, ou `err` (falha do provedor). A falha
  do provedor não aparece no journal: vem do registro do próprio provedor; `acc` e `exh` vêm do
  journal, na ordem das tentativas do provedor;
* o desfecho: `{"r": "ok", "v": valor}` ou `{"r": "fail"}`.
"""

from __future__ import annotations

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "..", "runtimes", "python"))

from aletheia_runtime.__main__ import load_program  # noqa: E402
from aletheia_runtime.providers import Completion, ProviderError  # noqa: E402
from aletheia_runtime.runtime import RtErr, Runtime  # noqa: E402
from aletheia_runtime.shape import from_arg, proposal_from_json  # noqa: E402
from aletheia_runtime.values import Adt, Cap  # noqa: E402
from aletheia_runtime.world import HostFailed  # noqa: E402

ANSWERS = ["ok", "no", "a", "zz", "bb", "no"]


def djb2(s: str) -> int:
    h = 5381
    for b in s.encode("utf-8"):
        h = (h * 33 + b) % 4294967296
    return h


def canon(v):
    """O valor no formato de `ath-flow run` (`Run.vjson`)."""
    if v is None or type(v) is bool or isinstance(v, (int, str)):
        return v
    if isinstance(v, list):
        return [canon(x) for x in v]
    if isinstance(v, Adt):
        return {"tag": v.variant, "fields": {k: canon(x) for k, x in v.fields}}
    raise TypeError(f"valor fora do mundo e4: {v!r}")


def arg1(args) -> str:
    xs = [a for a in args if isinstance(a, str)]
    return xs[0] if xs else ""


def latency(tool: str, args) -> float:
    if tool in ("get", "hold", "hold2") and "sl" in arg1(args):
        return 2.0
    if tool == "frac":
        return 0.01
    if tool == "odd":
        return 0.0123455
    if tool == "okq":
        return 1.5e-6
    return 1.0 if tool in ("okp", "pay2") else 0.0


class World:
    def __init__(self, log: list):
        self.log = log

    def trusted_snapshot(self) -> dict:
        return {"managed": [], "replicas": {}, "cpu_pct": {}, "inventories": {}}

    def state(self) -> dict:
        return {}

    def call(self, tool: str, args: list):
        vals = [a for a in args if not isinstance(a, Cap)]
        self.log.append(("call", tool, [canon(a) for a in vals]))
        x = arg1(vals)
        short = x[:12]
        lat = latency(tool, vals)
        if tool == "echo":
            if "zz" in x:
                raise HostFailed(f"echo recusou {x}")
            return short, lat
        if tool == "get":
            if "boom" in x:
                raise HostFailed(f"get recusou {x}")
            return "g" + short, lat
        if tool == "mk":
            if "zz" in x:
                raise HostFailed(f"mk recusou {x}")
            if len(x) % 2 == 0:
                return Adt("Op", "Pay", [("to", short), ("memo", "m")]), lat
            return Adt("Op", "Skip", [("why", short)]), lat
        if tool == "okp":
            return True, lat
        if tool == "okq":
            return False, lat
        if tool == "hold2":
            return "h" + short, lat
        return None, lat


def site(prompt: str):
    """O nome do primeiro campo e a chave `nome=valor;…` de todos os campos (o valor na linha
    seguinte ao cabeçalho, ou depois de `<<<`)."""
    lines = prompt.split("\n")
    fields = []
    for i, line in enumerate(lines):
        if line.startswith("### "):
            j = i + 1
            if j < len(lines) and lines[j] == "<<<":
                j += 1
            fields.append((line[4:].split(" ")[0], lines[j] if j < len(lines) else ""))
    first = fields[0][0] if fields else ""
    return first, ";".join(f"{n}={v}" for n, v in fields)


class Model:
    def __init__(self, salt: str, log: list):
        self.salt, self.log = salt, log

    def name(self) -> str:
        return "e4"

    def complete(self, req) -> Completion:
        s, key = site(req.prompt)
        r = djb2(self.salt + ":" + key) % 8
        if r == 0:
            self.log.append(("model", "err", s))
            raise ProviderError("falha do provedor e4")
        self.log.append(("model", "ok", s))
        if r == 1:
            return Completion("fora do tipo")
        return Completion(proposal_from_json(req.shape, ANSWERS[r % 6]))


def main(argv: list) -> int:
    path, rest = argv[0], argv[1:]
    salt, raw = "", []
    i = 0
    while i < len(rest):
        if rest[i] == "--salt":
            salt = rest[i + 1]
        elif rest[i] == "--arg-json":
            raw.append(json.loads(rest[i + 1]))
        i += 2
    prog = load_program(path)
    params = prog.agents["A"]["handlers"]["go"][1]
    args = [from_arg(shape, j) if shape is not None else j for (_, shape, _), j in zip(params, raw)]
    log: list = []
    rt = Runtime(prog, World(log), Model(salt, log))
    try:
        res = {"r": "ok", "v": canon(rt.run("A", "go", args))}
    except RtErr as e:
        res = {"r": "fail", "code": e.code}
    decs = [e for e in rt.journal.entries if e["kind"] in ("endorse", "refine_exhausted")]
    trace, k = [], 0
    for ev in log:
        if ev[0] == "call":
            trace.append({"call": ev[1], "args": ev[2]})
        elif ev[2].startswith("s"):
            continue  # `sample`: sem decisão de endosso
        elif ev[1] == "err":
            trace.append({"dec": "err"})
        else:
            if k >= len(decs):
                print(json.dumps({"error": "tentativa do provedor sem decisão no journal"}))
                return 3
            d = decs[k]
            k += 1
            if d["kind"] == "endorse":
                trace.append({"dec": "acc", "value": d["detail"]["value"]})
            else:
                trace.append({"dec": "exh"})
    if k != len(decs):
        print(json.dumps({"error": "decisão no journal sem tentativa do provedor"}))
        return 3
    print(json.dumps({"trace": trace, "result": res}, ensure_ascii=False, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

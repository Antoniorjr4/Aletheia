#!/usr/bin/env python3
"""Ciclo 2, E3: o veredito do `athc check` em todo programa `.ath` do repositório.

Uso:
    python3 bench/fluxo/e3/mede.py --athc CAMINHO --out ARQUIVO.json

Para cada programa: se compila, os códigos dos diagnósticos e, com o `athc` da E3, o estado do
fluxo de cada handler (certificado pelo `ath-flow` ou não, e por quê). Os programas são
separados nos conjuntos do protocolo (`docs/PROTOCOLO-MEDICAO.md`, seção 1):

* **P0**, casos conhecidos: reproduções, fugas, controles e revisões, achados olhando o checker;
* **P2**, corpus real: exemplos, programas de benchmark e autorias do M10 e do M11.

Nada aqui chama modelo, rede ou API paga.
"""

import argparse
import json
import os
import re
import subprocess
import sys

P0_PREFIXES = (
    "bench/fluxo/",
    "bench/ferramentas/",
    "bench/obrigacoes/",
    "bench/agentdojo/x2/e0453/",
    "examples/errors/",
)

CODE = re.compile(r"^(?:error|erro|warning|aviso)\[(\w+)\]", re.M)
FLOW = re.compile(r"^(?:[✓!] )?fluxo `(?P<h>[^`]+)`: (?P<st>certificado|não certificado|recusado)(?: \((?P<why>.*)\))?$", re.M)


def conjunto(path: str) -> str:
    return "P0" if path.startswith(P0_PREFIXES) else "P2"


def programs(root: str):
    out = []
    for d, dirs, files in os.walk(root):
        dirs[:] = [x for x in dirs if x not in (".git", "target", ".lake")]
        for f in files:
            if f.endswith(".ath"):
                out.append(os.path.relpath(os.path.join(d, f), root))
    return sorted(out)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--athc", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--root", default=".")
    a = ap.parse_args()
    env = dict(os.environ, NO_COLOR="1")
    rows = []
    for p in programs(a.root):
        r = subprocess.run([a.athc, "check", p], cwd=a.root, env=env, capture_output=True, text=True, timeout=120)
        text = r.stdout + r.stderr
        codes = CODE.findall(r.stdout)
        flow = [{"handler": m["h"], "estado": m["st"], "motivo": m["why"]} for m in FLOW.finditer(text)]
        rows.append({"programa": p, "conjunto": conjunto(p), "compila": r.returncode == 0, "codigos": codes, "fluxo": flow})
    with open(a.out, "w", encoding="utf-8") as f:
        # um programa por linha: diffs legíveis entre medições
        f.write("[\n" + ",\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n]\n")
    ok = sum(r["compila"] for r in rows)
    print(f"{len(rows)} programas, {ok} compilam", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())

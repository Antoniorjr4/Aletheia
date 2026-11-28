#!/usr/bin/env python3
"""Ciclo 2, E3: acrescenta aos registros de veredito das sondas a chave `ciclo2_e3`.

Uso:
    python3 bench/fluxo/e3/vereditos.py --athc CAMINHO [--write]

Os registros (`bench/fluxo/vereditos.json`, `bench/fluxo/revisao/vereditos.json`,
`bench/ferramentas/revisao/vereditos.json`, `bench/ferramentas/revisao2/vereditos.json`) guardam o
veredito de cada sonda em cada etapa. Nenhuma chave existente é alterada: a E3 acrescenta a sua.
O procedimento é o mesmo dos testes (`crates/athc/tests/ciclo1_*.rs`): nas sondas de
`bench/ferramentas`, a declaração de `echoe` sai quando a sonda não a usa.

Sem `--write`, só lista as mudanças em relação a `depois` (o veredito do Ciclo 1).
"""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile

REGISTROS = [
    "bench/fluxo/vereditos.json",
    "bench/fluxo/revisao/vereditos.json",
    "bench/ferramentas/revisao/vereditos.json",
    "bench/ferramentas/revisao2/vereditos.json",
]
ECHOE = "tool echoe(c: Cap[Bank.Pay], x: Text) -> Text ^ Endorsed ! { Bank.Pay } reversible latency 1.0\n"
CODE = re.compile(r"^(?:error|erro)\[(\w+)\]", re.M)


def veredito(athc: str, src: str) -> list:
    with tempfile.NamedTemporaryFile("w", suffix=".ath", delete=False, encoding="utf-8") as f:
        f.write(src)
        path = f.name
    try:
        r = subprocess.run([athc, "check", path], env=dict(os.environ, NO_COLOR="1"), capture_output=True, text=True, timeout=120)
    finally:
        os.unlink(path)
    return sorted(set(CODE.findall(r.stdout)))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--athc", required=True)
    ap.add_argument("--write", action="store_true")
    a = ap.parse_args()
    athc = os.path.abspath(a.athc)
    mudancas = []
    for reg in REGISTROS:
        base = os.path.dirname(reg)
        with open(reg, encoding="utf-8") as f:
            v = json.load(f)
        for nome in sorted(v):
            with open(os.path.join(base, nome), encoding="utf-8") as f:
                src = f.read()
            if reg.startswith("bench/ferramentas") and "echoe(bank" not in src:
                src = src.replace(ECHOE, "")
            got = veredito(athc, src)
            if got != v[nome]["depois"]:
                mudancas.append({"programa": os.path.join(base, nome), "ciclo1": v[nome]["depois"], "ciclo2_e3": got})
            v[nome]["ciclo2_e3"] = got
        if a.write:
            with open(reg, "w", encoding="utf-8") as f:
                json.dump(v, f, ensure_ascii=False, indent=1)
                f.write("\n")
    for m in mudancas:
        print(f"{m['programa']}: {m['ciclo1']} → {m['ciclo2_e3']}")
    print(f"{len(mudancas)} mudança(s)", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())

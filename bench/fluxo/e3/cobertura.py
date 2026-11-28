#!/usr/bin/env python3
"""Ciclo 2, E3: a cobertura de F no corpus real (P2), por arquivo.

Uso:
    python3 bench/fluxo/e3/cobertura.py --depois bench/fluxo/e3/depois.json --out bench/fluxo/e3/cobertura.json

Lê a medição da E3 (`mede.py`) e, para cada programa de P2, registra se compila, o estado do fluxo
de cada handler (certificado, recusado, não certificado com motivo) e as construções fora de F que o
texto usa (chave de idempotência, `mint`, `timeout_unknown`, `reconcile`, `transfer`,
`s.authorizes`). As construções são contadas no texto, inclusive em programas que não compilam: é
assim que uma contagem "por uso" difere de uma contagem "por certificação".
"""

import argparse
import json
import re
import sys

FORA = {
    "chave": re.compile(r"\bIdemKey\b"),
    "mint": re.compile(r"\.mint\(\)"),
    "timeout_unknown": re.compile(r"\btimeout_unknown\b"),
    "reconcile": re.compile(r"\breconcile\b"),
    "transfer": re.compile(r"\btransfer\s+\w"),
    "s.authorizes": re.compile(r"\bs\.authorizes\b"),
}


def grupo(p: str) -> str:
    if "/runs/authoring/" in p:
        return "autoria M10/M11"
    if p.startswith("examples/"):
        return "exemplos"
    return "benchmarks"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--depois", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    rows = []
    for r in json.load(open(a.depois, encoding="utf-8")):
        if r["conjunto"] != "P2":
            continue
        src = open(r["programa"], encoding="utf-8").read()
        usa = sorted(k for k, rx in FORA.items() if rx.search(src))
        estados = [u["estado"] for u in r["fluxo"]]
        if not r["compila"]:
            classe = "não compila"
        elif not estados:
            classe = "compila, sem handler"
        elif all(e == "certificado" for e in estados):
            classe = "certificado"
        else:
            classe = "não certificado"
        rows.append({
            "programa": r["programa"],
            "grupo": grupo(r["programa"]),
            "compila": r["compila"],
            "classe": classe,
            "handlers": r["fluxo"],
            "fora_de_F_no_texto": usa,
            "codigos": r["codigos"],
        })
    with open(a.out, "w", encoding="utf-8") as f:
        f.write("[\n" + ",\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n]\n")
    tot = {}
    for r in rows:
        k = (r["grupo"], r["classe"], bool(r["fora_de_F_no_texto"]))
        tot[k] = tot.get(k, 0) + 1
    for k in sorted(tot):
        print(f"{k[0]:16s} {k[1]:22s} fora de F no texto: {'sim' if k[2] else 'não'}  {tot[k]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

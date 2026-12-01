#!/usr/bin/env python3
"""Ciclo 2, E2: confere a medição do corpus com F₂ desligado (o padrão).

    python3 bench/fluxo/e2/confere_padrao.py /tmp/e3.json

Duas condições:

1. a medição é exatamente `bench/fluxo/e2/padrao.json`;
2. restrita aos programas de `bench/fluxo/e3/depois.json`, é exatamente `depois.json`: a E2 só
   acrescenta programas (`examples/ciclo2/remediate.ath` e `bench/m1/aletheia/ciclo2/agent.ath`),
   e o veredito dos que já existiam não muda. A régua da E3 fica intacta.
"""

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def main(path: str) -> int:
    agora = json.load(open(path, encoding="utf-8"))
    padrao = json.load(open(os.path.join(HERE, "padrao.json"), encoding="utf-8"))
    depois = json.load(open(os.path.join(HERE, "..", "e3", "depois.json"), encoding="utf-8"))
    if agora != padrao:
        print("o veredito de algum programa mudou em relação a bench/fluxo/e2/padrao.json: refaça a medição e justifique")
        return 1
    antigos = {p["programa"] for p in depois}
    restrita = [p for p in agora if p["programa"] in antigos]
    if restrita != depois:
        print("restrita aos programas da E3, a medição difere de bench/fluxo/e3/depois.json")
        return 1
    novos = sorted(p["programa"] for p in agora if p["programa"] not in antigos)
    print(f"ok: {len(agora)} programas; {len(restrita)} idênticos à E3; novos: {novos}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))

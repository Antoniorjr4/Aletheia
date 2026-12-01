#!/usr/bin/env python3
"""Ciclo 2, E2: confere a medição do corpus com F₂ desligado (o padrão).

    python3 bench/fluxo/e2/confere_padrao.py /tmp/e3.json

Três condições:

1. restrita aos programas de `bench/fluxo/e2/padrao.json`, a medição é exatamente `padrao.json`
   (os 713 programas do Ciclo 2, na mesma ordem, com o mesmo veredito). `padrao.json` não muda;
2. restrita aos programas de `bench/fluxo/e3/depois.json`, é exatamente `depois.json`: a E2 só
   acrescentou programas (`examples/ciclo2/remediate.ath` e `bench/m1/aletheia/ciclo2/agent.ath`),
   e o veredito dos que já existiam não muda. A régua da E3 fica intacta;
3. todo programa medido que não está em `padrao.json` está no inventário independente
   `bench/fluxo/posteriores/inventario.json`, com exatamente o veredito registrado lá, e todo
   programa do inventário foi medido. (Λgent-01, 01/12/2026: antes, a condição 1 era a igualdade
   da medição inteira, e qualquer programa novo no repositório a quebrava.)

Um programa histórico que some, muda de veredito ou muda de ordem é erro; um programa novo fora do
inventário é erro; um programa no inventário e em `padrao.json` é erro.
"""

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
CAMPOS = ("programa", "conjunto", "compila", "codigos", "fluxo")


def confere(agora, padrao, depois, inventario):
    """Os erros da medição `agora` (lista vazia: está conforme)."""
    erros = []
    nomes = [p["programa"] for p in agora]
    if len(set(nomes)) != len(nomes):
        erros.append("a medição repete algum programa")
    historicos = {p["programa"] for p in padrao}
    if [p for p in agora if p["programa"] in historicos] != padrao:
        erros.append(
            "restrita aos programas históricos, a medição difere de bench/fluxo/e2/padrao.json "
            "(veredito, ordem ou programa ausente): refaça a medição e justifique"
        )
    antigos = {p["programa"] for p in depois}
    if not antigos <= historicos:
        erros.append("bench/fluxo/e3/depois.json tem programa fora de bench/fluxo/e2/padrao.json")
    if [p for p in agora if p["programa"] in antigos] != depois:
        erros.append("restrita aos programas da E3, a medição difere de bench/fluxo/e3/depois.json")
    registrados = {}
    for p in inventario:
        nome = p.get("programa")
        if nome in registrados:
            erros.append(f"o inventário repete {nome}")
        if nome in historicos:
            erros.append(f"{nome} está no inventário e em padrao.json: o inventário é só dos programas posteriores")
        registrados[nome] = {k: p.get(k) for k in CAMPOS}
    medidos = {p["programa"]: p for p in agora if p["programa"] not in historicos}
    for nome in sorted(medidos):
        if nome not in registrados:
            erros.append(f"programa novo fora do inventário: {nome} (registre em bench/fluxo/posteriores/inventario.json)")
        elif medidos[nome] != registrados[nome]:
            erros.append(f"o veredito de {nome} difere do inventário")
    for nome in sorted(set(registrados) - set(medidos)):
        erros.append(f"{nome} está no inventário e não foi medido")
    return erros


def main(path: str) -> int:
    agora = json.load(open(path, encoding="utf-8"))
    padrao = json.load(open(os.path.join(HERE, "padrao.json"), encoding="utf-8"))
    depois = json.load(open(os.path.join(HERE, "..", "e3", "depois.json"), encoding="utf-8"))
    inventario = json.load(open(os.path.join(HERE, "..", "posteriores", "inventario.json"), encoding="utf-8"))["programas"]
    erros = confere(agora, padrao, depois, inventario)
    for e in erros:
        print(e)
    if erros:
        return 1
    novos = sorted(p["programa"] for p in agora if p["programa"] not in {q["programa"] for q in padrao})
    print(f"ok: {len(agora)} programas; {len(padrao)} idênticos ao padrão do Ciclo 2; {len(depois)} idênticos à E3; posteriores: {novos}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))

#!/usr/bin/env python3
"""Contagem textual das declarações explícitas de rótulo no retorno de ferramentas.

Uso: python3 bench/fluxo/rotulos_explicitos.py [raiz] > bench/fluxo/rotulos_explicitos.json

Lê todo `.ath` versionado e conta as declarações `tool nome(...) -> T ^ Rótulo`. Separa as que
têm argumento de dado (qualquer parâmetro que não seja `Cap[...]` nem `IdemKey`), porque só
nelas o rótulo declarado pode ficar acima do que os argumentos sustentam.

É contagem por expressão regular sobre o texto, não pelo parser do `athc`: serve para dimensionar
a decisão de docs/DECISAO-ROTULOS.md, não para decidir veredito de programa algum.
"""
import collections
import json
import os
import re
import sys

DECL = re.compile(r"^\s*tool\s+(\w+)\s*\(([^)]*)\)\s*->\s*([^!{\n]*)", re.M)
ROTULO = re.compile(r"\^\s*(Trusted|Public|Internal|Endorsed|Untrusted|Secret)")
SEM_DADO = re.compile(r":\s*(own\s+)?(Cap\[|IdemKey)")
SOBEM = ("Trusted", "Public", "Internal")


def grupo(rel):
    partes = rel.split(os.sep)
    return os.sep.join(partes[:2]) if len(partes) > 2 else partes[0]


def main(raiz):
    arquivos = 0
    ferramentas = 0
    explicitos = collections.Counter()
    com_dado = collections.Counter()
    por_pasta = collections.defaultdict(collections.Counter)
    nomes = collections.defaultdict(collections.Counter)
    for pasta, subs, fs in os.walk(raiz):
        subs[:] = sorted(s for s in subs if s not in (".git", "target"))
        for f in sorted(fs):
            if not f.endswith(".ath"):
                continue
            arquivos += 1
            caminho = os.path.join(pasta, f)
            rel = os.path.relpath(caminho, raiz)
            texto = open(caminho, encoding="utf-8", errors="replace").read()
            for m in DECL.finditer(texto):
                ferramentas += 1
                nome, params, ret = m.groups()
                dados = [p for p in params.split(",") if p.strip() and not SEM_DADO.search(p)]
                for rot in ROTULO.findall(ret):
                    explicitos[rot] += 1
                    if rot in SOBEM and dados:
                        com_dado[rot] += 1
                        por_pasta[grupo(rel)][rot] += 1
                        nomes[grupo(rel)][nome] += 1
    json.dump(
        {
            "arquivos_ath": arquivos,
            "declaracoes_de_ferramenta": ferramentas,
            "retorno_com_rotulo_explicito": dict(sorted(explicitos.items())),
            "explicito_que_pode_subir_com_argumento_de_dado": dict(sorted(com_dado.items())),
            "por_pasta": {k: dict(sorted(v.items())) for k, v in sorted(por_pasta.items())},
            "ferramentas_por_pasta": {k: dict(sorted(v.items())) for k, v in sorted(nomes.items())},
        },
        sys.stdout,
        ensure_ascii=False,
        indent=1,
    )
    sys.stdout.write("\n")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else ".")

#!/usr/bin/env python3
"""Λgent-01: a execução terminou, ou ficou alguma obrigação para um humano?

    python3 examples/agent01/estado.py execução.wal

`athc run` sai com 0 quando o programa termina, inclusive quando o tratador transferiu uma
obrigação de resultado desconhecido (`transfer p`). Quem opera o Λgent-01 não decide pelo código de
saída do `athc`: decide por este, que lê o WAL.

    0  concluída: toda operação com chave tem desfecho com evidência
    3  NÃO concluída: há obrigação transferida (o efeito pode ter acontecido; conferir no
       provedor) ou intenção sem desfecho (a execução foi interrompida; retomar com `athc resume`)
    2  o WAL não pôde ser lido

Imprime um JSON com as chaves em cada situação. Não altera nada e não fala com ninguém.
"""
import json
import sys


def estado(linhas):
    transferidas, abertas, motivo = [], [], {}
    for linha in linhas:
        e = json.loads(linha)
        k = e.get("detail", {}).get("key")
        if e["kind"] == "intent":
            abertas.append(k)
        elif e["kind"] == "close":
            abertas = [x for x in abertas if x != k]
            transferidas = [x for x in transferidas if x != k]
        elif e["kind"] == "escalate":
            abertas = [x for x in abertas if x != k]
            if k not in transferidas:
                transferidas.append(k)
            motivo[k] = e["detail"].get("reason")
    return {
        "concluida": not transferidas and not abertas,
        "transferidas": [{"chave": k, "motivo": motivo.get(k)} for k in transferidas],
        "sem_desfecho": abertas,
    }


def main():
    try:
        with open(sys.argv[1], encoding="utf-8") as f:
            linhas = [l for l in f.read().split("\n") if l.strip()]
        r = estado(linhas)
    except (OSError, ValueError, KeyError, IndexError) as e:
        print(json.dumps({"erro": str(e)}, ensure_ascii=False))
        return 2
    print(json.dumps(r, ensure_ascii=False))
    return 0 if r["concluida"] else 3


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Λgent-01: a execução terminou, ou ficou alguma coisa para um humano?

    python3 examples/agent01/estado.py execução.wal journal-do-último-passo.jsonl

`athc run` sai com 0 quando o programa termina, inclusive quando o tratador transferiu uma
obrigação de resultado desconhecido (`transfer p`). Quem opera o Λgent-01 não decide pelo código de
saída do `athc`: decide por este, que lê o WAL e o journal do último `athc run` ou `athc resume`.

O WAL sozinho não basta: ele registra as operações com chave, não o fim do programa. Uma execução
morta entre a cobrança e o estorno deixa um WAL sem nada em aberto. Por isso o journal é exigido.

    0  concluída: o programa chegou ao fim (`end`, sem desvio do tratador) e toda operação com
       chave tem desfecho com evidência
    1  falhou: o programa abortou (`abort`) e nada ficou em aberto; a operação recusada não foi
       aplicada
    3  NÃO concluída, exige um humano ou a retomada:
         - há obrigação transferida (o efeito pode ter acontecido; conferir no provedor);
         - há intenção sem desfecho, ou o journal não tem fim (a execução foi interrompida;
           retomar com `athc resume`, não só `athc recover`);
         - o tratador encerrou a execução (`transfer`): mesmo que a obrigação tenha sido fechada
           depois por `athc recover`, o programa não continuou (não conferiu o estoque, não
           estornou)
    2  o WAL ou o journal não pôde ser lido

Imprime um JSON. Não altera nada e não fala com ninguém.

Limite: este utilitário lê o que o agente registrou. Ele não vê o que o agente não sabe (por
exemplo, uma cobrança duplicada por um relógio local errado: `docs/AGENT-01.md`, riscos residuais).
"""
import json
import sys


def linhas(path):
    with open(path, encoding="utf-8") as f:
        return [json.loads(l) for l in f.read().split("\n") if l.strip()]


def estado(wal, journal):
    transferidas, abertas, motivo = [], [], {}
    for e in wal:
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
    fim = next((e for e in reversed(journal) if e["kind"] in ("end", "abort")), None)
    if fim is None:
        programa = "interrompido"
    elif fim["kind"] == "abort":
        programa = "abortou"
    elif fim["detail"].get("aborted_by_handler"):
        programa = "encerrado pelo tratador"
    else:
        programa = "terminou"
    pendente = bool(transferidas or abertas)
    if programa == "terminou" and not pendente:
        saida = 0
    elif programa == "abortou" and not pendente:
        saida = 1
    else:
        saida = 3
    return saida, {
        "concluida": saida == 0,
        "programa": programa,
        "transferidas": [{"chave": k, "motivo": motivo.get(k)} for k in transferidas],
        "sem_desfecho": abertas,
    }


def main():
    try:
        saida, r = estado(linhas(sys.argv[1]), linhas(sys.argv[2]))
    except (OSError, ValueError, KeyError, IndexError, TypeError) as e:
        print(json.dumps({"erro": str(e)}, ensure_ascii=False))
        return 2
    print(json.dumps(r, ensure_ascii=False))
    return saida


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Λgent-01: a execução terminou, ou ficou alguma coisa para um humano?

    python3 examples/agent01/estado.py execução.wal journal-do-último-passo.jsonl

`athc run` sai com 0 quando o programa termina, inclusive quando o tratador transferiu uma
obrigação de resultado desconhecido (`transfer p`). Quem opera o Λgent-01 não decide pelo código de
saída do `athc`: decide por este, que lê o WAL e o journal do último `athc run` ou `athc resume`.

O WAL sozinho não basta: ele registra as operações com chave, não o fim do programa. Uma execução
morta entre a cobrança e o estorno deixa um WAL sem nada em aberto. Por isso o journal é exigido.

    0  concluída: o programa chegou ao fim (`end` é a última entrada do journal, sem desvio do
       tratador) e toda operação com chave tem desfecho com evidência
    1  falhou sem efeito: o programa abortou (`abort`), nada ficou em aberto e NENHUMA operação
       com chave foi aplicada
    3  NÃO concluída, exige um humano ou a retomada. Qualquer um destes:
         - há obrigação transferida (o efeito pode ter acontecido; conferir no provedor);
         - há intenção sem desfecho, ou o journal não termina em `end`/`abort` (a execução foi
           interrompida; retomar com `athc resume`, não só `athc recover`);
         - o tratador encerrou a execução (`transfer`): mesmo que a obrigação tenha sido fechada
           depois por `athc recover`, o programa não continuou;
         - o programa abortou DEPOIS de uma operação aplicada (por exemplo: cobrou, e o estorno
           foi recusado): o que foi aplicado ficou sem a continuação do programa;
         - o WAL tem saga aberta, pendente ou com resíduo
    2  o WAL ou o journal não pôde ser lido, ou o journal não é desta execução (agente, evento
       ou argumentos diferentes dos do cabeçalho do WAL)

Imprime um JSON. Não altera nada e não fala com ninguém.

Limites:
  * o journal não traz o identificador da execução. A conferência com o WAL é pelo agente, pelo
    evento e pelos argumentos: dois pedidos idênticos não são distinguidos. Use um journal por
    execução (`--journal`), nunca o padrão compartilhado;
  * este utilitário lê o que o agente registrou. Ele não vê o que o agente não sabe (por exemplo,
    uma cobrança duplicada por um relógio local errado: `docs/AGENT-01.md`, riscos residuais).
"""
import json
import sys


def linhas(path):
    with open(path, encoding="utf-8") as f:
        return [json.loads(l) for l in f.read().split("\n") if l.strip()]


class OutraExecucao(Exception):
    pass


def estado(wal, journal):
    if not wal or wal[0].get("kind") not in ("run", "run-keyids1"):
        raise OutraExecucao("o WAL não começa pelo cabeçalho de uma execução")
    cabeca = wal[0]["detail"]
    inicio = next((e for e in journal if e["kind"] == "start"), None)
    if inicio is None or any(inicio["detail"].get(k) != cabeca.get(k) for k in ("agent", "event", "args")):
        raise OutraExecucao("o journal não é o desta execução (agente, evento ou argumentos diferentes dos do WAL)")
    transferidas, abertas, motivo, aplicadas = [], [], {}, []
    sagas, residuo = set(), False
    for e in wal[1:]:
        d = e.get("detail", {})
        k = d.get("key")
        if e["kind"] == "intent":
            abertas.append(k)
        elif e["kind"] == "close":
            abertas = [x for x in abertas if x != k]
            transferidas = [x for x in transferidas if x != k]
            if d.get("status") == "done" and k not in aplicadas:
                aplicadas.append(k)
        elif e["kind"] == "escalate":
            abertas = [x for x in abertas if x != k]
            if k not in transferidas:
                transferidas.append(k)
            motivo[k] = d.get("reason")
        elif e["kind"] == "saga_begin":
            sagas.add(d.get("saga"))
        elif e["kind"] == "saga_end":
            sagas.discard(d.get("saga"))
            residuo = residuo or bool(d.get("residual"))
        elif e["kind"] == "saga_pending":
            residuo = True
    ultimo = journal[-1] if journal else None
    if ultimo is None or ultimo["kind"] not in ("end", "abort"):
        programa = "interrompido"
    elif ultimo["kind"] == "abort":
        programa = "abortou"
    elif ultimo["detail"].get("aborted_by_handler"):
        programa = "encerrado pelo tratador"
    else:
        programa = "terminou"
    pendente = bool(transferidas or abertas or sagas or residuo)
    if programa == "terminou" and not pendente:
        saida = 0
    elif programa == "abortou" and not pendente and not aplicadas:
        saida = 1
    else:
        saida = 3
    return saida, {
        "concluida": saida == 0,
        "programa": programa,
        "aplicadas": aplicadas,
        "transferidas": [{"chave": k, "motivo": motivo.get(k)} for k in transferidas],
        "sem_desfecho": abertas,
        "saga_em_aberto": bool(sagas or residuo),
    }


def main():
    try:
        saida, r = estado(linhas(sys.argv[1]), linhas(sys.argv[2]))
    except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError, OutraExecucao) as e:
        print(json.dumps({"erro": str(e)}, ensure_ascii=False))
        return 2
    print(json.dumps(r, ensure_ascii=False))
    return saida


if __name__ == "__main__":
    sys.exit(main())

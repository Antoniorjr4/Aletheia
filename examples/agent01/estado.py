#!/usr/bin/env python3
"""Λgent-01: a execução terminou, ou ficou alguma coisa para um humano?

    python3 examples/agent01/estado.py execução.wal journal-do-último-passo.jsonl

A fita de retomada ao lado do WAL (`execução.wal.tape`, que o `athc` grava junto com o WAL) é
lida também, e é exigida quando o WAL tem alguma operação com chave.

`athc run` sai com 0 quando o programa termina, inclusive quando o tratador transferiu uma
obrigação de resultado desconhecido (`transfer p`). Quem opera o Λgent-01 não decide pelo código de
saída do `athc`: decide por este, que lê o WAL e o journal do último `athc run` ou `athc resume`.

O WAL sozinho não basta: ele registra as operações com chave, não o fim do programa. Uma execução
morta entre a cobrança e o estorno deixa um WAL sem nada em aberto. Por isso o journal é exigido.

Este utilitário responde pela **execução** (as obrigações do WAL e o fim do programa). Se a
missão de negócio foi concluída (o cliente cobrado por um pedido atendível, ou estornado) é outra
pergunta, respondida por `missao.py` com a conciliação (`conciliacao.ath`).

    0  concluída: o programa chegou ao fim (`end` é a última entrada do journal, sem desvio do
       tratador) e toda operação com chave tem desfecho com evidência
    1  falhou sem efeito: o programa abortou (`abort`), nada ficou em aberto e NENHUMA operação
       com chave foi aplicada
    3  NÃO concluída, exige um humano. Qualquer um destes:
         - há obrigação transferida (o efeito pode ter acontecido; conferir no provedor);
         - há intenção sem desfecho, ou o journal não termina em `end`/`abort` (a execução foi
           interrompida; retomar com `athc resume`, não só `athc recover`);
         - o tratador encerrou a execução (`transfer`): mesmo que a obrigação tenha sido fechada
           depois por `athc recover`, o programa não continuou, e `athc resume` repete o desfecho
           gravado (não consulta o estoque nem estorna). O que falta é uma decisão humana, com a
           conciliação (`missao.py`) como insumo;
         - o programa abortou DEPOIS de uma operação aplicada (por exemplo: cobrou, e o estorno
           foi recusado). `athc resume` repete o aborto; o que foi aplicado ficou sem a
           continuação do programa;
         - o WAL tem saga aberta, pendente ou com resíduo
    2  o WAL ou o journal não pôde ser lido ou não confere: cadeia de hashes quebrada; registro
       sem os campos esperados; o journal não é desta execução (agente, evento ou argumentos
       diferentes dos do cabeçalho do WAL); chaves divergentes (uma chave em um e não no outro,
       ou a mesma chave com argumentos diferentes); WAL incompleto (o journal ou a fita registram
       o envio, o desfecho ou a transferência de uma operação que o WAL não tem); fita ausente,
       de outra execução (`run`, `program`) ou com outro resultado que o journal para a mesma
       operação; o journal registra a resposta de uma operação que, no WAL, só foi fechada pela
       recuperação (`athc recover`): o journal é de outro processo

Imprime um JSON. Não altera nada e não fala com ninguém.

Uma operação conta como **aplicada** quando o WAL a fecha com qualquer estado que não seja
`failed` (hoje só existe `done`; um estado novo não é lido como "não aplicada").

A ligação entre os arquivos é uma corrente: o WAL e a fita pelo identificador da execução
(`run`) e pelo programa; a fita e o journal do último passo pelo segmento da fita desse passo
(a fita marca cada retomada): cada chamada do journal é, na ordem, um retorno ao vivo do segmento
(mesma ferramenta, chave, duração medida em microssegundos e, se bem-sucedido, valor), e todo
retorno ao vivo bem-sucedido do segmento é uma chamada do journal (ou a operação que o tratador
reconciliou); e pelo resultado de cada operação com chave; o WAL e o journal pelas chaves, pelos argumentos e pela
evidência de cada fechamento.

Limites:
  * o journal não traz o identificador da execução (mudar o journal de todos os programas ficou
    fora da A3, por decisão de 01/12). A ligação journal × fita é por conteúdo, e por isso tem
    limites: (a) dois passos sem nenhuma chamada ao vivo bem-sucedida (só reexecução da fita, ou
    abortados antes da primeira resposta) não se distinguem, a não ser pela reexecução, que é
    conferida contra o WAL e a fita (`conferir_reexecucao`, e o desfecho de cada chave em
    `conferir_chaves`); a 5ª revisão mediu o que sobra: 388 em ~33,5 milhões de trocas de
    journal com efeito não conservador, todas 3 → 1 com o WAL já registrando a recusa; (b) a duração é medida em
    microssegundos e repete: o journal de outra execução cujo passo teve exatamente as mesmas
    chamadas, com os mesmos valores e as mesmas durações, passa. Com UMA chamada no passo, a
    revisão mediu, no provedor local, chance de 1 em 100 a 1 em 400 por par de execuções (no
    efeito medido, sempre conservador: 3 onde o journal próprio dava 3, ou 3 onde dava 1); a
    chance cai com cada chamada a mais; a operação reconciliada pelo tratador (`resolved`) casa só
    pela chave, e a última chamada de um journal interrompido (a folga da queda) não é conferida;
    (c) a fita e o journal de OUTRA execução, trocados juntos
    ao lado deste WAL, passam se as duas têm o mesmo `run` (`--run-id` repetido) e o mesmo
    programa; a fita trocada sozinha, com o mesmo `run` e programa, também passa aqui (o
    `relacao.py` a recusa pelo journal do primeiro passo). Sem `--run-id`, o `athc` sorteia um, e
    (c) não acontece. Use um journal por execução
    (`--journal`), nunca o padrão compartilhado;
  * um WAL cortado numa fronteira de registro é um prefixo íntegro da cadeia: o corte só é
    detectado quando o journal registra algo que o WAL não tem. Um WAL e um journal cortados
    juntos, no mesmo ponto, passam por uma execução interrompida (3), o que é conservador;
  * este utilitário lê o que o agente registrou. Ele não vê o que o agente não sabe (por exemplo,
    uma cobrança duplicada por um relógio local errado: `docs/AGENT-01.md`, riscos residuais).
"""
import math
import os
import sys

_AQUI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(_AQUI, "..", "..", "runtimes", "python"))

from aletheia_runtime import blake3, canon  # noqa: E402  (a mesma cadeia do runtime Python)

GENESIS = "0" * 64

# entradas do journal que mostram uma operação com chave chegando ao WAL
_COM_INTENCAO = ("tool", "tool_failed", "resolved", "timeout_unknown", "reconcile", "transfer", "resumed", "window_blocked", "replayed")


class OutraExecucao(Exception):
    pass


def linhas(path):
    with open(path, encoding="utf-8") as f:
        texto = f.read()
    return [canon.loads(l) for l in texto.split("\n") if l.strip()]


def cadeia(entradas, nome):
    """Confere o encadeamento BLAKE3 (o mesmo do ARX e do runtime Python)."""
    prev = GENESIS
    for i, e in enumerate(entradas):
        if not isinstance(e, dict) or "hash" not in e or "kind" not in e:
            raise OutraExecucao(f"{nome}: o registro {i} não tem `kind` e `hash`")
        corpo = {k: v for k, v in e.items() if k != "hash"}
        if corpo.get("prev") != prev:
            raise OutraExecucao(f"{nome}: o registro {i} não continua a cadeia (`prev`)")
        if blake3.hexdigest(canon.dumps(corpo).encode("utf-8")) != e["hash"]:
            raise OutraExecucao(f"{nome}: o hash do registro {i} não confere com o conteúdo")
        if not isinstance(e.get("detail", {}), dict):
            raise OutraExecucao(f"{nome}: o registro {i} tem `detail` que não é um objeto")
        prev = e["hash"]


def _chave(d):
    k = d.get("key")
    return k if isinstance(k, str) and k else None


def valores_da_fita(fita):
    """O resultado de cada operação com chave que a fita registra (`value` e `ret` bem-sucedido)."""
    vals = {}
    for e in fita[1:]:
        d = e.get("detail", {})
        k = d.get("key")
        if not isinstance(k, str):
            continue
        v = None
        if e["kind"] == "value" and isinstance(d.get("value"), dict):
            v = d["value"].get("t", canon.dumps(d["value"]))
        elif e["kind"] == "ret" and isinstance(d.get("r"), dict) and isinstance(d["r"].get("ok"), dict):
            v = d["r"]["ok"].get("t", canon.dumps(d["r"]["ok"]))
        elif e["kind"] == "ret":
            vals.setdefault(k, set())
        if v is not None:
            vals.setdefault(k, set()).add(v)
    return vals


def conferir_fita(wal, fita):
    """A fita é desta execução (`run`, `program`), íntegra, e não contradiz a si mesma."""
    cadeia(fita, "fita")
    origem = fita[0]["detail"] if fita and fita[0]["kind"] == "origin" else None
    cabeca = wal[0]["detail"]
    if origem is None or origem.get("run") != cabeca.get("run") or origem.get("program") != cabeca.get("program"):
        raise OutraExecucao("a fita não é desta execução (`run` ou `program` diferentes dos do WAL)")
    vals = valores_da_fita(fita)
    for k, vs in vals.items():
        if len(vs) > 1:
            raise OutraExecucao(f"fita contraditória: a operação {k} tem os resultados {sorted(vs)}")
    return {k: next(iter(vs)) for k, vs in vals.items() if vs}, set(vals)


_NADA = object()


def _valor(j):
    """O valor de um retorno da fita (`resume::enc`), na forma do `result` do journal."""
    if not isinstance(j, dict) or len(j) != 1:
        return _NADA
    ((tag, x),) = j.items()
    if tag in ("i", "b", "t"):
        return x
    if tag == "u":
        return None
    if tag == "l" and isinstance(x, list):
        xs = [_valor(y) for y in x]
        return _NADA if any(y is _NADA for y in xs) else xs
    return _NADA


def segmentos(fita):
    """Os retornos AO VIVO da fita (com a duração medida, `dt_us`), por passo: o `run` e cada
    `resume` (a fita marca o início de cada retomada). Cada um: (ferramenta, chave, duração em µs,
    bem-sucedido?, valor). Os retornos sem duração (reexecução da fita, reconciliação na
    retomada) não entram."""
    segs = [[]]
    for e in fita[1:]:
        d = e.get("detail", {})
        if e.get("kind") == "resume":
            segs.append([])
        elif e.get("kind") == "ret" and isinstance(d.get("r"), dict) and isinstance(d.get("dt_us"), int):
            ok = "ok" in d["r"]
            segs[-1].append((d.get("tool"), d.get("key"), d["dt_us"], ok, _valor(d["r"]["ok"]) if ok else _NADA))
    return segs


def ligar_journal_a_fita(journal, seg, nome="journal"):
    """O journal de um passo e o segmento da fita do mesmo passo são o mesmo processo.

    * Cada chamada registrada no journal (`tool`) é, na ordem, um retorno ao vivo do segmento, com
      a mesma ferramenta, a mesma chave e a mesma duração medida em microssegundos; quando o
      retorno é bem-sucedido, com o mesmo valor (um retorno recusado pelo monitor, `R0640`, também
      tem a sua entrada `tool`). A única folga: a última chamada de um journal interrompido pode
      não ter retorno na fita (o processo grava o journal e morre antes de gravar a fita).
    * E ao contrário: todo retorno ao vivo BEM-SUCEDIDO do segmento é uma chamada do journal, ou,
      com chave, a operação que o tratador reconciliou (`resolved`). Um journal que não fez as
      chamadas que a fita registra não é o deste passo.

    Os retornos ao vivo recusados (a recusa do provedor, `R0600`) não têm entrada `tool`: ficam
    de fora do sentido inverso."""
    calls, resolvidas = [], set()
    for e in journal:
        d = e.get("detail", {})
        if e.get("kind") == "tool":
            lat = d.get("latency")
            if not isinstance(lat, (int, float)):
                raise OutraExecucao(f"{nome}: chamada sem duração registrada ({d.get('tool')})")
            calls.append((d.get("tool"), d.get("key"), math.floor(lat * 1e6 + 0.5), d.get("result")))
        elif e.get("kind") == "resolved" and d.get("status") == "done":
            resolvidas.add(d.get("key"))
    interrompido = not journal or journal[-1].get("kind") not in ("end", "abort")
    usados, i = set(), 0
    for n, (tool, key, dt, val) in enumerate(calls):
        while i < len(seg) and not (seg[i][0] == tool and seg[i][1] == key and seg[i][2] == dt):
            i += 1
        if i == len(seg):
            if interrompido and n == len(calls) - 1:
                break
            raise OutraExecucao(f"{nome} de outra execução: a chamada a `{tool}` não tem o retorno correspondente na fita")
        fval = seg[i][4]
        if seg[i][3] and not (val is _NADA or fval is _NADA or canon.dumps(val) == canon.dumps(fval)):
            raise OutraExecucao(f"{nome} de outra execução: a chamada a `{tool}` tem outro valor na fita")
        usados.add(i)
        i += 1
    for j, (tool, key, _dt, ok, _v) in enumerate(seg):
        if ok and j not in usados and not (key is not None and key in resolvidas):
            raise OutraExecucao(
                f"{nome} de outra execução: a fita registra uma chamada a `{tool}` neste passo, e o journal não"
            )


def _encerra(journal, i):
    """Depois da entrada `i`, o journal acaba (interrompido), aborta ou cai no tratador."""
    if i + 1 >= len(journal):
        return True
    s = journal[i + 1]
    return s.get("kind") == "abort" or (s.get("kind") == "end" and bool(s.get("detail", {}).get("aborted_by_handler")))


def conferir_reexecucao(journal, fita, passo, nome="journal"):
    """(quinta rodada) A reexecução da fita no journal do passo `passo` (0: o `run`; n: a n-ésima
    retomada). O `run` não tem o que reexecutar. Cada chamada sem chave reexecutada é um retorno
    de um passo anterior da fita (mesma ferramenta e mesmo contador); se esse retorno foi uma
    recusa, a reexecução a repete, e o journal aborta (ou cai no tratador) logo em seguida."""
    rets, seg = {}, 0
    for e in fita[1:]:
        if e.get("kind") == "resume":
            seg += 1
            continue
        d = e.get("detail", {})
        if seg < passo and e.get("kind") == "ret" and d.get("key") is None and isinstance(d.get("r"), dict):
            rets[(d.get("tool"), d.get("n"))] = "ok" in d["r"]
    for i, e in enumerate(journal):
        d = e.get("detail", {})
        if e.get("kind") in ("replayed", "resumed") and passo == 0:
            raise OutraExecucao(f"{nome} de outra execução: reexecuta a fita no `run`, em que não há o que reexecutar")
        if e.get("kind") == "replayed" and d.get("key") is None:
            ok = rets.get((d.get("tool"), d.get("n")))
            if ok is None:
                raise OutraExecucao(
                    f"{nome} de outra execução: reexecuta `{d.get('tool')}` ({d.get('n')}), que a fita não registra antes deste passo"
                )
            if not ok and not _encerra(journal, i):
                raise OutraExecucao(f"{nome} de outra execução: reexecuta a recusa de `{d.get('tool')}` e continua")


def conferir_chaves(wal, journal, terminou, fita=None):
    """Chaves e argumentos do journal contra os do WAL (e os resultados contra os da fita)."""
    intencoes, desfechos, escaladas, evidencias, status, transferidas = {}, set(), set(), {}, {}, set()
    for e in wal[1:]:
        k = _chave(e.get("detail", {}))
        if e["kind"] == "intent":
            if k is None:
                raise OutraExecucao("WAL: intenção sem chave")
            if k in intencoes:
                raise OutraExecucao(f"WAL: a chave {k} tem duas intenções")
            intencoes[k] = e["detail"].get("args")
        elif e["kind"] in ("close", "escalate"):
            if k is None:
                raise OutraExecucao(f"WAL: `{e['kind']}` sem chave")
            if k not in intencoes:
                raise OutraExecucao(f"WAL: desfecho da chave {k} sem intenção antes dele")
            desfechos.add(k)
            if e["kind"] == "escalate":
                escaladas.add(k)
                if e["detail"].get("reason") == "transferred":
                    transferidas.add(k)
            else:
                evidencias.setdefault(k, set()).add(e["detail"].get("evidence"))
                status[k] = e["detail"].get("status")
    cunhadas, usadas = set(), {}
    for i, e in enumerate(journal):
        d = e.get("detail", {})
        k = _chave(d)
        if k is None:
            continue
        if e["kind"] == "mint":
            cunhadas.add(k)
        elif e["kind"] in _COM_INTENCAO:
            usadas.setdefault(k, []).append(e)
        # (quinta rodada) a retomada repete o desfecho gravado: a operação que o WAL fechou como
        # falha, reexecutada, aborta (ou cai no tratador) logo em seguida; a retomada que a
        # reconcilia (`resumed`) registra o mesmo desfecho do WAL
        # e a operação transferida ao humano: a retomada repete a transferência (o tratador)
        if k in transferidas and (e["kind"] == "resumed" or (e["kind"] == "replayed" and not _encerra(journal, i))):
            raise OutraExecucao(f"chaves divergentes: o WAL transferiu {k} ao humano, e o journal a retoma e continua")
        if e["kind"] == "resumed" and k in status and d.get("outcome") not in (None, status[k]):
            raise OutraExecucao(f"chaves divergentes: a retomada registra {d.get('outcome')!r} para {k}, e o WAL {status[k]!r}")
        if e["kind"] == "replayed" and status.get(k) == "failed" and i + 1 < len(journal):
            seguinte = journal[i + 1]
            if not (seguinte["kind"] == "abort" or (seguinte["kind"] == "end" and seguinte["detail"].get("aborted_by_handler"))):
                raise OutraExecucao(
                    f"chaves divergentes: o WAL fecha {k} como falha, e o journal reexecuta a operação e continua"
                )
    for k, es in usadas.items():
        if k not in intencoes:
            raise OutraExecucao(
                f"WAL incompleto ou de outra execução: o journal registra a operação {k}, que o WAL não tem"
            )
        for e in es:
            d = e["detail"]
            if e["kind"] == "tool" and canon.dumps(d.get("args")) != canon.dumps(intencoes[k]):
                raise OutraExecucao(f"chaves divergentes: a operação {k} tem outros argumentos no journal e no WAL")
            fechou = (e["kind"] == "tool" and "result" in d) or (
                e["kind"] in ("resolved", "resumed") and d.get("status", d.get("outcome")) is not None
            )
            if fechou and k not in desfechos:
                raise OutraExecucao(f"WAL incompleto: o journal registra o desfecho de {k}, e o WAL não")
            if e["kind"] == "transfer" and k not in escaladas:
                raise OutraExecucao(f"WAL incompleto: o journal registra a transferência de {k}, e o WAL não")
            # a resposta no journal é gravada pelo mesmo processo, logo depois do `close` com a
            # evidência da resposta (`reply`) ou da reconciliação do tratador (`reconcile`). Um
            # WAL em que a operação só foi fechada pela recuperação não é o deste journal
            quer = {"tool": "reply", "resolved": "reconcile"}.get(e["kind"])
            if quer and fechou and quer not in evidencias.get(k, set()):
                raise OutraExecucao(
                    f"chaves divergentes: o journal registra a resposta de {k} neste processo, e o WAL só a fecha por "
                    f"{sorted(x for x in evidencias.get(k, set()) if x) or 'escalada'}"
                )
            if fita is not None and e["kind"] == "tool" and "result" in d and d.get("commit"):
                valores, chaves_da_fita = fita
                got = d["result"] if isinstance(d["result"], str) else canon.dumps(d["result"])
                if k not in chaves_da_fita:
                    raise OutraExecucao(f"fita incompleta ou de outra execução: ela não tem a operação {k}")
                if k in valores and valores[k] != got:
                    raise OutraExecucao(f"chaves divergentes: a operação {k} tem um resultado no journal e outro na fita")
    if fita is not None:
        for k in fita[1]:
            if k not in intencoes:
                raise OutraExecucao(f"WAL incompleto: a fita registra a operação {k}, que o WAL não tem")
    if terminou:
        # o journal de um `run` ou `resume` que chegou ao fim percorre o programa inteiro: toda
        # operação do WAL foi cunhada nele (a retomada cunha de novo as chaves já gravadas)
        for k in intencoes:
            if k not in cunhadas:
                raise OutraExecucao(f"chaves divergentes: a operação {k} do WAL não aparece no journal")


def estado(wal, journal, fita=None, exigir_fita=False):
    if not wal or wal[0].get("kind") not in ("run", "run-keyids1"):
        raise OutraExecucao("o WAL não começa pelo cabeçalho de uma execução")
    cadeia(wal, "WAL")
    cadeia(journal, "journal")
    tem_operacao = any(e.get("kind") == "intent" for e in wal[1:])
    if fita is None and exigir_fita and tem_operacao:
        raise OutraExecucao("a fita da execução (`<wal>.tape`) é exigida: o WAL tem operações com chave")
    fita_conferida = conferir_fita(wal, fita) if fita is not None else None
    if fita is not None:
        # o journal dado é o do último passo: casa com o último segmento da fita
        ligar_journal_a_fita(journal, segmentos(fita)[-1])
        conferir_reexecucao(journal, fita, sum(1 for e in fita if e.get("kind") == "resume"))
    cabeca = wal[0]["detail"]
    inicio = journal[0] if journal and journal[0]["kind"] == "start" else None
    if inicio is None or any(inicio["detail"].get(k) != cabeca.get(k) for k in ("agent", "event", "args")):
        raise OutraExecucao("o journal não é o desta execução (agente, evento ou argumentos diferentes dos do WAL)")
    ultimo = journal[-1]
    terminou = ultimo["kind"] in ("end", "abort")
    conferir_chaves(wal, journal, terminou, fita_conferida)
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
            if d.get("status") != "failed" and k not in aplicadas:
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
    if not terminou:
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
    if len(sys.argv) != 3:
        print(canon.dumps({"erro": "uso: estado.py <wal> <journal>"}))
        return 2
    try:
        fita = linhas(sys.argv[1] + ".tape") if os.path.exists(sys.argv[1] + ".tape") else None
        saida, r = estado(linhas(sys.argv[1]), linhas(sys.argv[2]), fita, exigir_fita=True)
    except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError, OutraExecucao) as e:
        print(canon.dumps({"erro": str(e)}))
        return 2
    print(canon.dumps(r))
    return saida


if __name__ == "__main__":
    sys.exit(main())

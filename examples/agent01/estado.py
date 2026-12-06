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
       diferentes dos do cabeçalho do WAL; identidade do passo com outro `run`, outro passo que o
       último da fita, ou outro `nonce` que o da marca do passo na fita); chaves divergentes (uma chave em um e não no outro,
       ou a mesma chave com argumentos diferentes); WAL incompleto (o journal ou a fita registram
       o envio, o desfecho ou a transferência de uma operação que o WAL não tem); fita ausente,
       de outra execução (`run`, `program`) ou com outro resultado que o journal para a mesma
       operação; o journal registra a resposta de uma operação que, no WAL, só foi fechada pela
       recuperação (`athc recover`): o journal é de outro processo

Imprime um JSON. Não altera nada e não fala com ninguém.

Uma operação conta como **aplicada** quando o WAL a fecha com qualquer estado que não seja
`failed` (hoje só existe `done`; um estado novo não é lido como "não aplicada").

A ligação entre os arquivos (decisão de 06/12): o WAL e a fita pelo identificador da execução
(`run`) e pelo programa; a fita e o journal pela identidade do passo, que o `athc` grava nos dois:
o `nonce` do passo na marca da fita (`origin` no passo 0, `resume` nos seguintes) e no `start` do
journal (`step`: `run`, `n`, `nonce`). O journal dado tem de ser o do ÚLTIMO passo que a fita
marca. O WAL e o journal se ligam também pelas chaves, pelos argumentos e pela evidência de cada
fechamento, e a fita e o journal pelo resultado de cada operação com chave.

A saída diz `"ligacao": "conferida"`, ou `"nao_conferida"` quando o journal não traz a identidade
do passo (gravado antes da A3) ou está vazio (o processo morreu antes de gravar o `start`; o passo
conta como interrompido). Sem ligação conferida o juízo é dado, mas `missao.py` não declara a
missão concluída.

Limites:
  * a fita e TODOS os journals de outra execução, trocados juntos ao lado deste WAL, passam se as
    duas execuções têm o mesmo `run` (o operador repetiu `--run-id`) e o mesmo programa: o WAL não
    tem `nonce` (o formato da RC4 ficou como está, por decisão de 06/12). Sem `--run-id`, o `athc`
    sorteia um, e isso não acontece. Use um journal por passo (`--journal`), nunca o padrão
    compartilhado;
  * o `nonce` não é segredo nem assinatura: quem reescreve os registros e refaz as cadeias pode
    copiá-lo (como hoje, fora do modelo de ameaça);
  * um WAL cortado numa fronteira de registro é um prefixo íntegro da cadeia: o corte só é
    detectado quando o journal registra algo que o WAL não tem. Um WAL e um journal cortados
    juntos, no mesmo ponto, passam por uma execução interrompida (3), o que é conservador;
  * este utilitário lê o que o agente registrou. Ele não vê o que o agente não sabe (por exemplo,
    uma cobrança duplicada por um relógio local errado: `docs/AGENT-01.md`, riscos residuais).
"""
import os
import sys

_AQUI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(_AQUI, "..", "..", "runtimes", "python"))

from aletheia_runtime import blake3, canon  # noqa: E402  (a mesma cadeia do runtime Python)

GENESIS = "0" * 64

# entradas do journal que mostram uma operação com chave chegando ao WAL
_COM_INTENCAO = ("tool", "tool_failed", "resolved", "timeout_unknown", "reconcile", "transfer", "resumed", "window_blocked")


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


def marcas(fita):
    """O `nonce` de cada passo que a fita marca: o `origin` (passo 0) e cada `resume` (passo n),
    em ordem. `None` numa fita gravada antes da A3 (sem nonce)."""
    out = []
    for e in fita:
        if e.get("kind") in ("origin", "resume"):
            n = e.get("detail", {}).get("nonce")
            out.append(n if isinstance(n, str) and n else None)
    return out


def _segmento_vazio(fita, passo, wal):
    """O passo `passo` não executou nada: depois da marca dele, a fita só tem (se tiver) o valor
    que `athc recover` gravou entre os passos, de uma operação que o WAL fecha pela recuperação
    (`evidence: recovery:…`). Entrada, retorno, ou valor de outra origem: o passo executou."""
    pela_recuperacao = {
        e["detail"].get("key")
        for e in wal[1:]
        if e.get("kind") == "close" and str(e.get("detail", {}).get("evidence", "")).startswith("recovery")
    }
    n = -1
    for e in fita:
        if e.get("kind") in ("origin", "resume"):
            n += 1
        elif n == passo and not (e.get("kind") == "value" and e.get("detail", {}).get("key") in pela_recuperacao):
            return False
    return 0 <= passo <= n


def ligacao(wal, journal, fita, passo=None, nome="journal"):
    """O journal é o do passo `passo` DESTA execução (A3, decisão de 06/12)?

    O `athc` grava a identidade do passo no `start` do journal (`step`: `run`, `n`, `nonce`) e o
    mesmo `nonce` na marca do passo na fita (`origin` no passo 0, `resume` nos seguintes). O
    journal é aceito como ligado quando o `run` é o do WAL, o passo é `passo` (por padrão, o último
    que a fita marca) e o `nonce` é o da marca. Qualquer diferença é journal de outra execução, ou
    de outro passo (2).

    Devolve "conferida", ou "nao_conferida" quando não há o que conferir: journal sem `step`
    (gravado antes da A3, e a marca do passo na fita também sem `nonce`) ou vazio com o passo
    tendo executado algo na fita. Sem ligação conferida, `missao.py` não declara a missão
    concluída.

    O journal VAZIO de um passo que a fita marca e em que ela não registra nada depois da marca
    (a não ser o valor que `athc recover` gravou depois, 8ª revisão) é o do processo que morreu
    entre gravar a marca e gravar o `start`: o passo não executou nada, e a ligação conta como
    conferida (7ª revisão: sem isso, a missão nunca mais podia ser concluída). O journal sem `step` num passo cuja marca na fita tem `nonce` não acontece em
    registro genuíno (o mesmo `athc` grava os dois): é de outra execução (2)."""
    ms = marcas(fita) if fita is not None else []
    if passo is None:
        passo = len(ms) - 1
    if not journal:
        vazio_genuino = fita is not None and 0 <= passo < len(ms) and ms[passo] is not None and _segmento_vazio(fita, passo, wal)
        return "conferida" if vazio_genuino else "nao_conferida"
    step = journal[0].get("detail", {}).get("step") if journal[0].get("kind") == "start" else None
    if step is None:
        if 0 <= passo < len(ms) and ms[passo] is not None:
            raise OutraExecucao(
                f"{nome} de outra execução: não traz a identidade do passo, e a marca do passo {passo} na fita traz"
            )
        return "nao_conferida"
    if not isinstance(step, dict) or not all(k in step for k in ("run", "n", "nonce")):
        raise OutraExecucao(f"{nome}: a identidade do passo (`step`) está incompleta")
    if step["run"] != wal[0]["detail"].get("run"):
        raise OutraExecucao(f"{nome} de outra execução: `run` {step['run']!r}, e o WAL é de {wal[0]['detail'].get('run')!r}")
    if fita is None:
        raise OutraExecucao(f"{nome}: traz a identidade do passo, e a fita da execução não foi dada")
    if step["n"] != passo:
        raise OutraExecucao(
            f"{nome} é do passo {step['n']}, e devia ser o do passo {passo} (a fita marca {len(ms)} passo(s)): "
            "dê o journal do último passo"
            if nome == "journal"
            else f"{nome} é do passo {step['n']}, e devia ser o do passo {passo}"
        )
    if passo >= len(ms) or ms[passo] != step["nonce"]:
        raise OutraExecucao(f"{nome} de outra execução: o `nonce` do passo {passo} não é o da fita")
    return "conferida"


def conferir_chaves(wal, journal, terminou, fita=None):
    """Chaves e argumentos do journal contra os do WAL (e os resultados contra os da fita)."""
    intencoes, desfechos, escaladas, evidencias = {}, set(), set(), {}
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
            else:
                evidencias.setdefault(k, set()).add(e["detail"].get("evidence"))
    cunhadas, usadas = set(), {}
    for e in journal:
        d = e.get("detail", {})
        k = _chave(d)
        if k is None:
            continue
        if e["kind"] == "mint":
            cunhadas.add(k)
        elif e["kind"] in _COM_INTENCAO:
            usadas.setdefault(k, []).append(e)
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
    # o journal dado é o do último passo desta execução
    lig = ligacao(wal, journal, fita)
    cabeca = wal[0]["detail"]
    # (um journal vazio: o processo morreu antes de gravar o `start` do passo; interrompido)
    inicio = journal[0] if journal and journal[0]["kind"] == "start" else None
    if journal and (inicio is None or any(inicio["detail"].get(k) != cabeca.get(k) for k in ("agent", "event", "args"))):
        raise OutraExecucao("o journal não é o desta execução (agente, evento ou argumentos diferentes dos do WAL)")
    ultimo = journal[-1] if journal else {"kind": None, "detail": {}}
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
        "ligacao": lig,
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

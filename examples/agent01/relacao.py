#!/usr/bin/env python3
"""Λgent-01 (A3): a relação confiável `payments`, montada dos registros da execução original.

    python3 examples/agent01/relacao.py --moeda brl --saida payments.json execução.wal journal.jsonl [journal.jsonl …]

Os journals são os de TODOS os passos da execução (`run`, cada `resume`), em ordem: a fita
(`execução.wal.tape`, exigida) marca cada passo com um `nonce`, e o journal de cada passo traz o
mesmo no `start` (`step`). A saída diz `ligacao`: "conferida" só quando todos o trazem.

A conciliação (`conciliacao.ath`) recebe o identificador da cobrança de um humano, como dado não
confiável, e só o liga a um pedido se o objeto lido do provedor (cliente, pedido, valor, moeda)
for uma linha desta relação, junto com o identificador. Este utilitário monta a linha a partir do
que a execução original registrou, e de nada mais:

  * cliente, pedido e valor: os argumentos da intenção da cobrança (`charge`) no WAL;
  * a moeda: a constante do contrato (`charge.send` em `cobranca.ath`), dada por `--moeda`;
  * o identificador `pi_…`: a resposta da cobrança no journal, o `observed.id` de uma resposta
    desconhecida (journal ou WAL), ou o valor que `athc recover` gravou na fita (`<wal>.tape`).

**A confiança na relação é a confiança nesses registros** (decisão de 01/12): as cadeias de hashes
do WAL, da fita e dos journals são conferidas; a fita (exigida) tem de ser desta execução (`run`,
`program`); cada journal, do mesmo agente, evento e argumentos; e um identificador diferente em
duas fontes é contradição. Um registro reescrito com a cadeia refeita não é detectado (o hash não
é assinatura), nem a troca de todos os registros por os de outra execução com o mesmo `--run-id`
(limite declarado em `estado.py`).

Sem identificador registrado (por exemplo, `500` guardado na cobrança) não há linha a montar: a
API não consulta por chave (L5), e a missão fica desconhecida, para um humano com o painel do
provedor. Dois identificadores diferentes para a mesma operação são uma contradição e um erro.

Saída: a fotografia `{"inventories": {"payments": [linha], "registros": [cabeças]}}` em `--saida`
(`registros` são as cabeças das cadeias do WAL, da fita e dos journals: o estado dos registros
sobre o qual a conciliação vai ser feita), e um JSON com a linha e os identificadores no stdout. Código: 0 linha montada; 3 nada a montar (sem cobrança registrada,
ou sem identificador); 2 registros ilegíveis, de outra execução ou contraditórios.
"""
import argparse
import os
import sys

_AQUI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, _AQUI)

import estado  # noqa: E402
from estado import OutraExecucao, canon  # noqa: E402

COBRANCA, ESTORNO = "charge", "refund"


def ler(path):
    return estado.linhas(path)


def registros(wal, journals, fita=None, exigir_fita=False):
    """O que a execução registrou sobre a cobrança e o estorno, com os identificadores."""
    if not wal or wal[0].get("kind") not in ("run", "run-keyids1"):
        raise OutraExecucao("o WAL não começa pelo cabeçalho de uma execução")
    estado.cadeia(wal, "WAL")
    cabeca = wal[0]["detail"]
    for i, j in enumerate(journals):
        estado.cadeia(j, f"journal {i}")
        # (vazio: o passo morreu antes de gravar o `start`)
        if j and (j[0]["kind"] != "start" or any(j[0]["detail"].get(k) != cabeca.get(k) for k in ("agent", "event", "args"))):
            raise OutraExecucao(f"o journal {i} não é desta execução")
    if fita is None and exigir_fita and any(e.get("kind") == "intent" for e in wal[1:]):
        raise OutraExecucao("a fita da execução (`<wal>.tape`) é exigida: o WAL tem operações com chave")
    ligacoes = []
    if fita:
        estado.conferir_fita(wal, fita)
        passos = len(estado.marcas(fita))
        if passos != len(journals):
            raise OutraExecucao(
                f"a fita tem {passos} passo(s) e foram dados {len(journals)} journal(s): dê todos, em ordem (o de um "
                "passo que a fita marca e cujo journal não existe vai como arquivo vazio; um journal vazio de um "
                "passo que a fita não marca não é um passo)"
            )
    for i, j in enumerate(journals):
        ligacoes.append(estado.ligacao(wal, j, fita, i, f"journal {i}"))
    ops = {}
    for e in wal[1:]:
        d = e.get("detail", {})
        if e["kind"] == "intent" and d.get("tool") in (COBRANCA, ESTORNO) and d.get("tool") not in ops:
            ops[d["tool"]] = (d.get("key"), d.get("args"))
    ids = {}

    def achou(k, v, fonte):
        if isinstance(k, str) and isinstance(v, str) and v:
            ids.setdefault(k, {}).setdefault(v, []).append(fonte)

    for i, j in enumerate(journals):
        for e in j:
            d = e.get("detail", {})
            k = d.get("key")
            if e["kind"] == "tool" and isinstance(d.get("result"), str):
                achou(k, d["result"], f"journal {i}: resposta")
            obs = d.get("observed")
            if isinstance(obs, dict):
                achou(k, obs.get("id"), f"journal {i}: observed.id")
    for e in wal[1:]:
        obs = e.get("detail", {}).get("observed")
        if isinstance(obs, dict):
            achou(e["detail"].get("key"), obs.get("id"), "WAL: observed.id")
    for e in fita or []:
        d = e.get("detail", {})
        if e["kind"] == "value" and isinstance(d.get("value"), dict):
            achou(d.get("key"), d["value"].get("t"), "fita: valor da recuperação")
        if e["kind"] == "ret" and isinstance(d.get("r"), dict) and isinstance(d["r"].get("ok"), dict):
            achou(d.get("key"), d["r"]["ok"].get("t"), "fita: resposta")

    def unico(tool):
        if tool not in ops:
            return None, []
        k = ops[tool][0]
        achados = ids.get(k, {})
        if len(achados) > 1:
            raise OutraExecucao(f"registros contraditórios: {tool} ({k}) tem os identificadores {sorted(achados)}")
        return next(iter(achados.items()), (None, []))

    # a relação vale o que vale a ligação de TODOS os journals: um só sem ela, e não está conferida
    lig = "conferida" if fita and ligacoes and all(x == "conferida" for x in ligacoes) else "nao_conferida"
    out = {"cobranca": None, "estorno": None, "ligacao": lig}
    if COBRANCA in ops:
        k, args = ops[COBRANCA]
        if not (isinstance(args, list) and len(args) == 5):
            raise OutraExecucao("a intenção da cobrança não tem os argumentos de `charge`")
        pid, fontes = unico(COBRANCA)
        out["cobranca"] = {"chave": k, "cliente": args[1], "valor": args[2], "pedido": args[3], "id": pid, "fontes": fontes}
    if ESTORNO in ops:
        k, args = ops[ESTORNO]
        rid, fontes = unico(ESTORNO)
        alvo = args[1] if isinstance(args, list) and len(args) == 3 else None
        cobrada = out["cobranca"]["id"] if out["cobranca"] else None
        if alvo is None or (cobrada is not None and alvo != cobrada):
            raise OutraExecucao(f"registros contraditórios: o estorno é de {alvo!r}, e a cobrança registrada é {cobrada!r}")
        out["estorno"] = {"chave": k, "da_cobranca": alvo, "id": rid, "fontes": fontes}
    return out


def cabecas(wal, journals, fita):
    """O estado dos registros sobre o qual a relação foi montada: a cabeça de cada cadeia. Vai na
    fotografia (`registros`) e volta no journal da conciliação; `missao.py` confere que a
    conciliação que vale foi feita sobre os registros de agora (nada mudou desde ela)."""
    out = [f"wal:{wal[-1]['hash']}"]
    if fita:
        out.append(f"fita:{fita[-1]['hash']}")
    out += [f"journal{i}:{j[-1]['hash']}" for i, j in enumerate(journals) if j]
    return sorted(out)


def linha(r, moeda):
    c = r["cobranca"]
    return "|".join([str(c["cliente"]), str(c["pedido"]), str(c["valor"]), moeda, str(c["id"])])


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--moeda", required=True)
    ap.add_argument("--saida", required=True)
    ap.add_argument("wal")
    ap.add_argument("journals", nargs="+")
    a = ap.parse_args()
    try:
        fita = ler(a.wal + ".tape") if os.path.exists(a.wal + ".tape") else None
        r = registros(ler(a.wal), [ler(j) for j in a.journals], fita, exigir_fita=True)
    except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError, OutraExecucao) as e:
        print(canon.dumps({"erro": str(e)}))
        return 2
    if r["cobranca"] is None:
        print(canon.dumps({"linha": None, "motivo": "nenhuma cobrança registrada: nada a conciliar"}))
        return 3
    if r["cobranca"]["id"] is None:
        print(canon.dumps({"linha": None, "motivo": "sem identificador registrado: a missão é desconhecida (L5)", "registros": r}))
        return 3
    row = linha(r, a.moeda)
    regs = cabecas(ler(a.wal), [ler(j) for j in a.journals], fita)
    with open(a.saida, "w", encoding="utf-8") as f:
        f.write(canon.dumps({"inventories": {"payments": [row], "registros": regs}}) + "\n")
    print(canon.dumps({"linha": row, "payment": r["cobranca"]["id"], "refund": (r["estorno"] or {}).get("id"), "registros": r}))
    return 0


if __name__ == "__main__":
    sys.exit(main())

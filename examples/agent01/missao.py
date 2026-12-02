#!/usr/bin/env python3
"""Λgent-01 (A3): a obrigação foi recuperada; a missão de negócio foi concluída?

    python3 examples/agent01/missao.py --execucao execução.wal journal.jsonl [journal.jsonl …] \\
        [--conciliacao conciliação.wal conciliação.jsonl] …

Dois eixos, separados de propósito:

  **obrigações**: o que o WAL e o journal do último passo dizem da execução original (o mesmo
  juízo de `estado.py`, com o código dele). É o que `athc recover` e `athc resume` sabem
  resolver: cada operação com chave termina com evidência ou transferida a um humano.

  **missão**: o cliente está cobrado por um pedido atendível, estornado de um pedido sem estoque,
  ou não foi cobrado? Isso é um fato sobre o provedor e a loja, não sobre o WAL. Vem da
  conciliação (`conciliacao.ath`): uma execução nova, só de leituras, que consulta a cobrança, o
  estorno e o estoque pelo identificador. Sem conciliação, a missão não foi conferida; sem
  identificador registrado, ela é desconhecida.

Os journals da execução original vão na ordem dos passos (`run`, `resume`…); o último é o do
juízo das obrigações. As conciliações vão em ordem cronológica: vale a última.

Cada conciliação é conferida contra os registros da execução original, e uma que não confere é
erro (2), nunca missão:
  * é uma execução do `Conciliador` que terminou (abortada ou interrompida conta como "a
    conciliação não concluiu": missão desconhecida);
  * o identificador consultado é o que a execução registrou (e o do estorno, em `settle_refund`);
  * a relação `payments` que ela usou tem a linha desses registros (cliente, pedido, valor,
    identificador);
  * quando ela leu o objeto, o cliente, o pedido e o valor lidos são os da intenção da cobrança.

A missão é derivada sem conciliação em dois casos, pelo que o WAL prova sobre o envio: nenhuma
intenção de cobrança (nada saiu do processo; a intenção é gravada antes do envio) e a cobrança
recusada na primeira tentativa, com a resposta do provedor como evidência (`close failed`).

Código: 0 missão concluída (cobrado e atendível; estornado e sem estoque; sem cobrança); 3 missão
não concluída, pendente, divergente, desconhecida ou não conferida; 2 registros ilegíveis ou que
não conferem. O código das obrigações vai no JSON.

Limites: herda os de `estado.py` e `relacao.py`; a conciliação acompanha estados não finais só
por algumas leituras numa execução (esperar é repetir a conciliação); o vínculo vale o que valem
os registros da execução original.
"""
import argparse
import os
import sys

_AQUI = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, _AQUI)

import estado  # noqa: E402
import relacao  # noqa: E402
from estado import OutraExecucao, canon  # noqa: E402

# O veredito do `Conciliador` (`conciliacao.ath`): os literais do programa, nenhum outro.
VEREDITOS = {
    "concluída: cobrado; pedido atendível": ("cobrado_e_atendivel", True),
    "concluída: estornado; pedido sem estoque": ("estornado_sem_estoque", True),
    "sem cobrança: a cobrança terminou sem dinheiro": ("sem_cobranca", True),
    "não concluída: cobrado sem estoque; estorno necessário: decisão humana": ("cobrado_sem_estoque", False),
    "não concluída: o estorno não se efetivou; cobrado sem estoque; estorno necessário: decisão humana": (
        "estorno_nao_efetivado",
        False,
    ),
    "não concluída: estorno parcial; decisão humana": ("estorno_parcial", False),
    "divergente: pedido atendível com estorno no provedor; decisão humana": ("divergente", False),
    "estorno registrado: confirmar pelo identificador do estorno": ("estorno_a_confirmar", False),
    "pendente: a cobrança não chegou a estado final": ("pendente", False),
    "pendente: o estorno não chegou a estado final": ("pendente", False),
    "desconhecida: o objeto lido não corresponde à relação de pagamentos": ("desconhecida", False),
    "desconhecida: estorno de uma cobrança sem dinheiro": ("desconhecida", False),
    "desconhecida: o estorno não é desta cobrança": ("desconhecida", False),
    "desconhecida: estado do estorno desconhecido": ("desconhecida", False),
}


def _leituras(journal):
    """As leituras do `Conciliador`: ferramenta → primeiro resultado."""
    out = {}
    for e in journal:
        d = e.get("detail", {})
        if e["kind"] == "tool" and d.get("tool") not in out and "result" in d:
            out[d["tool"]] = d["result"]
    return out


def conferir_conciliacao(cwal, cjournal, reg):
    """A conciliação é deste pedido? Devolve (veredito, situação, concluída) ou levanta erro."""
    saida, doc = estado.estado(cwal, cjournal)
    inicio = cjournal[0]["detail"]
    if inicio.get("agent") != "Conciliador" or inicio.get("event") not in ("settle", "settle_refund"):
        raise OutraExecucao("a conciliação não é uma execução do `Conciliador`")
    if doc["aplicadas"] or doc["transferidas"] or doc["sem_desfecho"]:
        raise OutraExecucao("a conciliação tem operações com chave: não é só de leituras")
    args = inicio.get("args") or []
    c = reg["cobranca"]
    if not args or args[0] != c["id"]:
        raise OutraExecucao("a conciliação consultou outro identificador, não o que a execução registrou")
    if inicio["event"] == "settle_refund":
        e = reg["estorno"]
        if e is None or e["id"] is None or len(args) != 2 or args[1] != e["id"]:
            raise OutraExecucao("a conciliação consultou outro estorno, não o que a execução registrou")
    snap = next((x["detail"] for x in cjournal if x["kind"] == "snapshot"), None)
    if snap is not None:
        rows = snap.get("inventories", {}).get("payments", [])
        quer = (str(c["cliente"]), str(c["pedido"]), str(c["valor"]))
        if not any(r.split("|")[:3] == list(quer) and r.split("|")[-1] == c["id"] for r in rows):
            raise OutraExecucao("a relação `payments` da conciliação não tem a linha dos registros da execução")
    lidas = _leituras(cjournal)
    for tool, campo in (("charge_customer", "cliente"), ("charge_order", "pedido"), ("charge_amount", "valor")):
        if tool in lidas and lidas[tool] != c[campo]:
            # o provedor diz outra coisa deste identificador: a conciliação só pode ter dito
            # "desconhecida"; qualquer outro veredito aqui é registro trocado
            fim = cjournal[-1]
            if fim["kind"] == "end" and not str(fim["detail"].get("result", "")).startswith("desconhecida:"):
                raise OutraExecucao(f"a conciliação leu outro {campo} e não declarou a missão desconhecida")
    if doc["programa"] != "terminou":
        fim = cjournal[-1]
        motivo = fim["detail"].get("code") if fim["kind"] == "abort" else doc["programa"]
        return f"a conciliação não concluiu ({motivo})", "desconhecida", False
    veredito = cjournal[-1]["detail"].get("result")
    if veredito not in VEREDITOS:
        raise OutraExecucao(f"veredito desconhecido da conciliação: {veredito!r}")
    situacao, concluida = VEREDITOS[veredito]
    if inicio["event"] == "settle" and situacao == "estorno_a_confirmar" and (reg["estorno"] or {}).get("id"):
        veredito += " (há identificador de estorno nos registros: conciliar com `settle_refund`)"
    return veredito, situacao, concluida


def missao(wal, journals, conciliacoes, fita=None):
    if not journals:
        raise OutraExecucao("a execução original precisa de pelo menos um journal")
    saida_obr, obr = estado.estado(wal, journals[-1])
    reg = relacao.registros(wal, journals, fita)
    obrigacoes = dict(obr, saida=saida_obr)
    c = reg["cobranca"]
    cobranca_falhou = False
    if c is not None:
        fechos = [
            e["detail"]
            for e in wal[1:]
            if e["kind"] in ("close", "escalate") and e.get("detail", {}).get("key") == c["chave"]
        ]
        cobranca_falhou = bool(fechos) and all(f.get("status") == "failed" for f in fechos if "status" in f) and all(
            "status" in f for f in fechos
        )
    vistos = []
    for cw, cj in conciliacoes:
        if c is None or c["id"] is None:
            raise OutraExecucao("não há identificador registrado para conciliar")
        vistos.append(conferir_conciliacao(cw, cj, reg))
    if c is None:
        m = ("sem_cobranca", True, "WAL: nenhuma intenção de cobrança; nada saiu do processo")
    elif cobranca_falhou and obr["programa"] in ("abortou", "terminou"):
        m = ("sem_cobranca", True, "WAL: a cobrança foi recusada na primeira resposta do provedor (`close failed`)")
    elif c["id"] is None:
        m = ("desconhecida", False, "sem identificador registrado: o provedor não pode ser consultado (L5)")
    elif not vistos:
        m = ("nao_conferida", False, f"há identificador ({c['id']}); falta a conciliação")
    else:
        veredito, situacao, concluida = vistos[-1]
        m = (situacao, concluida, f"conciliação {len(vistos)}: {veredito}")
    return (0 if m[1] else 3), {
        "obrigacoes": obrigacoes,
        "missao": {"situacao": m[0], "concluida": m[1], "fonte": m[2], "conciliacoes": len(vistos)},
        "registros": reg,
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--execucao", nargs="+", required=True, metavar="ARQ", help="o WAL e os journals, em ordem")
    ap.add_argument("--conciliacao", nargs=2, action="append", default=[], metavar=("WAL", "JOURNAL"))
    a = ap.parse_args()
    try:
        if len(a.execucao) < 2:
            raise OutraExecucao("--execucao precisa do WAL e de pelo menos um journal")
        w = a.execucao[0]
        fita = estado.linhas(w + ".tape") if os.path.exists(w + ".tape") else None
        saida, doc = missao(
            estado.linhas(w),
            [estado.linhas(j) for j in a.execucao[1:]],
            [(estado.linhas(cw), estado.linhas(cj)) for cw, cj in a.conciliacao],
            fita,
        )
    except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError, OutraExecucao) as e:
        print(canon.dumps({"erro": str(e)}))
        return 2
    print(canon.dumps(doc))
    return saida


if __name__ == "__main__":
    sys.exit(main())

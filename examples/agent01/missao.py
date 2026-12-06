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
  * é uma execução DESTE programa de conciliação (o hash do Codex no cabeçalho do WAL dela é
    `CONCILIADOR`; o nome do agente não basta), que terminou (abortada ou interrompida conta como
    "a conciliação não concluiu": missão desconhecida);
  * o identificador consultado é o que a execução registrou (e o do estorno, em `settle_refund`);
  * a relação `payments` que ela usou tem a linha desses registros (cliente, pedido, valor,
    identificador);
  * quando ela leu o objeto, o cliente, o pedido e o valor lidos são os da intenção da cobrança;
  * o veredito da última (a que vale) não é desmentido pelos registros: com o estorno fechado
    como aplicado no WAL, uma conciliação que diz que nada foi estornado é anterior a ele (ou de
    outra execução); com a cobrança fechada como aplicada, uma que diz que não houve cobrança,
    idem. Uma anterior desmentida foi superada pela última, e não é erro.

**A conciliação que vale (a última) foi feita sobre os registros de agora.** `relacao.py` grava na
fotografia as cabeças das cadeias do WAL, da fita e dos journals (`registros`); a conciliação as
registra no journal dela; aqui elas têm de ser as dos arquivos dados. Depois de uma retomada ou de
uma recuperação, a conciliação anterior não vale: monte a relação de novo e concilie.

**A conciliação é a execução de `conciliacao.ath`**: o WAL dela traz o hash do programa; a fita
dela, o mesmo hash e a mesma execução; e o journal dela traz a identidade do passo (`step`) com o
`nonce` da fita dela. O veredito tem de ser um dos que o evento dela devolve.

**Missão concluída exige a ligação conferida** (decisão de 06/12): todos os journals da execução
e o da conciliação que vale trazem a identidade do passo, com o `run` do WAL e o `nonce` da fita.
Um journal sem ela (gravado antes da A3, ou vazio porque o passo morreu antes de começar) não é
erro: a missão é informada, mas não é dada como concluída.

**Missão concluída exige a execução parada.** Se o journal do último passo não termina (a
execução foi interrompida), `athc resume` ainda pode cobrar ou estornar: a missão é informada,
mas não é dada como concluída.

A missão é derivada sem conciliação em dois casos, pelo que o WAL prova sobre o envio: nenhuma
intenção de cobrança (nada saiu do processo; a intenção é gravada antes do envio) e a cobrança
fechada como não aplicada pela resposta do provedor (`close failed`, sem escalada).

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

# O programa de conciliação aceito: a raiz do Codex de `examples/agent01/conciliacao.ath`, que o
# `athc` grava no cabeçalho do WAL de cada execução. Conferida por teste contra o programa.
CONCILIADOR = "526151a2fadcf6cd473070ba80f54a79ad858ccbf0cbfd459905d30dbfc9d3ec"

# O veredito do `Conciliador` (`conciliacao.ath`): os literais do programa, nenhum outro.
VEREDITOS = {
    "concluída: cobrado; pedido atendível": ("cobrado_e_atendivel", True),
    "concluída: estornado; pedido sem estoque": ("estornado_sem_estoque", True),
    "sem cobrança: a cobrança foi cancelada": ("sem_cobranca", True),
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
    "desconhecida: estado da cobrança desconhecido": ("desconhecida", False),
}

# O que cada evento do programa pode devolver (os `return` e as caudas de cada handler).
POR_EVENTO = {
    "settle": {
        "concluída: cobrado; pedido atendível",
        "não concluída: cobrado sem estoque; estorno necessário: decisão humana",
        "sem cobrança: a cobrança foi cancelada",
        "pendente: a cobrança não chegou a estado final",
        "divergente: pedido atendível com estorno no provedor; decisão humana",
        "estorno registrado: confirmar pelo identificador do estorno",
        "não concluída: estorno parcial; decisão humana",
        "desconhecida: o objeto lido não corresponde à relação de pagamentos",
        "desconhecida: estado da cobrança desconhecido",
    },
    "settle_refund": {
        "concluída: estornado; pedido sem estoque",
        "não concluída: estorno parcial; decisão humana",
        "divergente: pedido atendível com estorno no provedor; decisão humana",
        "pendente: o estorno não chegou a estado final",
        "não concluída: o estorno não se efetivou; cobrado sem estoque; estorno necessário: decisão humana",
        "desconhecida: o objeto lido não corresponde à relação de pagamentos",
        "desconhecida: estorno de uma cobrança sem dinheiro",
        "desconhecida: o estorno não é desta cobrança",
        "desconhecida: estado do estorno desconhecido",
    },
}

# As situações em que a conciliação leu que nada foi estornado (ou que não houve cobrança).
_SEM_ESTORNO = ("cobrado_e_atendivel", "cobrado_sem_estoque", "sem_cobranca")


def _leituras(journal):
    """As leituras do `Conciliador`: ferramenta → primeiro resultado."""
    out = {}
    for e in journal:
        d = e.get("detail", {})
        if e["kind"] == "tool" and d.get("tool") not in out and "result" in d:
            out[d["tool"]] = d["result"]
    return out


def conferir_conciliacao(cwal, cjournal, cfita, reg, atuais=None):
    """A conciliação é deste pedido, deste programa, e (se `atuais`) foi feita sobre os registros
    de agora? Devolve (veredito, situação, concluída) ou levanta erro."""
    if cwal[0]["detail"].get("program") != CONCILIADOR:
        raise OutraExecucao("a conciliação não é uma execução de `conciliacao.ath` (outro programa)")
    if cfita is None:
        raise OutraExecucao("a fita da conciliação (`<wal>.tape`) é exigida")
    # a fita é da mesma execução e do mesmo programa que o WAL, e o journal traz a identidade do
    # passo com o `nonce` da fita: o journal (que traz o veredito) é o desta execução
    saida, doc = estado.estado(cwal, cjournal, cfita)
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
    if veredito not in POR_EVENTO[inicio["event"]]:
        raise OutraExecucao(f"`{inicio['event']}` não devolve {veredito!r}")
    if atuais is not None:
        regs = (snap or {}).get("inventories", {}).get("registros")
        if sorted(regs or []) != atuais:
            raise OutraExecucao(
                "a conciliação foi feita sobre outro estado dos registros (antes de uma retomada ou recuperação, "
                "ou de outra execução): monte a relação de novo (`relacao.py`) e concilie"
            )
    situacao, concluida = VEREDITOS[veredito]
    if inicio["event"] == "settle" and situacao == "estorno_a_confirmar" and (reg["estorno"] or {}).get("id"):
        veredito += " (há identificador de estorno nos registros: conciliar com `settle_refund`)"
    if doc["ligacao"] != "conferida":
        # o journal da conciliação não traz a identidade do passo (gravado antes da A3): o
        # veredito é informado, mas não conclui nada
        return veredito + " (ligação do journal da conciliação à fita dela não conferida)", situacao, False
    return veredito, situacao, concluida


def missao(wal, journals, conciliacoes, fita=None, exigir_fita=False):
    if not journals:
        raise OutraExecucao("a execução original precisa de pelo menos um journal")
    # (a relação primeiro: ela confere que os journals são todos os passos, em ordem, com a
    # mensagem certa quando falta algum)
    reg = relacao.registros(wal, journals, fita, exigir_fita)
    saida_obr, obr = estado.estado(wal, journals[-1], fita, exigir_fita)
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
    def aplicada(k):
        fs = [e["detail"] for e in wal[1:] if e["kind"] in ("close", "escalate") and e.get("detail", {}).get("key") == k]
        return bool(fs) and fs[-1].get("status") not in (None, "failed")

    estorno_aplicado = reg["estorno"] is not None and aplicada(reg["estorno"]["chave"])
    cobranca_aplicada = c is not None and aplicada(c["chave"])
    vistos = []
    atuais = relacao.cabecas(wal, journals, fita)
    for i, conc in enumerate(conciliacoes):
        if c is None or c["id"] is None:
            raise OutraExecucao("não há identificador registrado para conciliar")
        cw, cj, cf = conc if len(conc) == 3 else (*conc, None)
        # a que vale (a última) tem de ter sido feita sobre os registros de agora
        vistos.append(conferir_conciliacao(cw, cj, cf, reg, atuais if i == len(conciliacoes) - 1 else None))
    # a que vale é a última; uma anterior desmentida pelo WAL foi superada por ela
    if vistos:
        v = vistos[-1]
        if estorno_aplicado and v[1] in _SEM_ESTORNO:
            raise OutraExecucao(
                "a conciliação é desmentida pelos registros: o WAL fecha o estorno como aplicado, e ela diz que nada "
                "foi estornado (é anterior ao estorno, ou de outra execução); concilie de novo"
            )
        if cobranca_aplicada and v[1] == "sem_cobranca":
            raise OutraExecucao(
                "a conciliação é desmentida pelos registros: o WAL fecha a cobrança como aplicada, e ela diz que não "
                "houve cobrança"
            )
    if c is None:
        m = ("sem_cobranca", True, "WAL: nenhuma intenção de cobrança; nada saiu do processo")
    elif cobranca_falhou and obr["programa"] in ("abortou", "terminou"):
        m = ("sem_cobranca", True, "WAL: a cobrança foi fechada como não aplicada pela resposta do provedor (`close failed`)")
    elif c["id"] is None:
        m = ("desconhecida", False, "sem identificador registrado: o provedor não pode ser consultado (L5)")
    elif not vistos:
        m = ("nao_conferida", False, f"há identificador ({c['id']}); falta a conciliação")
    else:
        veredito, situacao, concluida = vistos[-1]
        m = (situacao, concluida, f"conciliação {len(vistos)}: {veredito}")
    ligado = reg["ligacao"] == "conferida" and obr["ligacao"] == "conferida"
    if not ligado and m[1]:
        # (decisão de 06/12) sem a identidade do passo nos journals, nada prova que os registros
        # dados são os desta execução: a missão é informada, não dada como concluída
        m = (m[0], False, m[2] + "; ligação dos journals à execução não conferida (journal sem a identidade do passo, "
             "ou vazio de um passo que executou algo)")
    if obr["programa"] == "interrompido" and m[1]:
        # (revisão da A3, A-2 e M-5) a execução pode continuar e agir: nada está concluído ainda
        m = (m[0], False, m[2] + "; a execução está interrompida: `athc resume` ainda pode cobrar ou estornar")
    return (0 if m[1] else 3), {
        "obrigacoes": obrigacoes,
        "missao": {"situacao": m[0], "concluida": m[1], "fonte": m[2], "conciliacoes": len(vistos)},
        "ligacao": "conferida" if ligado else "nao_conferida",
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
            [
                (estado.linhas(cw), estado.linhas(cj), estado.linhas(cw + ".tape") if os.path.exists(cw + ".tape") else None)
                for cw, cj in a.conciliacao
            ],
            fita,
            exigir_fita=True,
        )
    except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError, OutraExecucao) as e:
        print(canon.dumps({"erro": str(e)}))
        return 2
    print(canon.dumps(doc))
    return saida


if __name__ == "__main__":
    sys.exit(main())

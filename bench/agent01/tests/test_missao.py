"""Regressões de `examples/agent01/relacao.py` e `missao.py` (Λgent-01, A3, opção C).

`missao.py` responde em dois eixos: as obrigações da execução original (o juízo de `estado.py`)
e a missão de negócio (a conciliação, `conciliacao.ath`). Errar para "missão concluída" é o
defeito grave; aceitar uma conciliação que não é deste pedido é o segundo. Cada caso aqui monta
registros mínimos, encadeados como os do ARX. Os pares de execuções reais estão em
`crates/athc/tests/agent01_conciliacao.rs` (a matriz).
"""

import copy
import importlib.util
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "..", "..", "..")
sys.path.insert(0, os.path.join(ROOT, "examples", "agent01"))
sys.path.insert(0, os.path.join(ROOT, "runtimes", "python"))
from aletheia_runtime import blake3, canon  # noqa: E402


def load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(ROOT, "examples", "agent01", name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


relacao = load("relacao")
missao = load("missao")
OutraExecucao = missao.OutraExecucao

CAP = {"cap": ["Pay.Charge", "Pay.Read", "Pay.Refund"]}
PI, RE = "pi_sim_000001", "re_sim_000003"
CHARGE_ARGS = [CAP, "cus_ACME", 12000, "pedido-1001", "k1"]
REFUND_ARGS = [CAP, PI, "k2"]
ROW = f"cus_ACME|pedido-1001|12000|brl|{PI}"
HEAD = {"kind": "run-keyids1", "detail": {"agent": "Cobrador", "event": "bill", "args": ["pedido", "cus_ACME"], "run": "r", "program": "p"}}
START = {"kind": "start", "detail": {"agent": "Cobrador", "event": "bill", "args": ["pedido", "cus_ACME"]}}
END = {"kind": "end", "detail": {"aborted_by_handler": False, "result": "x"}}
HANDLER = {"kind": "end", "detail": {"aborted_by_handler": True, "result": "pendente"}}
ABORT = {"kind": "abort", "detail": {"code": "R0600"}}


def chain(entries):
    out, prev = [], "0" * 64
    for i, e in enumerate(entries):
        body = {"seq": i, "t": 0.0, "kind": e["kind"], "detail": copy.deepcopy(e["detail"]), "prev": prev}
        body["hash"] = blake3.hexdigest(canon.dumps(body).encode("utf-8"))
        prev = body["hash"]
        out.append(body)
    return out


def ev(kind, **d):
    return {"kind": kind, "detail": d}


def charged(result=PI):
    """WAL e journal de uma cobrança respondida."""
    wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("close", key="k1", status="done", evidence="reply")]
    j = [ev("mint", key="k1"), ev("tool", key="k1", tool="charge", args=CHARGE_ARGS, commit=True, result=result)]
    return wal, j


def refunded(result=RE):
    wal = [ev("intent", key="k2", tool="refund", args=REFUND_ARGS), ev("close", key="k2", status="done", evidence="reply")]
    j = [ev("mint", key="k2"), ev("tool", key="k2", tool="refund", args=REFUND_ARGS, commit=True, result=result)]
    return wal, j


def execucao(wal, journal):
    return chain([HEAD] + wal), [chain([START] + journal)]


def conc(event="settle", args=(PI,), result="concluída: cobrado; pedido atendível", reads=None, rows=(ROW,), agent="Conciliador", end=True, keyed=False, program=None):
    head = {"kind": "run", "detail": {"agent": agent, "event": event, "args": list(args), "run": "c", "program": program or missao.CONCILIADOR}}
    start = {"kind": "start", "detail": {"agent": agent, "event": event, "args": list(args)}}
    lidas = reads if reads is not None else {
        "charge_customer": "cus_ACME", "charge_order": "pedido-1001", "charge_amount": 12000, "charge_currency": "brl",
    }
    j = [start]
    for t, v in lidas.items():
        j.append(ev("tool", key=None, tool=t, args=[{"cap": ["Pay.Read"]}, args[0]], commit=False, result=v))
        if t == "charge_amount" and rows is not None:
            j.append(ev("snapshot", inventories={"payments": list(rows)}))
    wal = [head]
    if keyed:
        wal += [ev("intent", key="k1", tool="refund", args=[CAP, PI, "k1"]), ev("close", key="k1", status="done", evidence="reply")]
        j += [ev("mint", key="k1"), ev("tool", key="k1", tool="refund", args=[CAP, PI, "k1"], commit=True, result="re_x")]
    if end:
        j.append(ev("end", aborted_by_handler=False, result=result) if result is not None else ev("abort", code="R0601"))
    return chain(wal), chain(j)


class Relacao(unittest.TestCase):
    def test_linha_dos_registros(self):
        w, js = execucao(*charged())
        r = relacao.registros(w, js)
        self.assertEqual(r["cobranca"]["id"], PI)
        self.assertEqual(relacao.linha(r, "brl"), ROW)
        self.assertIsNone(r["estorno"])

    def test_identificador_de_cada_fonte(self):
        # a resposta desconhecida com estado (L7a): `observed.id`, no journal ou no WAL
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("escalate", key="k1", reason="transferred")]
        j = [ev("mint", key="k1"), ev("timeout_unknown", key="k1", observed={"id": PI, "state": "requires_action"}), ev("transfer", key="k1", tool="charge"), HANDLER]
        w, js = execucao(wal, j)
        self.assertEqual(relacao.registros(w, js)["cobranca"]["id"], PI)
        wal2 = wal + [ev("escalate", key="k1", reason="sem resposta", observed={"id": PI})]
        w, js = execucao(wal2, [ev("mint", key="k1"), ev("transfer", key="k1", tool="charge"), HANDLER])
        self.assertEqual(relacao.registros(w, js)["cobranca"]["id"], PI)
        # o valor que `recover --retry-escalated` gravou na fita
        fita = chain([ev("origin", run="r", program="p"), ev("value", key="k1", value={"t": PI})])
        w, js = execucao(wal + [ev("close", key="k1", status="done", evidence="reply")], [ev("mint", key="k1"), ev("transfer", key="k1", tool="charge"), HANDLER])
        self.assertEqual(relacao.registros(w, js, fita)["cobranca"]["id"], PI)

    def test_sem_identificador(self):
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("escalate", key="k1", reason="transferred")]
        w, js = execucao(wal, [ev("mint", key="k1"), ev("transfer", key="k1", tool="charge"), HANDLER])
        self.assertIsNone(relacao.registros(w, js)["cobranca"]["id"])

    def test_contradicao_e_erro(self):
        wal, j = charged()
        j = j + [ev("reconcile", key="k1", observed={"id": "pi_sim_000009"})]
        w, js = execucao(wal, j + [END])
        with self.assertRaises(OutraExecucao):
            relacao.registros(w, js)

    def test_estorno_de_outra_cobranca(self):
        # B-4 da revisão da A3: o alvo do estorno no WAL tem de ser a cobrança registrada
        cw, cj = charged()
        outro = [CAP, "pi_sim_000004", "k2"]
        rw = [ev("intent", key="k2", tool="refund", args=outro), ev("close", key="k2", status="done", evidence="reply")]
        rj = [ev("mint", key="k2"), ev("tool", key="k2", tool="refund", args=outro, commit=True, result=RE)]
        w, js = execucao(cw + rw, cj + rj + [END])
        with self.assertRaises(OutraExecucao):
            relacao.registros(w, js)
        rw, rj = refunded()
        w, js = execucao(cw + rw, cj + rj + [END])
        self.assertEqual(relacao.registros(w, js)["estorno"]["id"], RE)

    def test_registros_de_outra_execucao(self):
        wal, j = charged()
        w, js = execucao(wal, j + [END])
        outro = chain([ev("start", agent="Cobrador", event="bill", args=["pedido", "cus_BETA"])] + j + [END])
        with self.assertRaises(OutraExecucao):
            relacao.registros(w, [outro])
        fita = chain([ev("origin", run="outra", program="p"), ev("value", key="k1", value={"t": PI})])
        with self.assertRaises(OutraExecucao):
            relacao.registros(w, js, fita)
        quebrada = copy.deepcopy(js[0])
        quebrada[1]["detail"]["result"] = "pi_sim_000009"
        with self.assertRaises(OutraExecucao):
            relacao.registros(w, [quebrada])


class Missao(unittest.TestCase):
    def run_(self, wal, journal, concs=(), fita=None):
        w, js = execucao(wal, journal)
        return missao.missao(w, js, list(concs), fita)

    def situacao(self, *a, **k):
        saida, doc = self.run_(*a, **k)
        return saida, doc["missao"]["situacao"]

    def test_sem_cobranca_pelo_wal(self):
        self.assertEqual(self.situacao([], [END]), (0, "sem_cobranca"))
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("close", key="k1", status="failed")]
        self.assertEqual(self.situacao(wal, [ev("mint", key="k1"), ABORT]), (0, "sem_cobranca"))

    def test_recusa_seguida_de_outra_coisa_nao_e_sem_cobranca(self):
        # fechada como falha e depois escalada de novo: o WAL já não prova a não execução
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("close", key="k1", status="failed"), ev("escalate", key="k1", reason="x")]
        self.assertEqual(self.situacao(wal, [ev("mint", key="k1"), ABORT]), (3, "desconhecida"))

    def test_desconhecida_e_nao_conferida(self):
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("escalate", key="k1", reason="transferred")]
        self.assertEqual(self.situacao(wal, [ev("mint", key="k1"), ev("transfer", key="k1", tool="charge"), HANDLER]), (3, "desconhecida"))
        wal, j = charged()
        self.assertEqual(self.situacao(wal, j + [END]), (3, "nao_conferida"))

    def test_os_dois_eixos_sao_separados(self):
        # transferida e fechada depois (obrigações: 3) e missão concluída pela conciliação
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("escalate", key="k1", reason="transferred"),
               ev("close", key="k1", status="done", evidence="recovery:resend")]
        j = [ev("mint", key="k1"), ev("transfer", key="k1", tool="charge"), HANDLER]
        fita = chain([ev("origin", run="r", program="p"), ev("value", key="k1", value={"t": PI})])
        saida, doc = self.run_(wal, j, [conc()], fita)
        self.assertEqual((saida, doc["obrigacoes"]["saida"], doc["missao"]["situacao"]), (0, 3, "cobrado_e_atendivel"))
        # concluída (obrigações: 0) e missão não concluída
        wal, j = charged()
        saida, doc = self.run_(wal, j + [END], [conc(result="não concluída: cobrado sem estoque; estorno necessário: decisão humana")])
        self.assertEqual((saida, doc["obrigacoes"]["saida"], doc["missao"]["situacao"]), (3, 0, "cobrado_sem_estoque"))

    def test_todo_veredito_do_programa(self):
        # os literais de `conciliacao.ath` e os de `VEREDITOS` são o mesmo conjunto
        with open(os.path.join(ROOT, "examples", "agent01", "conciliacao.ath"), encoding="utf-8") as f:
            src = f.read()
        import re

        literais = set()
        for linha in src.splitlines():
            if linha.strip().startswith("--"):
                continue
            for m in re.findall(r'"([^"]*:[^"]*)"', linha):
                if m.split(":")[0] in ("concluída", "não concluída", "sem cobrança", "pendente", "desconhecida", "divergente", "estorno registrado"):
                    literais.add(m)
        self.assertEqual(literais, set(missao.VEREDITOS))
        # (a cobrança transferida com o identificador observado: nenhum veredito é desmentido pelo WAL)
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("escalate", key="k1", reason="transferred")]
        j = [ev("mint", key="k1"), ev("timeout_unknown", key="k1", observed={"id": PI}), ev("transfer", key="k1", tool="charge"), HANDLER]
        for v, (sit, concl) in missao.VEREDITOS.items():
            saida, doc = self.run_(wal, j, [conc(result=v)])
            self.assertEqual((saida, doc["missao"]["situacao"]), (0 if concl else 3, sit), v)

    def test_vale_a_ultima_conciliacao(self):
        wal, j = charged()
        p = conc(result="pendente: a cobrança não chegou a estado final")
        c = conc(result="concluída: cobrado; pedido atendível")
        self.assertEqual(self.situacao(wal, j + [END], [p, c]), (0, "cobrado_e_atendivel"))
        self.assertEqual(self.situacao(wal, j + [END], [c, p]), (3, "pendente"))

    def test_conciliacao_que_nao_concluiu(self):
        wal, j = charged()
        self.assertEqual(self.situacao(wal, j + [END], [conc(result=None)]), (3, "desconhecida"))
        self.assertEqual(self.situacao(wal, j + [END], [conc(end=False)]), (3, "desconhecida"))

    def test_conciliacao_que_nao_e_deste_pedido(self):
        wal, j = charged()
        casos = {
            "outro identificador": conc(args=("pi_sim_000004",)),
            "outro agente": conc(agent="Cobrador"),
            "outro evento": conc(event="bill"),
            "relação sem a linha": conc(rows=("cus_ACME|pedido-1002|12000|brl|" + PI,)),
            "relação vazia": conc(rows=()),
            "leu outro pedido e concluiu": conc(reads={"charge_customer": "cus_ACME", "charge_order": "pedido-2001", "charge_amount": 12000}),
            "leu outro cliente e concluiu": conc(reads={"charge_customer": "cus_BETA", "charge_order": "pedido-1001", "charge_amount": 12000}),
            "leu outro valor e concluiu": conc(reads={"charge_customer": "cus_ACME", "charge_order": "pedido-1001", "charge_amount": 9900}),
            "veredito inventado": conc(result="concluída: tudo certo"),
            "com operação com chave": conc(keyed=True),
        }
        for nome, c in casos.items():
            with self.assertRaises(OutraExecucao, msg=nome):
                self.run_(wal, j + [END], [c])
        # leu outro pedido, mas declarou a missão desconhecida: é o que o programa faz, e vale
        c = conc(reads={"charge_customer": "cus_ACME", "charge_order": "pedido-2001", "charge_amount": 12000},
                 result="desconhecida: o objeto lido não corresponde à relação de pagamentos")
        self.assertEqual(self.situacao(wal, j + [END], [c]), (3, "desconhecida"))

    def test_execucao_interrompida_nao_conclui(self):
        # A-2 da revisão da A3: morta antes da intenção da cobrança; `athc resume` ainda cobraria
        saida, doc = self.run_([], [ev("mint", key="k1")])
        self.assertEqual((saida, doc["missao"]["situacao"], doc["missao"]["concluida"]), (3, "sem_cobranca", False))
        self.assertIn("interrompida", doc["missao"]["fonte"])
        # morta depois de cobrar, conciliada "cobrado, atendível": ainda pode estornar se o estoque acabar
        wal, j = charged()
        saida, doc = self.run_(wal, j, [conc()])
        self.assertEqual((saida, doc["missao"]["situacao"], doc["missao"]["concluida"]), (3, "cobrado_e_atendivel", False))

    def test_conciliacao_desmentida_pelos_registros(self):
        # A-1 da revisão da A3: a conciliação feita antes da retomada que estornou
        cw, cj = charged()
        rw, rj = refunded()
        velha = conc(result="concluída: cobrado; pedido atendível")
        nova = conc(event="settle_refund", args=(PI, RE), result="concluída: estornado; pedido sem estoque")
        for ordem in ([velha], [nova, velha]):
            with self.assertRaises(OutraExecucao):
                self.run_(cw + rw, cj + rj + [END], ordem)
        # a velha seguida da nova: a nova vale, e a velha foi superada
        self.assertEqual(self.situacao(cw + rw, cj + rj + [END], [velha, nova]), (0, "estornado_sem_estoque"))
        for v in ("não concluída: cobrado sem estoque; estorno necessário: decisão humana", "sem cobrança: a cobrança foi cancelada"):
            with self.assertRaises(OutraExecucao):
                self.run_(cw + rw, cj + rj + [END], [conc(result=v)])
        # a cobrança aplicada, e a conciliação diz que não houve cobrança
        with self.assertRaises(OutraExecucao):
            self.run_(cw, cj + [END], [conc(result="sem cobrança: a cobrança foi cancelada")])
        # o estorno só escalado (não se sabe se aconteceu): "nada estornado" não é desmentido
        esc = [ev("intent", key="k2", tool="refund", args=REFUND_ARGS), ev("escalate", key="k2", reason="transferred")]
        jesc = [ev("mint", key="k2"), ev("transfer", key="k2", tool="refund"), HANDLER]
        v = "não concluída: cobrado sem estoque; estorno necessário: decisão humana"
        self.assertEqual(self.situacao(cw + esc, cj + jesc, [conc(result=v)]), (3, "cobrado_sem_estoque"))

    def test_conciliacao_de_outro_programa(self):
        # M-2 da revisão da A3: o nome do agente não basta
        wal, j = charged()
        with self.assertRaises(OutraExecucao):
            self.run_(wal, j + [END], [conc(program="0" * 64)])

    def test_fita_exigida_e_de_outra_execucao(self):
        wal, j = charged()
        with self.assertRaises(OutraExecucao):
            missao.missao(*execucao(wal, j + [END]), [], None, exigir_fita=True)
        outra = chain([ev("origin", run="outra", program="p"), ev("value", key="k1", value={"t": PI})])
        with self.assertRaises(OutraExecucao):
            self.run_(wal, j + [END], [], outra)
        # a fita com outro identificador para a cobrança
        b = chain([ev("origin", run="r", program="p"), ev("value", key="k1", value={"t": "pi_sim_000004"}),
                   ev("ret", key="k1", r={"ok": {"t": "pi_sim_000004"}})])
        with self.assertRaises(OutraExecucao):
            self.run_(wal, j + [END], [], b)

    def test_conciliacao_sem_identificador_registrado(self):
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("escalate", key="k1", reason="transferred")]
        with self.assertRaises(OutraExecucao):
            self.run_(wal, [ev("mint", key="k1"), ev("transfer", key="k1", tool="charge"), HANDLER], [conc()])

    def test_estorno(self):
        cw, cj = charged()
        rw, rj = refunded()
        wal, j = cw + rw, cj + rj + [END]
        ok = conc(event="settle_refund", args=(PI, RE), result="concluída: estornado; pedido sem estoque")
        self.assertEqual(self.situacao(wal, j, [ok]), (0, "estornado_sem_estoque"))
        with self.assertRaises(OutraExecucao):
            self.run_(wal, j, [conc(event="settle_refund", args=(PI, "re_sim_000099"), result="concluída: estornado; pedido sem estoque")])
        # `settle_refund` sem estorno registrado
        with self.assertRaises(OutraExecucao):
            self.run_(cw, cj + [END], [ok])
        # pela cobrança só: o estorno registrado pede o identificador do estorno
        saida, doc = self.run_(wal, j, [conc(result="estorno registrado: confirmar pelo identificador do estorno")])
        self.assertEqual((saida, doc["missao"]["situacao"]), (3, "estorno_a_confirmar"))
        self.assertIn("settle_refund", doc["missao"]["fonte"])

    def test_registros_da_execucao_quebrados(self):
        wal, j = charged()
        w, js = execucao(wal, j + [END])
        js[0][1]["detail"]["result"] = "pi_x"
        with self.assertRaises(OutraExecucao):
            missao.missao(w, js, [conc()])
        with self.assertRaises(OutraExecucao):
            missao.missao(w, [], [])


if __name__ == "__main__":
    unittest.main()

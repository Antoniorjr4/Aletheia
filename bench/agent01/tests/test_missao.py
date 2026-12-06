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
    """Registros SEM a identidade do passo (formato anterior à A3): a ligação não é conferida."""
    return chain([HEAD] + wal), [chain([START] + journal)]


def passo(run="r", n=0, nonce="n0"):
    return {"kind": "start", "detail": dict(START["detail"], step={"run": run, "n": n, "nonce": nonce})}


def fita_de(journals, nonces=("n0",), run="r", program="p"):
    """A fita de uma execução ligada: a origem e cada retomada com o seu `nonce`, e o valor de
    cada operação com chave respondida nos journals."""
    out = [ev("origin", run=run, program=program, nonce=nonces[0])]
    for i, j in enumerate(journals):
        if i:
            out.append(ev("resume", generation=i, nonce=nonces[i]))
        for e in j:
            d = e["detail"]
            if e["kind"] == "tool" and d.get("key") and d.get("commit") and isinstance(d.get("result"), str):
                out.append(ev("value", key=d["key"], value={"t": d["result"]}))
    return chain(out)


def ligada(wal, journal):
    """Registros com a identidade do passo (A3, 06/12): WAL, journal e fita da mesma execução."""
    return chain([HEAD] + wal), [chain([passo()] + journal)], fita_de([[passo()] + journal])


class Conc:
    """Uma conciliação fabricada: WAL, journal e fita, montados quando os registros da execução
    original (as cabeças das cadeias) são conhecidos."""

    def __init__(self, event="settle", args=(PI,), result="concluída: cobrado; pedido atendível", reads=None,
                 rows=(ROW,), agent="Conciliador", end=True, keyed=False, program=None, regs=None, tape=True,
                 tape_run="c", nonce="c0", tape_nonce="c0", legado=False):
        self.__dict__.update(locals())
        del self.__dict__["self"]

    def make(self, atuais):
        program = self.program or missao.CONCILIADOR
        head = {"kind": "run", "detail": {"agent": self.agent, "event": self.event, "args": list(self.args), "run": "c", "program": program}}
        start = {"kind": "start", "detail": {"agent": self.agent, "event": self.event, "args": list(self.args)}}
        if not self.legado:
            start["detail"]["step"] = {"run": "c", "n": 0, "nonce": self.nonce}
        lidas = self.reads if self.reads is not None else {
            "charge_customer": "cus_ACME", "charge_order": "pedido-1001", "charge_amount": 12000, "charge_currency": "brl",
        }
        j, rets = [start], []
        for n, (t, v) in enumerate(lidas.items()):
            lat = 0.0012 + n * 0.0001
            j.append(ev("tool", key=None, tool=t, args=[{"cap": ["Pay.Read"]}, self.args[0]], commit=False, result=v, latency=lat))
            rets.append(ev("ret", key=None, tool=t, dt_us=round(lat * 1e6), r={"ok": {"t": v}}))
            if t == "charge_amount" and self.rows is not None:
                regs = atuais if self.regs is None else list(self.regs)
                j.append(ev("snapshot", inventories={"payments": list(self.rows), "registros": regs}))
        wal = [head]
        if self.keyed:
            wal += [ev("intent", key="k1", tool="refund", args=[CAP, PI, "k1"]), ev("close", key="k1", status="done", evidence="reply")]
            j += [ev("mint", key="k1"), ev("tool", key="k1", tool="refund", args=[CAP, PI, "k1"], commit=True, result="re_x", latency=0.002)]
            rets.append(ev("value", key="k1", value={"t": "re_x"}))
            rets.append(ev("ret", key="k1", tool="refund", dt_us=2000, r={"ok": {"t": "re_x"}}))
        if self.end:
            j.append(ev("end", aborted_by_handler=False, result=self.result) if self.result is not None else ev("abort", code="R0601"))
        origem = ev("origin", run=self.tape_run, program=program) if self.legado else ev(
            "origin", run=self.tape_run, program=program, nonce=self.tape_nonce)
        fita = chain([origem] + rets) if self.tape else None
        return chain(wal), chain(j), fita


def conc(**k):
    return Conc(**k)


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
        # o valor que `recover --retry-escalated` gravou na fita (registros anteriores à A3)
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

    def test_fita_exigida(self):
        # a fita é exigida quando o WAL tem operação com chave, mesmo com journals anteriores à A3
        w, js = execucao(*charged())
        with self.assertRaises(OutraExecucao) as c:
            relacao.registros(w, js, None, exigir_fita=True)
        self.assertIn("é exigida", str(c.exception))
        self.assertEqual(relacao.registros(w, js)["ligacao"], "nao_conferida")

    def test_cada_journal_e_ligado_ao_seu_passo(self):
        # (06/12) cada journal traz a identidade do passo: `run`, `n` e o `nonce` da marca do
        # passo na fita. O de outra execução (outro `nonce`) é recusado em qualquer posição
        w = chain([HEAD])
        fita = chain([ev("origin", run="r", program="p", nonce="n0"), ev("resume", generation=1, nonce="n1")])
        run0 = chain([passo(n=0, nonce="n0")])
        resume1 = chain([passo(n=1, nonce="n1"), END])
        self.assertEqual(relacao.registros(w, [run0, resume1], fita), {"cobranca": None, "estorno": None, "ligacao": "conferida"})
        for nome, js, msg in (
            ("outro nonce no passo 0", [chain([passo(n=0, nonce="x0")]), resume1], "journal 0"),
            ("outro nonce no passo 1", [run0, chain([passo(n=1, nonce="x1"), END])], "journal 1"),
            ("outro run", [chain([passo(run="s", n=0, nonce="n0")]), resume1], "journal 0"),
            ("fora de ordem", [resume1, run0], "journal 0"),
            ("faltando um", [run0], "dê todos"),
        ):
            with self.assertRaises(OutraExecucao, msg=nome) as c:
                relacao.registros(w, js, fita)
            self.assertIn(msg, str(c.exception), nome)
        # um journal sem a identidade num passo cuja marca tem nonce: de outra execução
        with self.assertRaises(OutraExecucao) as c:
            relacao.registros(w, [chain([START]), resume1], fita)
        self.assertIn("journal 0", str(c.exception))
        # sem a identidade, com a marca também sem nonce (o passo gravado antes da A3): não é
        # erro, mas a relação não fica conferida
        velha = chain([ev("origin", run="r", program="p"), ev("resume", generation=1, nonce="n1")])
        self.assertEqual(relacao.registros(w, [chain([START]), resume1], velha)["ligacao"], "nao_conferida")
        # (7ª revisão) o journal vazio de um passo que não executou nada (o processo morreu entre a
        # marca e o `start`): conta como ligado; com o passo tendo executado algo, não
        self.assertEqual(relacao.registros(w, [[], resume1], fita)["ligacao"], "conferida")
        fita_com_algo = chain([ev("origin", run="r", program="p", nonce="n0"), ev("input", n=1, v={"t": "x"}),
                               ev("resume", generation=1, nonce="n1")])
        self.assertEqual(relacao.registros(w, [[], resume1], fita_com_algo)["ligacao"], "nao_conferida")
        # sem fita, um journal com a identidade não tem com o que ser conferido
        with self.assertRaises(OutraExecucao):
            relacao.registros(w, [run0])


class Missao(unittest.TestCase):
    def run_(self, wal, journal, concs=(), fita=None, legado=False):
        # por padrão, registros ligados (com a identidade do passo e a fita); `legado`: sem ela
        if legado:
            w, js = execucao(wal, journal)
        else:
            w, js, f = ligada(wal, journal)
            fita = f if fita is None else fita
        atuais = relacao.cabecas(w, js, fita)
        return missao.missao(w, js, [c.make(atuais) for c in concs], fita)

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
        fita = chain([ev("origin", run="r", program="p", nonce="n0"), ev("value", key="k1", value={"t": PI})])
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
        # e o que cada handler devolve é o que `POR_EVENTO` diz (o corpo de cada `on`)
        partes = re.split(r"\n  on (\w+)\(", src)
        for ev_name, corpo in zip(partes[1::2], partes[2::2]):
            do_handler = {m for m in re.findall(r'"([^"]*:[^"]*)"', corpo) if m in missao.VEREDITOS}
            self.assertEqual(do_handler, missao.POR_EVENTO[ev_name], ev_name)
        self.assertEqual(set(missao.POR_EVENTO["settle"]) | set(missao.POR_EVENTO["settle_refund"]), set(missao.VEREDITOS))
        # (a cobrança e o estorno transferidos com os identificadores observados: nenhum veredito é
        # desmentido pelo WAL)
        wal = [ev("intent", key="k1", tool="charge", args=CHARGE_ARGS), ev("escalate", key="k1", reason="transferred"),
               ev("intent", key="k2", tool="refund", args=REFUND_ARGS), ev("escalate", key="k2", reason="transferred")]
        j = [ev("mint", key="k1"), ev("timeout_unknown", key="k1", observed={"id": PI}), ev("mint", key="k2"),
             ev("timeout_unknown", key="k2", observed={"id": RE}), ev("transfer", key="k2", tool="refund"), HANDLER]
        for event, args in (("settle", (PI,)), ("settle_refund", (PI, RE))):
            for v in missao.POR_EVENTO[event]:
                sit, concl = missao.VEREDITOS[v]
                saida, doc = self.run_(wal, j, [conc(event=event, args=args, result=v)])
                self.assertEqual((saida, doc["missao"]["situacao"]), (0 if concl else 3, sit), v)
            # um veredito do outro evento é recusado
            outro = next(iter(set(missao.VEREDITOS) - missao.POR_EVENTO[event]))
            with self.assertRaises(OutraExecucao):
                self.run_(wal, j, [conc(event=event, args=args, result=outro)])

    def test_a_conciliacao_que_vale_e_a_dos_registros_de_agora(self):
        # ALTA-1 da segunda rodada: a conciliação feita antes de a execução mudar (retomada,
        # recuperação) não vale, qualquer que seja o desfecho do estorno
        wal, j = charged()
        velha = conc(regs=["wal:velho"])
        with self.assertRaises(OutraExecucao) as c:
            self.run_(wal, j + [END], [velha])
        self.assertIn("outro estado dos registros", str(c.exception))
        with self.assertRaises(OutraExecucao):
            self.run_(wal, j + [END], [conc(), velha])
        # uma anterior, de antes, superada pela última, feita agora
        self.assertEqual(self.situacao(wal, j + [END], [velha, conc()]), (0, "cobrado_e_atendivel"))
        # sem a fotografia (`registros` ausente) também não vale
        with self.assertRaises(OutraExecucao):
            self.run_(wal, j + [END], [conc(regs=[])])

    def test_a_conciliacao_e_a_execucao_do_programa(self):
        # o journal (que traz o veredito) ligado à fita e ao WAL dela pela identidade do passo
        wal, j = charged()
        for nome, c in {
            "sem fita": conc(tape=False),
            "fita de outra execução": conc(tape_run="outra"),
            # (06/12) o journal de outra conciliação: outro `nonce`
            "journal de outra conciliação": conc(nonce="c1"),
        }.items():
            with self.assertRaises(OutraExecucao, msg=nome):
                self.run_(wal, j + [END], [c])
        # o journal da conciliação sem a identidade do passo (anterior à A3): informa, não conclui
        saida, doc = self.run_(wal, j + [END], [conc(legado=True)])
        self.assertEqual((saida, doc["missao"]["situacao"], doc["missao"]["concluida"]), (3, "cobrado_e_atendivel", False))
        self.assertIn("não conferida", doc["missao"]["fonte"])

    def test_fita_da_conciliacao_exigida(self):
        # mesmo com o journal da conciliação anterior à A3 (sem a identidade do passo), a fita
        # dela é exigida: sem ela, nada liga o veredito ao programa
        wal, j = charged()
        with self.assertRaises(OutraExecucao) as c:
            self.run_(wal, j + [END], [conc(tape=False, legado=True)])
        self.assertIn("fita da conciliação", str(c.exception))

    def test_sem_ligacao_a_missao_nao_conclui(self):
        # (decisão de 06/12) os journals da execução sem a identidade do passo: nada prova que
        # são os desta execução; a missão é informada, não dada como concluída
        wal, j = charged()
        saida, doc = self.run_(wal, j + [END], [conc()], legado=True)
        self.assertEqual((saida, doc["missao"]["situacao"], doc["missao"]["concluida"], doc["ligacao"]),
                         (3, "cobrado_e_atendivel", False, "nao_conferida"))
        saida, doc = self.run_(wal, j + [END], [conc()])
        self.assertEqual((saida, doc["missao"]["concluida"], doc["ligacao"]), (0, True, "conferida"))
        # e sem cobrança pelo WAL, idem
        self.assertEqual(self.situacao([], [END], legado=True), (3, "sem_cobranca"))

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
        b = chain([ev("origin", run="r", program="p", nonce="n0"), ev("value", key="k1", value={"t": "pi_sim_000004"}),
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

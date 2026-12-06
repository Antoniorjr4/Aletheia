"""Regressões de `examples/agent01/estado.py` (Λgent-01, A2 e A3).

O utilitário decide se uma execução do agente está concluída. Errar para "concluída" é o defeito
grave: cada caso aqui é um WAL e um journal mínimos, escritos à mão, com o código esperado. Desde a
A3 os dois arquivos são encadeados por BLAKE3 (como os que o ARX grava) e o journal tem de citar
as mesmas chaves que o WAL: os casos montam a cadeia e as entradas `mint`/`tool` correspondentes.
Os pares produzidos por execuções reais estão nos testes Rust (`agent01.rs`, `agent01_conciliacao.rs`).
"""

import copy
import importlib.util
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "..", "..", "..")
sys.path.insert(0, os.path.join(ROOT, "runtimes", "python"))
from aletheia_runtime import blake3, canon  # noqa: E402

spec = importlib.util.spec_from_file_location("estado", os.path.join(ROOT, "examples", "agent01", "estado.py"))
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

CAP = {"cap": ["Pay.Charge", "Pay.Read", "Pay.Refund"]}
ARGS = {"k1": [CAP, "cus_ACME", 12000, "pedido-1001", "k1"], "k2": [CAP, "pi_sim_000001", "k2"]}
HEAD = {"kind": "run-keyids1", "detail": {"agent": "Cobrador", "event": "bill", "args": ["pedido", "cus_ACME"], "run": "r"}}
START = {"kind": "start", "detail": {"agent": "Cobrador", "event": "bill", "args": ["pedido", "cus_ACME"]}}
END = {"kind": "end", "detail": {"aborted_by_handler": False, "result": "cobrado"}}
HANDLER = {"kind": "end", "detail": {"aborted_by_handler": True, "result": "pendente"}}
ABORT = {"kind": "abort", "detail": {"code": "R0600"}}


def chain(entries):
    """Encadeia como o ARX: `seq`, `prev` e `hash` (BLAKE3 do corpo canônico)."""
    out, prev = [], "0" * 64
    for i, e in enumerate(entries):
        body = {"seq": i, "t": 0.0, "kind": e["kind"], "detail": copy.deepcopy(e["detail"]), "prev": prev}
        body["hash"] = blake3.hexdigest(canon.dumps(body).encode("utf-8"))
        prev = body["hash"]
        out.append(body)
    return out


def intent(k, args=None):
    return {"kind": "intent", "detail": {"key": k, "tool": "charge" if k == "k1" else "refund", "args": args or ARGS[k]}}


def close(k, status="done", evidence="reply"):
    return {"kind": "close", "detail": {"key": k, "status": status, "evidence": evidence}}


def escalate(k, reason="transferred"):
    return {"kind": "escalate", "detail": {"key": k, "reason": reason}}


def mint(k):
    return {"kind": "mint", "detail": {"key": k}}


TOOL = {"k1": "charge", "k2": "refund"}
LAT = {"k1": 0.002114092, "k2": 0.001402516}


def tool(k, result="pi_sim_000001", args=None, latency=None):
    return {"kind": "tool", "detail": {"key": k, "tool": TOOL[k], "args": args or ARGS[k], "commit": True, "result": result,
                                       "latency": latency if latency is not None else LAT[k]}}


def transfer(k):
    return {"kind": "transfer", "detail": {"key": k, "tool": "charge"}}


def tape(values, run="r", lat=None):
    """A fita de retomada: a origem e, para cada operação, o valor e o retorno (com a duração)."""
    lat = lat or LAT
    es = [{"kind": "origin", "detail": {"run": run}}]
    for k, v in values.items():
        es += [{"kind": "value", "detail": {"key": k, "value": {"t": v}}},
               {"kind": "ret", "detail": {"key": k, "tool": TOOL[k], "dt_us": round(lat[k] * 1e6), "r": {"ok": {"t": v}}}}]
    return chain(es)


def ran(*ks):
    """O journal de um passo que cunhou e executou as chaves `ks`, com resposta."""
    out = []
    for k in ks:
        out += [mint(k), tool(k)]
    return out


class Estado(unittest.TestCase):
    def doc(self, wal, journal):
        return mod.estado(chain([HEAD] + wal), chain([START] + journal))

    def saida(self, wal, journal):
        return self.doc(wal, journal)[0]

    def erro(self, wal, journal, trecho):
        with self.assertRaises(mod.OutraExecucao) as c:
            self.doc(wal, journal)
        self.assertIn(trecho, str(c.exception))

    def test_concluida(self):
        self.assertEqual(self.saida([intent("k1"), close("k1")], ran("k1") + [END]), 0)
        self.assertEqual(self.saida([], [END]), 0)
        self.assertEqual(
            self.saida([intent("k1"), close("k1"), intent("k2"), close("k2")], ran("k1", "k2") + [END]), 0
        )

    def test_falhou_sem_efeito(self):
        self.assertEqual(self.saida([intent("k1"), close("k1", "failed")], [mint("k1"), ABORT]), 1)
        self.assertEqual(self.saida([], [ABORT]), 1)

    def test_abortou_depois_de_uma_operacao_aplicada(self):
        # cobrou; o estorno foi recusado; o programa abortou: o cliente está cobrado (R3-1)
        wal = [intent("k1"), close("k1"), intent("k2"), close("k2", "failed")]
        saida, doc = self.doc(wal, ran("k1") + [mint("k2"), ABORT])
        self.assertEqual((saida, doc["aplicadas"], doc["programa"]), (3, ["k1"], "abortou"))
        self.assertEqual(self.saida([intent("k1"), close("k1")], ran("k1") + [ABORT]), 3)

    def test_aplicada_e_todo_estado_que_nao_e_failed(self):
        # B4 (quarta revisão): um estado futuro de fechamento não pode cair em "não aplicada"
        saida, doc = self.doc([intent("k1"), close("k1", "settled")], [mint("k1"), ABORT])
        self.assertEqual((saida, doc["aplicadas"]), (3, ["k1"]))
        saida, doc = self.doc([intent("k1"), close("k1", "failed")], [mint("k1"), ABORT])
        self.assertEqual((saida, doc["aplicadas"]), (1, []))

    def test_interrompida(self):
        # morta entre a cobrança e o estorno: nada em aberto no WAL, journal sem fim (N1)
        self.assertEqual(self.saida([intent("k1"), close("k1")], ran("k1")), 3)
        self.assertEqual(self.saida([intent("k1")], [mint("k1")]), 3)
        self.assertEqual(self.saida([], []), 3)
        # o fim tem de ser a ÚLTIMA entrada: um `end` seguido de mais entradas não é o fim
        self.assertEqual(self.saida([intent("k1"), close("k1")], ran("k1") + [END, {"kind": "note", "detail": {}}]), 3)
        self.assertEqual(self.saida([intent("k1"), close("k1")], ran("k1") + [END, START]), 3)
        # retomada interrompida antes de cunhar de novo uma chave do WAL: não é divergência
        self.assertEqual(self.saida([intent("k1"), close("k1"), intent("k2")], ran("k1")), 3)

    def test_transferida(self):
        j = [mint("k1"), transfer("k1"), HANDLER]
        self.assertEqual(self.saida([intent("k1"), escalate("k1")], j), 3)
        self.assertEqual(self.saida([intent("k1"), escalate("k1", "window: x")], j), 3)
        # fechada depois por `recover`: a obrigação some, mas o programa parou no tratador
        self.assertEqual(self.saida([intent("k1"), escalate("k1"), close("k1")], j), 3)
        # um `recover` posterior ao fim do programa escalou algo
        wal = [intent("k1"), close("k1"), intent("k2"), escalate("k2", "sem resposta conclusiva")]
        self.assertEqual(self.saida(wal, ran("k1") + [mint("k2"), END]), 3)
        # reescalada depois de fechada
        wal = [intent("k1"), escalate("k1"), close("k1"), escalate("k1")]
        self.assertEqual(self.saida(wal, [mint("k1"), END]), 3)

    def test_sagas(self):
        begin = {"kind": "saga_begin", "detail": {"saga": 1}}
        self.assertEqual(self.saida([begin, intent("k1"), close("k1")], ran("k1") + [END]), 3)
        self.assertEqual(self.saida([begin, {"kind": "saga_end", "detail": {"saga": 1, "residual": 2}}], [END]), 3)
        self.assertEqual(self.saida([{"kind": "saga_pending", "detail": {"saga": 1}}], [END]), 3)
        self.assertEqual(self.saida([begin, {"kind": "saga_end", "detail": {"saga": 1, "residual": 0}}], [END]), 0)

    def test_journal_de_outra_execucao(self):
        wal = chain([HEAD, intent("k1"), close("k1")])
        for outro in (
            {"agent": "Cobrador", "event": "bill", "args": ["pedido", "cus_BETA"]},
            {"agent": "Outro", "event": "bill", "args": ["pedido", "cus_ACME"]},
            {"agent": "Cobrador", "event": "pay", "args": ["pedido", "cus_ACME"]},
        ):
            with self.assertRaises(mod.OutraExecucao):
                mod.estado(wal, chain([{"kind": "start", "detail": outro}] + ran("k1") + [END]))
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(chain([HEAD]), chain([END]))
        with self.assertRaises(mod.OutraExecucao):
            mod.estado([], chain([START, END]))
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(chain([intent("k1"), close("k1")]), chain([START, END]))
        # o `start` tem de ser a primeira entrada
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, chain([mint("k1"), START, tool("k1"), END]))

    # ------------------------------------------------------------------ A3, item 5

    def test_cadeia_de_hashes(self):
        wal = chain([HEAD, intent("k1"), close("k1")])
        journal = chain([START] + ran("k1") + [END])
        self.assertEqual(mod.estado(wal, journal)[0], 0)
        # conteúdo adulterado, com o hash antigo
        w = copy.deepcopy(wal)
        w[2]["detail"]["status"] = "failed"
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(w, journal)
        j = copy.deepcopy(journal)
        j[-1]["detail"]["aborted_by_handler"] = True
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, j)
        # um registro do meio retirado: o seguinte não continua a cadeia
        with self.assertRaises(mod.OutraExecucao):
            mod.estado([wal[0], wal[2]], journal)
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, journal[:2] + journal[3:])
        # dois registros trocados de lugar
        with self.assertRaises(mod.OutraExecucao):
            mod.estado([wal[0], wal[2], wal[1]], journal)
        # registro sem `hash`
        w = copy.deepcopy(wal)
        del w[1]["hash"]
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(w, journal)
        # a cadeia refeita do zero passa (o hash não é assinatura: limite declarado no relatório)
        self.assertEqual(mod.estado(chain([HEAD, intent("k1"), close("k1")]), journal)[0], 0)

    def test_wal_cortado_e_detectado_pelo_journal(self):
        # M2 (quarta revisão): o WAL cortado numa fronteira de registro é um prefixo íntegro.
        # O journal registra a resposta de k2; o WAL não tem o desfecho
        self.erro([intent("k1"), close("k1"), intent("k2")], ran("k1", "k2") + [END], "WAL incompleto")
        # nem a intenção
        self.erro([intent("k1"), close("k1")], ran("k1", "k2") + [END], "WAL incompleto")
        # o journal registra a transferência; o WAL não tem a escalada
        self.erro([intent("k1")], [mint("k1"), transfer("k1"), HANDLER], "WAL incompleto")
        # a retomada registrou o desfecho (`resumed`); o WAL perdeu o `close`
        resumed = {"kind": "resumed", "detail": {"key": "k1", "outcome": "done", "tool": "charge"}}
        self.erro([intent("k1")], [mint("k1"), resumed, END], "WAL incompleto")
        # o WAL inteiro cortado depois do cabeçalho, com um journal que executou a cobrança
        self.erro([], ran("k1") + [END], "WAL incompleto")

    def test_chaves_divergentes(self):
        # a operação do WAL não aparece num journal que chegou ao fim
        self.erro([intent("k1"), close("k1"), intent("k2"), close("k2")], ran("k1") + [END], "chaves divergentes")
        # a mesma chave com outros argumentos (o estorno de outra cobrança)
        outro = [CAP, "pi_sim_000004", "k2"]
        j = ran("k1") + [mint("k2"), tool("k2", "re_sim_000006", outro), END]
        self.erro([intent("k1"), close("k1"), intent("k2"), close("k2")], j, "chaves divergentes")

    def test_limite_journal_de_outra_execucao_com_o_mesmo_desfecho(self):
        # M1 (quarta revisão), limite declarado: duas execuções do mesmo pedido que cobraram com
        # os mesmos argumentos e terminaram igual produzem journals indistinguíveis aqui. O
        # resultado do outro journal pode até ser outro identificador: o WAL não guarda o
        # resultado, e o journal não traz o identificador da execução.
        wal = [intent("k1"), close("k1")]
        outro = [mint("k1"), tool("k1", "pi_sim_000004"), END]
        self.assertEqual(self.saida(wal, outro), 0)

    def test_fita(self):
        # M-3/M-4 da revisão da A3: a fita liga o journal ao WAL pelo resultado de cada operação
        wal = chain([HEAD, intent("k1"), close("k1")])
        journal = chain([START] + ran("k1") + [END])
        self.assertEqual(mod.estado(wal, journal, tape({"k1": "pi_sim_000001"}))[0], 0)
        # o journal de outra execução: outro resultado para k1
        outro = chain([START, mint("k1"), tool("k1", "pi_sim_000004"), END])
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, outro, tape({"k1": "pi_sim_000001"}))
        # a fita de outra execução (outro `run`)
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, journal, tape({"k1": "pi_sim_000001"}, run="outra"))
        # a fita registra uma operação que o WAL não tem (WAL e journal cortados juntos)
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(chain([HEAD]), chain([START]), tape({"k1": "pi_sim_000001"}))
        # a queda entre o journal e a fita (o retorno não chegou à fita; o valor, gravado antes do
        # `close`, sim): o journal de outra execução, com outro resultado para k1, passa pela folga
        # da ligação por passo, e só o valor da fita o recusa
        so_valor_k1 = chain([{"kind": "origin", "detail": {"run": "r"}}, {"kind": "value", "detail": {"key": "k1", "value": {"t": "pi_sim_000001"}}}])
        self.assertEqual(mod.estado(wal, chain([START] + ran("k1")), so_valor_k1)[0], 3)
        with self.assertRaises(mod.OutraExecucao) as c:
            mod.estado(wal, chain([START, mint("k1"), tool("k1", "pi_sim_000004")]), so_valor_k1)
        self.assertIn("um resultado no journal e outro na fita", str(c.exception))
        # a fita com o valor (da recuperação) de uma operação que o WAL não tem: só esta
        # conferência pega (não há retorno ao vivo para a ligação por passo)
        so_valor = chain([{"kind": "origin", "detail": {"run": "r"}}, {"kind": "value", "detail": {"key": "k1", "value": {"t": "pi_sim_000001"}}}])
        with self.assertRaises(mod.OutraExecucao) as c:
            mod.estado(chain([HEAD]), chain([START, END]), so_valor)
        self.assertIn("a fita registra a operação k1", str(c.exception))
        # a fita sem a operação que o journal executou
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, journal, tape({}))
        # (06/12) a ligação por duração saiu: o journal sem a identidade do passo e com o mesmo
        # resultado não é recusado aqui; ele fica "não conferido" (test_identidade_do_passo)
        mesmo = chain([START, mint("k1"), tool("k1", latency=0.003), END])
        self.assertEqual(mod.estado(wal, mesmo, tape({"k1": "pi_sim_000001"}))[1]["ligacao"], "nao_conferida")
        # a fita contraditória
        t = tape({"k1": "pi_sim_000001"})
        t = chain([{"kind": x["kind"], "detail": x["detail"]} for x in t] + [{"kind": "value", "detail": {"key": "k1", "value": {"t": "pi_x"}}}])
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, journal, t)
        # exigida quando o WAL tem operação com chave; dispensada sem operação
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, journal, None, exigir_fita=True)
        self.assertEqual(mod.estado(chain([HEAD]), chain([START, END]), None, exigir_fita=True)[0], 0)

    def test_identidade_do_passo(self):
        # (decisão de 06/12) o journal traz `step` (run, n, nonce); a fita, o mesmo nonce na marca
        # do passo (`origin` no 0, `resume` nos seguintes)
        wal = chain([HEAD, intent("k1"), close("k1")])

        def inicio(n=0, nonce="n0", run="r"):
            return {"kind": "start", "detail": dict(START["detail"], step={"run": run, "n": n, "nonce": nonce})}

        def fita(*nonces):
            es = [{"kind": "origin", "detail": {"run": "r", "nonce": nonces[0]}},
                  {"kind": "value", "detail": {"key": "k1", "value": {"t": "pi_sim_000001"}}}]
            es += [{"kind": "resume", "detail": {"generation": i, "nonce": x}} for i, x in enumerate(nonces[1:], 1)]
            return chain(es)

        corpo = ran("k1") + [END]
        saida, doc = mod.estado(wal, chain([inicio()] + corpo), fita("n0"))
        self.assertEqual((saida, doc["ligacao"]), (0, "conferida"))
        # o journal do último passo de uma execução retomada duas vezes
        self.assertEqual(mod.estado(wal, chain([inicio(2, "n2")] + corpo), fita("n0", "n1", "n2"))[1]["ligacao"], "conferida")
        for nome, j, f, msg in (
            ("outro nonce", chain([inicio(nonce="x")] + corpo), fita("n0"), "nonce"),
            ("outro run", chain([inicio(run="s")] + corpo), fita("n0"), "outra execução"),
            ("journal de um passo anterior", chain([inicio(1, "n1")] + corpo), fita("n0", "n1", "n2"), "último passo"),
            ("passo que a fita não tem", chain([inicio(3, "n3")] + corpo), fita("n0", "n1"), "passo"),
            ("identidade incompleta", chain([{"kind": "start", "detail": dict(START["detail"], step={"run": "r"})}] + corpo), fita("n0"), "incompleta"),
            ("fita anterior à A3 (sem nonce)", chain([inicio()] + corpo),
             chain([{"kind": "origin", "detail": {"run": "r"}}, {"kind": "value", "detail": {"key": "k1", "value": {"t": "pi_sim_000001"}}}]), "nonce"),
        ):
            with self.assertRaises(mod.OutraExecucao, msg=nome) as c:
                mod.estado(wal, j, f)
            self.assertIn(msg, str(c.exception), nome)
        with self.assertRaises(mod.OutraExecucao):
            mod.estado(wal, chain([inicio()] + corpo), None)
        # sem a identidade, com a fita anterior à A3 (sem nonce): não é erro, mas não é conferida
        antiga = chain([{"kind": "origin", "detail": {"run": "r"}}, {"kind": "value", "detail": {"key": "k1", "value": {"t": "pi_sim_000001"}}}])
        self.assertEqual(mod.estado(wal, chain([START] + corpo), antiga)[1]["ligacao"], "nao_conferida")
        # (7ª revisão, BAIXA-1) sem a identidade, e a marca do passo na fita com nonce: o mesmo
        # `athc` grava os dois; não é o journal deste passo
        with self.assertRaises(mod.OutraExecucao) as c:
            mod.estado(wal, chain([START] + corpo), fita("n0"))
        self.assertIn("não traz a identidade do passo", str(c.exception))
        # (7ª revisão, MÉDIA) journal vazio de um passo em que a fita não registra nada depois da
        # marca: o processo morreu entre a marca e o `start`; interrompido, e a ligação vale
        saida, doc = mod.estado(wal, [], fita("n0", "n1"))
        self.assertEqual((saida, doc["programa"], doc["ligacao"], doc["aplicadas"]), (3, "interrompido", "conferida", ["k1"]))
        # o passo executou algo (a fita registra depois da marca): o journal vazio não é o dele
        self.assertEqual(mod.estado(wal, [], fita("n0"))[1]["ligacao"], "nao_conferida")
        # (8ª revisão) a queda entre a marca e o `start`, e depois `athc recover --retry-escalated`:
        # o valor da recuperação cai no segmento do passo vazio. O WAL fecha a operação pela
        # recuperação: o passo continua sem ter executado nada
        def fita_rec(evidence):
            w = chain([HEAD, intent("k1"), {"kind": "escalate", "detail": {"key": "k1", "reason": "x"}}, close("k1", evidence=evidence)])
            f = chain([{"kind": "origin", "detail": {"run": "r", "nonce": "n0"}}, {"kind": "resume", "detail": {"generation": 1, "nonce": "n1"}},
                       {"kind": "value", "detail": {"key": "k1", "value": {"t": "pi_sim_000001"}}}])
            return w, f
        w, f = fita_rec("recovery:resend")
        self.assertEqual(mod.estado(w, [], f)[1]["ligacao"], "conferida")
        w, f = fita_rec("reply")
        self.assertEqual(mod.estado(w, [], f)[1]["ligacao"], "nao_conferida")

    def test_consistencia_com_o_wal(self):
        # conferências que não dependem da ligação (decisão de 06/12): a ordem de gravação do
        # runtime. A resposta no journal vem do mesmo processo que fechou a operação com a
        # evidência da resposta (`reply`); um WAL que só a fechou pela recuperação não é o dele
        wal = chain([HEAD, intent("k1"), close("k1", evidence="recovery:resend")])
        with self.assertRaises(mod.OutraExecucao) as c:
            mod.estado(wal, chain([START] + ran("k1") + [END]), tape({"k1": "pi_sim_000001"}))
        self.assertIn("só a fecha por", str(c.exception))
        # a recusa (`tool_failed`) de uma operação que o WAL não tem
        falhou = {"kind": "tool_failed", "detail": {"key": "k1", "tool": "charge", "code": "R0600"}}
        with self.assertRaises(mod.OutraExecucao) as c:
            mod.estado(chain([HEAD]), chain([START, mint("k1"), falhou, ABORT]), None)
        self.assertIn("que o WAL não tem", str(c.exception))

    def test_registros_malformados(self):
        with self.assertRaises(mod.OutraExecucao):
            self.doc([{"kind": "intent", "detail": {"tool": "charge"}}], [END])
        with self.assertRaises(mod.OutraExecucao):
            self.doc([close("k1")], [END])
        with self.assertRaises(mod.OutraExecucao):
            self.doc([intent("k1"), intent("k1")], [mint("k1"), END])

    def test_linha_main(self):
        import subprocess
        import tempfile

        script = os.path.join(ROOT, "examples", "agent01", "estado.py")
        with tempfile.TemporaryDirectory() as d:
            w, j = os.path.join(d, "r.wal"), os.path.join(d, "r.jsonl")
            for path, es in ((w, chain([HEAD, intent("k1"), close("k1")])), (j, chain([START] + ran("k1") + [END]))):
                with open(path, "w", encoding="utf-8") as f:
                    f.write("".join(canon.dumps(e) + "\n" for e in es))
            # sem a fita ao lado do WAL (que tem operação com chave): erro
            r = subprocess.run([sys.executable, script, w, j], capture_output=True, text=True)
            self.assertEqual(r.returncode, 2, r.stdout)
            self.assertIn("fita", r.stdout)
            with open(w + ".tape", "w", encoding="utf-8") as f:
                f.write("".join(canon.dumps(e) + "\n" for e in tape({"k1": "pi_sim_000001"})))
            r = subprocess.run([sys.executable, script, w, j], capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            with open(j, "a", encoding="utf-8") as f:
                f.write('{"rasgado": ')
            r = subprocess.run([sys.executable, script, w, j], capture_output=True, text=True)
            self.assertEqual(r.returncode, 2, r.stdout)
            r = subprocess.run([sys.executable, script, w], capture_output=True, text=True)
            self.assertEqual(r.returncode, 2, r.stdout)


if __name__ == "__main__":
    unittest.main()

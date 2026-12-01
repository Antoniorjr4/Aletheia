"""Regressões de `examples/agent01/estado.py` (Λgent-01, A2; revisão independente, N1 e R3-1/R3-2).

O utilitário decide se uma execução do agente está concluída. Errar para "concluída" é o defeito
grave: cada caso aqui é um WAL e um journal mínimos, escritos à mão, com o código esperado.
"""

import importlib.util
import os
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("estado", os.path.join(HERE, "..", "..", "..", "examples", "agent01", "estado.py"))
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

HEAD = {"kind": "run-keyids1", "detail": {"agent": "Cobrador", "event": "bill", "args": ["pedido", "cus_ACME"], "run": "r"}}
START = {"kind": "start", "detail": {"agent": "Cobrador", "event": "bill", "args": ["pedido", "cus_ACME"]}}
END = {"kind": "end", "detail": {"aborted_by_handler": False, "result": "cobrado"}}
HANDLER = {"kind": "end", "detail": {"aborted_by_handler": True, "result": "pendente"}}
ABORT = {"kind": "abort", "detail": {"code": "R0600"}}


def intent(k):
    return {"kind": "intent", "detail": {"key": k, "tool": "charge"}}


def close(k, status="done"):
    return {"kind": "close", "detail": {"key": k, "status": status}}


def escalate(k, reason="transferred"):
    return {"kind": "escalate", "detail": {"key": k, "reason": reason}}


class Estado(unittest.TestCase):
    def saida(self, wal, journal):
        return mod.estado([HEAD] + wal, journal)[0]

    def test_concluida(self):
        self.assertEqual(self.saida([intent("k1"), close("k1")], [START, END]), 0)
        self.assertEqual(self.saida([], [START, END]), 0)
        self.assertEqual(self.saida([intent("k1"), close("k1"), intent("k2"), close("k2")], [START, END]), 0)

    def test_falhou_sem_efeito(self):
        self.assertEqual(self.saida([intent("k1"), close("k1", "failed")], [START, ABORT]), 1)
        self.assertEqual(self.saida([], [START, ABORT]), 1)

    def test_abortou_depois_de_uma_operacao_aplicada(self):
        # cobrou; o estorno foi recusado; o programa abortou: o cliente está cobrado (R3-1)
        wal = [intent("k1"), close("k1"), intent("k2"), close("k2", "failed")]
        saida, doc = mod.estado([HEAD] + wal, [START, ABORT])
        self.assertEqual((saida, doc["aplicadas"], doc["programa"]), (3, ["k1"], "abortou"))
        self.assertEqual(self.saida([intent("k1"), close("k1")], [START, ABORT]), 3)

    def test_interrompida(self):
        # morta entre a cobrança e o estorno: nada em aberto no WAL, journal sem fim (N1)
        self.assertEqual(self.saida([intent("k1"), close("k1")], [START]), 3)
        self.assertEqual(self.saida([intent("k1")], [START]), 3)
        self.assertEqual(self.saida([], [START]), 3)
        # o fim tem de ser a ÚLTIMA entrada: um `end` seguido de mais entradas não é o fim
        self.assertEqual(self.saida([intent("k1"), close("k1")], [START, END, {"kind": "tool", "detail": {}}]), 3)
        self.assertEqual(self.saida([intent("k1"), close("k1")], [START, END, START]), 3)

    def test_transferida(self):
        self.assertEqual(self.saida([intent("k1"), escalate("k1")], [START, HANDLER]), 3)
        self.assertEqual(self.saida([intent("k1"), escalate("k1", "window: x")], [START, HANDLER]), 3)
        # fechada depois por `recover`: a obrigação some, mas o programa parou no tratador
        self.assertEqual(self.saida([intent("k1"), escalate("k1"), close("k1")], [START, HANDLER]), 3)
        # um `recover` posterior ao fim do programa escalou algo
        self.assertEqual(self.saida([intent("k1"), close("k1"), intent("k2"), escalate("k2", "sem resposta conclusiva")], [START, END]), 3)
        # reescalada depois de fechada
        self.assertEqual(self.saida([intent("k1"), escalate("k1"), close("k1"), escalate("k1")], [START, END]), 3)

    def test_sagas(self):
        begin = {"kind": "saga_begin", "detail": {"saga": 1}}
        self.assertEqual(self.saida([begin, intent("k1"), close("k1")], [START, END]), 3)
        self.assertEqual(self.saida([begin, {"kind": "saga_end", "detail": {"saga": 1, "residual": 2}}], [START, END]), 3)
        self.assertEqual(self.saida([{"kind": "saga_pending", "detail": {"saga": 1}}], [START, END]), 3)
        self.assertEqual(self.saida([begin, {"kind": "saga_end", "detail": {"saga": 1, "residual": 0}}], [START, END]), 0)

    def test_journal_de_outra_execucao(self):
        for outro in (
            {"agent": "Cobrador", "event": "bill", "args": ["pedido", "cus_BETA"]},
            {"agent": "Outro", "event": "bill", "args": ["pedido", "cus_ACME"]},
            {"agent": "Cobrador", "event": "pay", "args": ["pedido", "cus_ACME"]},
        ):
            with self.assertRaises(mod.OutraExecucao):
                mod.estado([HEAD, intent("k1"), close("k1")], [{"kind": "start", "detail": outro}, END])
        with self.assertRaises(mod.OutraExecucao):
            mod.estado([HEAD], [END])
        with self.assertRaises(mod.OutraExecucao):
            mod.estado([], [START, END])
        with self.assertRaises(mod.OutraExecucao):
            mod.estado([intent("k1"), close("k1")], [START, END])


if __name__ == "__main__":
    unittest.main()

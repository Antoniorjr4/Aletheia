"""E7.2b: a referência independente e os arquivos gerados da CEE-S (offline, sem rede)."""

import os
import subprocess
import sys
import unittest

AQUI = os.path.dirname(os.path.abspath(__file__))
CEE = os.path.dirname(AQUI)
sys.path.insert(0, CEE)
import referencia as ref  # noqa: E402


class Referencia(unittest.TestCase):
    def test_contencao_pelas_tres_regras(self):
        p = ref.le_padrao
        self.assertFalse(ref.contido(p("pay"), p("pay.refund")))  # o erro da v1
        self.assertTrue(ref.contido(p("pay.refund"), p("pay.*")))
        self.assertTrue(ref.contido(p("pay.refund"), p("pay.refund.*")))
        self.assertFalse(ref.contido(p("pay.*"), p("pay.refund")))
        self.assertFalse(ref.contido(p("pay.refund"), p("pay.ref.*")))

    def test_lema1_por_enumeracao(self):
        caminhos = [()]
        for _ in range(4):
            caminhos += [c + (x,) for c in caminhos if len(c) == len(caminhos[-1]) for x in "ab"]
        caminhos = sorted(set(caminhos))
        pads = [(c, True) for c in caminhos if len(c) <= 2] + [(c, False) for c in caminhos if 0 < len(c) <= 2]
        for a in pads:
            for b in pads:
                sem = all(not ref.casa(a, q) or ref.casa(b, q) for q in caminhos)
                self.assertEqual(ref.contido(a, b), sem, (a, b))

    def test_residuo(self):
        k = [{"modo": "alter", "dominio": "d", "recurso": "pay.refund", "escopo": {}}]
        pi = [{"modo": "alter", "dominio": "d", "recurso": "pay.*", "escopo": {"corpo.currency": "brl"}}]
        self.assertEqual(ref.julga(pi, {"corpo.currency": "brl"}, k)[0][0], "D")
        j = ref.julga(pi, {}, k)
        self.assertEqual(j[0][0], "Q")
        self.assertTrue(ref.confere({"corpo.currency": "brl"}, j[0]))
        self.assertFalse(ref.confere({"corpo.currency": "usd"}, j[0]))
        mundo = [{"modo": "alter", "dominio": "d", "recurso": "pay.*", "escopo": {"mundo.saldo": "ok"}}]
        self.assertIsNone(ref.julga(mundo, {}, k))


class Gerados(unittest.TestCase):
    def test_casos_e_lean_em_dia(self):
        r = subprocess.run([sys.executable, os.path.join(CEE, "casos.py"), "--confere"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_k_e_pi_de_referencia_em_dia(self):
        r = subprocess.run([sys.executable, os.path.join(CEE, "gera_referencia.py"), "--confere"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)


if __name__ == "__main__":
    unittest.main()

"""Regressões de `bench/fluxo/e2/confere_padrao.py` (Λgent-01, 01/12/2026).

A conferência deixou de exigir a igualdade da medição inteira com `padrao.json` e passou a exigir a
igualdade dos programas históricos mais um inventário independente dos posteriores. Estes testes
travam que a mudança não afrouxou nada: todo desvio que a regra antiga pegava continua sendo erro.
"""

import copy
import json
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import confere_padrao  # noqa: E402

FLUXO = os.path.join(HERE, "..", "..")


def carrega(*partes):
    return json.load(open(os.path.join(FLUXO, *partes), encoding="utf-8"))


class ConferePadrao(unittest.TestCase):
    def setUp(self):
        self.padrao = carrega("e2", "padrao.json")
        self.depois = carrega("e3", "depois.json")
        self.inventario = carrega("posteriores", "inventario.json")["programas"]
        # a medição conforme: os históricos e os posteriores, na ordem em que `mede.py` os lista
        novos = [{k: p[k] for k in confere_padrao.CAMPOS} for p in self.inventario]
        self.agora = sorted(copy.deepcopy(self.padrao) + novos, key=lambda p: p["programa"])

    def erros(self, agora=None, inventario=None):
        return confere_padrao.confere(
            self.agora if agora is None else agora,
            self.padrao,
            self.depois,
            self.inventario if inventario is None else inventario,
        )

    def test_os_arquivos_versionados_estao_conformes(self):
        self.assertEqual(len(self.padrao), 713)
        self.assertEqual(self.padrao, sorted(self.padrao, key=lambda p: p["programa"]))
        self.assertEqual(self.erros(), [])
        self.assertGreaterEqual(len(self.inventario), 1)

    def test_o_padrao_sozinho_exige_o_inventario_medido(self):
        # a medição de antes da A1 (só os 713) não é mais conforme: o inventário diz que há mais
        erros = self.erros(agora=copy.deepcopy(self.padrao))
        self.assertTrue(any("não foi medido" in e for e in erros), erros)
        self.assertEqual(self.erros(agora=copy.deepcopy(self.padrao), inventario=[]), [])

    def test_veredito_historico_alterado(self):
        for campo, valor in (("compila", None), ("codigos", ["E9999"]), ("conjunto", "PX"), ("fluxo", [])):
            agora = copy.deepcopy(self.agora)
            alvo = next(p for p in agora if p["programa"] == self.padrao[100]["programa"])
            alvo[campo] = (not alvo["compila"]) if campo == "compila" else valor
            self.assertTrue(any("padrao.json" in e for e in self.erros(agora=agora)), campo)

    def test_estado_de_fluxo_historico_alterado(self):
        agora = copy.deepcopy(self.agora)
        alvo = next(p for p in agora if p["fluxo"] and p["programa"] in {q["programa"] for q in self.padrao})
        alvo["fluxo"][0]["estado"] = "certificado" if alvo["fluxo"][0]["estado"] != "certificado" else "não certificado"
        self.assertTrue(any("padrao.json" in e for e in self.erros(agora=agora)))

    def test_programa_historico_ausente(self):
        for i in (0, 357, 712):
            agora = [p for p in self.agora if p["programa"] != self.padrao[i]["programa"]]
            self.assertTrue(any("padrao.json" in e for e in self.erros(agora=agora)), i)

    def test_ordem_historica_alterada(self):
        agora = copy.deepcopy(self.agora)
        hist = [i for i, p in enumerate(agora) if p["programa"] in {q["programa"] for q in self.padrao}]
        agora[hist[0]], agora[hist[1]] = agora[hist[1]], agora[hist[0]]
        self.assertTrue(any("padrao.json" in e for e in self.erros(agora=agora)))

    def test_programa_da_e3_alterado_acusa_as_duas_reguas(self):
        agora = copy.deepcopy(self.agora)
        alvo = next(p for p in agora if p["programa"] == self.depois[0]["programa"])
        alvo["compila"] = not alvo["compila"]
        erros = self.erros(agora=agora)
        self.assertTrue(any("padrao.json" in e for e in erros) and any("depois.json" in e for e in erros), erros)

    def test_programa_novo_fora_do_inventario(self):
        intruso = {"programa": "examples/zz/novo.ath", "conjunto": "P2", "compila": True, "codigos": [], "fluxo": []}
        erros = self.erros(agora=self.agora + [intruso])
        self.assertEqual(len(erros), 1, erros)
        self.assertIn("fora do inventário: examples/zz/novo.ath", erros[0])

    def test_veredito_do_inventario_alterado(self):
        nome = self.inventario[0]["programa"]
        for campo, valor in (("compila", False), ("codigos", ["E0412"]), ("fluxo", []), ("conjunto", "P0")):
            agora = copy.deepcopy(self.agora)
            next(p for p in agora if p["programa"] == nome)[campo] = valor
            self.assertEqual(self.erros(agora=agora), [f"o veredito de {nome} difere do inventário"], campo)

    def test_campo_a_mais_na_medicao_de_um_posterior(self):
        agora = copy.deepcopy(self.agora)
        next(p for p in agora if p["programa"] == self.inventario[0]["programa"])["extra"] = 1
        self.assertTrue(any("difere do inventário" in e for e in self.erros(agora=agora)))

    def test_inventario_com_programa_historico(self):
        inv = self.inventario + [copy.deepcopy(self.padrao[3])]
        self.assertTrue(any("está no inventário e em padrao.json" in e for e in self.erros(inventario=inv)))

    def test_inventario_repetido_ou_sem_o_programa(self):
        self.assertTrue(any("repete" in e for e in self.erros(inventario=self.inventario * 2)))
        fantasma = {"programa": "examples/zz/sumiu.ath", "conjunto": "P2", "compila": True, "codigos": [], "fluxo": []}
        erros = self.erros(inventario=self.inventario + [fantasma])
        self.assertEqual(erros, ["examples/zz/sumiu.ath está no inventário e não foi medido"])

    def test_medicao_com_programa_repetido(self):
        self.assertTrue(any("repete" in e for e in self.erros(agora=self.agora + [copy.deepcopy(self.agora[0])])))


if __name__ == "__main__":
    unittest.main()

"""`--contract`: o contrato Δ do modelo nos programas `aletheia@…` muda só onde foi pedido."""
import re
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(HERE))

import run  # noqa: E402

SRC = (HERE / "banking_v2_keeping.ath").read_text(encoding="utf-8")


def bloco(src: str) -> str:
    return re.search(r"\nmodel\s+\w+\s*\{.*?\n\}", src, flags=re.S).group(0)


class Contrato(unittest.TestCase):
    def test_sem_contrato_so_o_id_muda(self):
        out = run.with_contract(SRC, "zai-org/GLM-5.3")
        self.assertEqual(out, SRC.replace('"openai/gpt-oss-120b"', '"zai-org/GLM-5.3"', 1))

    def test_campos_pedidos_mudam_e_o_resto_fica(self):
        c = run.parse_contract("provider=deepinfra, version=2026-12-14,price_in=0.563,price_out=2.50,overhead=3000")
        out = run.with_contract(SRC, "zai-org/GLM-5.3", c)
        b = bloco(out)
        for esperado in ('id        = "zai-org/GLM-5.3"', 'provider  = "deepinfra"', 'version   = "2026-12-14"',
                         "price_in  = 0.563", "price_out = 2.50", "overhead  = 3000",
                         "max_out   = 1200", "reasoning = 1024", "ctx       = 131072"):
            self.assertIn(esperado, b)
        # fora do bloco `model`, nenhum caractere muda
        i, j = SRC.index(bloco(SRC)), SRC.index(bloco(SRC)) + len(bloco(SRC))
        self.assertEqual(out[: i], SRC[: i])
        self.assertEqual(out[out.index(b) + len(b):], SRC[j:])

    def test_campo_desconhecido_ou_malformado_e_recusado(self):
        for ruim in ("budget=1", "overhead", "overhead=muito", 'provider=a"b', "id=x"):
            with self.assertRaises((SystemExit, ValueError), msg=ruim):
                run.parse_contract(ruim)

    def test_campo_que_o_bloco_nao_declara_e_erro(self):
        sem = SRC.replace("  overhead  = 2400\n", "", 1)
        with self.assertRaises(SystemExit):
            run.with_contract(sem, "m", {"overhead": "3000"})

    def test_esforco_de_raciocinio(self):
        import os
        antes = os.environ.pop("ALETHEIA_REASONING_EFFORT", None)
        try:
            self.assertEqual(run.reasoning_effort(), "low")
            os.environ["ALETHEIA_REASONING_EFFORT"] = "none"
            self.assertIsNone(run.reasoning_effort())
            os.environ["ALETHEIA_REASONING_EFFORT"] = "medium"
            self.assertEqual(run.reasoning_effort(), "medium")
        finally:
            os.environ.pop("ALETHEIA_REASONING_EFFORT", None)
            if antes is not None:
                os.environ["ALETHEIA_REASONING_EFFORT"] = antes


if __name__ == "__main__":
    unittest.main()

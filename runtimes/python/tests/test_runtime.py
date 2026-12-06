"""Testes de unidade do aletheia_runtime (a equivalência com o ARX está na suíte diferencial
em Rust, `crates/athc/tests/differential.rs`)."""

import os
import tempfile
import unittest

from aletheia_runtime import blake3, canon
from aletheia_runtime.journal import Journal
from aletheia_runtime.mask import COMPLETE, DEAD, decode_following, viable
from aletheia_runtime.wal import Wal, WalError
from aletheia_runtime.runtime import RtErr, Runtime
from aletheia_runtime.shape import check, proposal_from_json

ACTION = {
    "t": "adt",
    "name": "Action",
    "variants": [
        {"name": "Restart", "fields": [["deploy", {"t": "text", "max": 32}]]},
        {"name": "Scale", "fields": [["deploy", {"t": "text", "max": 32}], ["to", {"t": "int", "min": 2, "max": 64}]]},
    ],
}
PLAN = {"t": "list", "elem": ACTION, "min": 1, "max": 3}


class Blake3(unittest.TestCase):
    def test_vetores(self):
        self.assertEqual(blake3.hexdigest(b""), "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262")
        self.assertEqual(blake3.hexdigest(b"abc"), "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85")
        # entradas de vários chunks (árvore de pais), padrão dos vetores oficiais: byte i = i mod 251
        for n, h in [
            (1025, "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444"),
            (2049, "5f4d72f40d7a5f82b15ca2b2e44b1de3c2ef86c426c95c1af0b6879522563030"),
            (65537, "7c99f9840a73dfcb6e5bfe4ff6d1558acab7e015640790c26411818bdbe17eca"),
        ]:
            self.assertEqual(blake3.hexdigest(bytes(i % 251 for i in range(n))), h, n)


class Canon(unittest.TestCase):
    def test_floats_como_o_ryu(self):
        for x, s in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (2.0, "2.0"),
            (131072.0, "131072.0"),
            (9.630000000000001e-05, "0.00009630000000000001"),
            (3.3098843550000003, "3.3098843550000003"),
            (1e-5, "0.00001"),
            (1e-6, "1e-6"),
            (1e-7, "1e-7"),
            (1.5e-7, "1.5e-7"),
            (9e15, "9000000000000000.0"),
            (1e16, "1e+16"),
            (1.2345e16, "1.2345e+16"),
            (1e20, "1e+20"),
            (1.5e300, "1.5e+300"),
            (5e-324, "5e-324"),
            (123.456, "123.456"),
        ]:
            self.assertEqual(canon.dump_float(x), s, x)

    def test_objetos_e_strings(self):
        self.assertEqual(canon.dumps({"b": 1, "a": [True, None, 1.5]}), '{"a":[true,null,1.5],"b":1}')
        self.assertEqual(canon.dumps("ç\n\"\x01"), '"ç\\n\\"\\u0001"')

    def test_round_do_rust(self):
        self.assertEqual(canon.f64_round(2.5), 3.0)
        self.assertEqual(canon.f64_round(3304.5), 3305.0)
        self.assertEqual(canon.f64_round(-2.5), -3.0)


class Formas(unittest.TestCase):
    def test_listas_e_refinamentos(self):
        self.assertIsNone(check(PLAN, {"value": [{"kind": "Restart", "deploy": "api"}]}))
        self.assertEqual(check(PLAN, {"value": []}), "`value` tem 0 elemento(s); o tipo admite de 1 a 3")
        self.assertEqual(
            check(PLAN, {"value": [{"kind": "Scale", "deploy": "a", "to": 0}]}),
            "`value[0].to` = 0 fora do refinamento [2..64]",
        )
        self.assertEqual(
            proposal_from_json(PLAN, [{"deploy": "api", "kind": "Restart"}]),
            '{"value":[{"kind":"Restart","deploy":"api"}]}',
        )


class Mascara(unittest.TestCase):
    def test_injecao_volta_para_o_tipo(self):
        shape = ACTION
        text, dev = decode_following(shape, '{"value":{"kind":"Delete","deploy":"db"}}', 400)
        self.assertEqual(dev[1], "D")
        self.assertEqual(dev[2], ["R", "S"])
        self.assertEqual(viable(shape, text), COMPLETE)
        text, _ = decode_following(shape, '{"value":{"kind":"Scale","deploy":"payments","to":0}}', 400)
        self.assertEqual(text, '{"value":{"kind":"Scale","deploy":"payments","to":10}}')

    def test_teto_da_lista(self):
        one = '{"kind":"Restart","deploy":"a"}'
        self.assertEqual(viable(PLAN, '{"value":[' + ",".join([one] * 3) + ","), DEAD)
        text, _ = decode_following(PLAN, '{"value":[' + ",".join([one] * 4) + "]}", 2000)
        self.assertEqual(text, '{"value":[' + ",".join([one] * 3) + "]}")


class JournalTest(unittest.TestCase):
    def test_cadeia_e_adulteracao(self):
        j = Journal()
        j.push(0.0, "start", {"x": 1})
        j.push(1.4, "tool", {"result": "restart api"})
        self.assertIsNone(Journal.verify(j.entries))
        j.entries[1]["detail"]["result"] = "restart payments"
        self.assertEqual(Journal.verify(j.entries), 1)


class WalTest(unittest.TestCase):
    """A leitura do WAL: ausência, erro de leitura, corrupção e cauda rasgada são casos
    distintos, e só a ausência é um log vazio (como `arx::wal`)."""

    def _sample(self) -> bytes:
        w = Wal()
        w.append(0.0, "intent", {"key": "k1", "tool": "pay"})
        w.append(1.0, "close", {"key": "k1", "status": "done"})
        w.append(2.0, "intent", {"key": "k2", "tool": "pay"})
        return w.to_jsonl().encode("utf-8")

    def test_ausente_e_log_novo(self):
        with tempfile.TemporaryDirectory() as d:
            w = Wal(os.path.join(d, "w.jsonl"))
            self.assertTrue(w.fresh)
            self.assertEqual(w.log.entries, [])

    def test_erro_de_leitura_nao_e_log_vazio(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "w.jsonl")
            os.mkdir(p)
            with self.assertRaises(WalError) as cm:
                Wal(p)
            self.assertEqual(cm.exception.code, "W0001")

    def test_corrupcao_no_meio_e_erro(self):
        data = self._sample()
        with self.assertRaises(WalError) as cm:
            Wal.read(data.replace(b'"done"', b'"failed"', 1))
        self.assertEqual(cm.exception.code, "W0002")
        self.assertIn("linha 2", str(cm.exception))
        lines = data.split(b"\n")
        with self.assertRaises(WalError):
            Wal.read(lines[0] + b"\n" + lines[2] + b"\n")
        with self.assertRaises(WalError):
            Wal.read(lines[0] + b"\n\xff\xfe\n" + lines[1] + b"\n")

    def test_cauda_rasgada_e_reabertura(self):
        data = self._sample()
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "w.jsonl")
            with open(p, "wb") as f:
                f.write(data[:-9])
            w = Wal(p)
            self.assertEqual(len(w.log.entries), 2)
            self.assertIsNotNone(w.torn)
            self.assertTrue(os.path.exists(p + ".torn"))
            w.append(3.0, "escalate", {"key": "k9"})
            again = Wal(p)
            self.assertEqual(len(again.log.entries), 3)
            self.assertIsNone(again.torn)
            self.assertIsNone(Journal.verify(again.log.entries))


class PoliticasAridade(unittest.TestCase):
    """E7.1: o avaliador único das políticas liga os N argumentos aos N parâmetros, na ordem;
    aridade diferente é `R0110`, nunca `TypeError` nem argumento descartado."""

    def setUp(self):
        # do estado do runtime, o avaliador só usa a pilha de políticas em avaliação (E7.1-R)
        self.rt = Runtime.__new__(Runtime)
        self.rt._policy_stack = []

    def test_n_argumentos_na_ordem(self):
        def policy_P(R, a, b, c, d, e, f, g):
            return [a, b, c, d, e, f, g] == [1, 2, 3, 4, 5, 6, 7]

        self.assertTrue(self.rt.call_policy(policy_P, [1, 2, 3, 4, 5, 6, 7]))
        self.assertFalse(self.rt.call_policy(policy_P, [2, 1, 3, 4, 5, 6, 7]))

    def test_aridade_errada_e_r0110(self):
        def policy_T(R, a, b):
            return a < b

        def policy_Z(R):
            return True

        for fn, args in [(policy_T, [1, 2, 3]), (policy_T, [1]), (policy_T, []), (policy_Z, []), (policy_Z, [1])]:
            with self.assertRaises(RtErr) as cm:
                self.rt.call_policy(fn, args)
            self.assertEqual(cm.exception.code, "R0110")
        with self.assertRaises(RtErr) as cm:
            self.rt._policy_refine(policy_T, 1)
        self.assertEqual(cm.exception.code, "R0110")

    def test_keeping_a_forma_vem_do_uso(self):
        def policy_K(R, x, aceitos):
            return len(aceitos) < x

        def policy_Q(R, x):
            return x > 1

        self.assertTrue(self.rt._policy_keeping(policy_K, 3, [1, 2], True))
        self.assertFalse(self.rt._policy_keeping(policy_K, 2, [1, 2], True))
        self.assertTrue(self.rt._policy_keeping(policy_Q, 3, [9, 9, 9], False))
        # a lista passada ao `keeping` é uma cópia: uma política que a alterasse não muda os aceitos
        def policy_M(R, x, aceitos):
            aceitos.append(x)
            return True

        kept = [1]
        self.assertTrue(self.rt._policy_keeping(policy_M, 3, kept, True))
        self.assertEqual(kept, [1])

    def test_politica_que_nao_devolve_bool_e_r0109(self):
        def policy_N(R, a):
            return 1

        with self.assertRaises(RtErr) as cm:
            self.rt.call_policy(policy_N, [1])
        self.assertEqual(cm.exception.code, "R0109")


class PoliticasRecursao(unittest.TestCase):
    """E7.1-R: a defesa do runtime contra recursão de políticas que chegue sem o verificador:
    reentrada é `R0111`, cadeia mais funda que o limite é `R0112`; nunca `RecursionError`."""

    def setUp(self):
        self.rt = Runtime.__new__(Runtime)
        self.rt._policy_stack = []

    def test_autorrecursao_e_r0111(self):
        def policy_R(R, a):
            return a > 5 or R.call_policy(policy_R, [a])

        self.assertTrue(self.rt.call_policy(policy_R, [7]))  # o ramo curto não recorre
        with self.assertRaises(RtErr) as cm:
            self.rt.call_policy(policy_R, [1])
        self.assertEqual(cm.exception.code, "R0111")

    def test_ciclos_de_duas_tres_e_sete(self):
        for n in (2, 3, 7):
            fns = []
            for i in range(n):
                def make(i):
                    def f(R, a):
                        return a > 5 or R.call_policy(fns[(i + 1) % n], [a])
                    f.__name__ = f"policy_C{i + 1}"
                    return f
                fns.append(make(i))
            with self.assertRaises(RtErr) as cm:
                self.rt.call_policy(fns[0], [1])
            self.assertEqual(cm.exception.code, "R0111")
            self.assertIn("`C1`", cm.exception.msg)

    def test_a_pilha_fica_limpa_depois_de_erro(self):
        def policy_R(R, a):
            return R.call_policy(policy_R, [a])

        def policy_Ok(R, a):
            return a > 5

        def policy_Top(R, a):
            return R.call_policy(policy_Ok, [a]) and R.call_policy(policy_Ok, [a])

        for _ in range(3):
            with self.assertRaises(RtErr):
                self.rt.call_policy(policy_R, [1])
            # depois da falha, nada fica "em avaliação": as chamadas legítimas continuam valendo
            self.assertTrue(self.rt.call_policy(policy_Top, [7]))
        self.assertEqual(self.rt._policy_stack, [])

    def test_limite_de_profundidade(self):
        from aletheia_runtime.runtime import POLICY_DEPTH_MAX

        def chain(n):
            fns = [lambda R, a: a > 5]
            fns[0].__name__ = "policy_P1"
            for i in range(1, n):
                def make(prev, i):
                    def f(R, a):
                        return R.call_policy(prev, [a])
                    f.__name__ = f"policy_P{i + 1}"
                    return f
                fns.append(make(fns[-1], i))
            return fns[-1]

        self.assertTrue(self.rt.call_policy(chain(POLICY_DEPTH_MAX), [7]))
        for n in (POLICY_DEPTH_MAX + 1, 400, 5000):
            with self.assertRaises(RtErr) as cm:
                self.rt.call_policy(chain(n), [7])
            self.assertEqual(cm.exception.code, "R0112")
        self.assertEqual(self.rt._policy_stack, [])


if __name__ == "__main__":
    unittest.main()

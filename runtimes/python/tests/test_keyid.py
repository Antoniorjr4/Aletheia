"""A derivação das identidades externas das chaves (`aletheia_runtime.keyid`): os mesmos vetores
de `arx::keyid` (`crates/arx/src/keyid.rs`, `os_vetores_fixos_sao_os_do_python`)."""

import unittest

from aletheia_runtime import keyid
from aletheia_runtime.keyid import COMP, OP, KeyIds

VETORES = [
    ("exec-1", bytes(range(32)), 1, OP, "e5d3025521a6c9980c40df98ab0bdadeeff5d9e7901ff3388eb2456e4f569cbc"),
    ("exec-1", bytes(range(32)), 1, COMP, "33cc35072b2f66bba588474d5f20421dddec6c25d766fede3ee666cfd4924478"),
    ("execução ✓", b"\xff" * 32, 2**64 - 1, COMP, "8fb934c753410ffe4a31b45ace97bb1299304d3c158ebb101e959469ce61159c"),
]


class KeyIdTest(unittest.TestCase):
    def test_vetores_fixos(self):
        for run, secret, n, role, want in VETORES:
            self.assertEqual(KeyIds(run, secret).wire(n, role), want)

    def test_legada(self):
        k = KeyIds("r")
        self.assertEqual((k.wire(3, OP), k.wire(3, COMP), k.compensates(3), k.hardened), ("r:k3", "r:k3", None, False))

    def test_dominios_separados_e_estavel(self):
        k = KeyIds("r", b"\x07" * 32)
        op = k.wire(1, OP)
        self.assertEqual(op, k.wire(1))
        self.assertEqual(k.compensates(1), op)
        self.assertEqual(len({op, k.wire(1, COMP), k.wire(2, OP), KeyIds("s", b"\x07" * 32).wire(1), KeyIds("r", b"\x08" * 32).wire(1)}), 5)
        self.assertNotIn("07" * 32, repr(k))
        with self.assertRaises(ValueError):
            KeyIds("r", b"curto")
        with self.assertRaises(ValueError):
            k.wire(1, "outro")

    def test_o_compensador_chega_pelo_papel(self):
        class ComPapel:
            def __init__(self):
                self.log = []

            def call(self, tool, args):
                self.log.append(("call", tool))
                return None, 0.0

            def compensate(self, tool, args):
                self.log.append(("compensate", tool))
                return None, 0.0

        class SemPapel:
            def __init__(self):
                self.log = []

            def call(self, tool, args):
                self.log.append(("call", tool))
                return None, 0.0

        a, b = ComPapel(), SemPapel()
        keyid.compensate(a, "refund", [])
        keyid.compensate(b, "refund", [])
        self.assertEqual((a.log, b.log), ([("compensate", "refund")], [("call", "refund")]))


if __name__ == "__main__":
    unittest.main()

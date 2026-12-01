"""A identidade externa das chaves de idempotência (Ciclo 2, endurecimento da E2): a mesma
derivação de `arx::keyid`.

Dentro do runtime, a chave é o contador da cunhagem (`k{n}`); isso não muda. Um host que fala com
um provedor deriva daqui o que sai:

* legada: `{run}:k{n}`, para a operação e para a compensação;
* versão 1: `HMAC-SHA-256(s, m)` em hexadecimal, com `s` o segredo de 32 bytes da execução e

      m = "aletheia/keyid/v1" 0x00  papel 0x00  len(run) em u32 big-endian  run (UTF-8)  n em u64 big-endian

  com `papel` = `op` (a operação, os reenvios e a consulta) ou `comp` (a compensação dela).

O runtime Python não tem host de provedor real: o que ele garante é o **papel** (o compensador
chega ao host por `compensate`, não por `call`), e esta função é a que um host usa. Não é prova
de coisa alguma: é uma hipótese operacional (`docs/CICLO-2.md`, seção 4).
"""

import hashlib
import hmac
import struct

VERSION = 1
_DOMAIN = b"aletheia/keyid/v1"
OP, COMP = "op", "comp"


def message(run: str, n: int, role: str) -> bytes:
    if role not in (OP, COMP):
        raise ValueError(f"papel desconhecido: {role!r}")
    r = run.encode("utf-8")
    return _DOMAIN + b"\x00" + role.encode("ascii") + b"\x00" + struct.pack(">I", len(r)) + r + struct.pack(">Q", n)


class KeyIds:
    """`KeyIds(run)` é a legada; `KeyIds(run, secret)` é a versão 1."""

    def __init__(self, run: str, secret: bytes | None = None):
        if secret is not None and len(secret) != 32:
            raise ValueError("o segredo da derivação tem 32 bytes")
        self.run, self._secret = run, secret

    @property
    def hardened(self) -> bool:
        return self._secret is not None

    def wire(self, n: int, role: str = OP) -> str:
        if self._secret is None:
            return f"{self.run}:k{n}"
        return hmac.new(self._secret, message(self.run, n, role), hashlib.sha256).hexdigest()

    def compensates(self, n: int) -> str | None:
        """A referência à operação que a compensação leva ao provedor (só na versão 1)."""
        return self.wire(n, OP) if self.hardened else None

    def __repr__(self) -> str:
        return f"KeyIds({self.run!r}, {'‹oculto›' if self.hardened else 'legada'})"


def compensate(host, tool: str, args: list):
    """A chamada ao compensador: pelo `compensate` do host, se ele distingue o papel; senão, a
    chamada comum (um host sem identidade externa)."""
    f = getattr(host, "compensate", None)
    return f(tool, args) if f is not None else host.call(tool, args)

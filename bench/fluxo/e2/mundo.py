"""Ciclo 2, E2c: o mundo "e2" (chamadas com chave) no runtime Python, com o observável completo.

    python3 mundo.py programa.py --salt S [--arg-json J ...]

Estende o mundo "e4" (`bench/fluxo/e4/mundo.py`) com as ferramentas com chave, as mesmas de
`lean/Aletheia/Flow/Run.lean` (`unk`, `st`) e de `crates/athc/tests/ciclo2_e2c.rs` (ARX):

* a chamada com chave termina em `TimeoutUnknown` se o primeiro argumento contém `to`;
* a `k`-ésima tentativa da reconciliação (reenvio de `idempotent`, consulta de `queryable`):
  "não aplicada" com `tna`; desconhecida sempre com `tex`, e na primeira com `t2`; senão
  aplicada, com `r` e os 12 primeiros caracteres (`None` em `kwipe` e `kpub`);
* fora do timeout: `kpay`, `kq` e `ko` falham com `zz` e devolvem `p` e os 12 primeiros;
  `krefund` (o compensador de `kpay`) falha com `rf`.

O traço tem, além do da E4, a consulta (`{"query": t, "args": …}`) e a transferência
(`{"transfer": t, "args": …}`). A transferência é registrada no momento em que o runtime a executa
(`Runtime.transfer`), com os argumentos da obrigação; e o journal tem de mostrá-la logo depois da
última tentativa da reconciliação daquela chave (`journal_em_ordem`, revisão da E2, M1), com as
mesmas chaves e ferramentas, na mesma ordem, das transferências executadas. A consulta registra os
argumentos da obrigação que o runtime está reconciliando (`Runtime.status` recebe só a chave), e a
chave e a ferramenta consultadas têm de ser as dela (segunda revisão da E2, R2-M1). A chave
não aparece nos argumentos. O desfecho de um evento encerrado pelo tratador é
`{"r": "abort", "v": valor}`.
"""

from __future__ import annotations

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "e4"))
sys.path.insert(0, os.path.join(HERE, "..", "..", "..", "runtimes", "python"))

import mundo as e4  # noqa: E402
from aletheia_runtime.__main__ import load_program  # noqa: E402
from aletheia_runtime.runtime import RtErr, Runtime  # noqa: E402
from aletheia_runtime.shape import from_arg  # noqa: E402
from aletheia_runtime.values import Cap, Key  # noqa: E402
from aletheia_runtime.world import HostFailed, HostTimeout  # noqa: E402

KEYED = ("kpay", "kq", "ko", "kwipe", "kpub")
# os compensadores do mundo "e2": só chegam ao host por `compensate`, e só eles
COMPENSATORS = ("krefund", "release")


def st(tool: str, x: str, k: int):
    if "tna" in x:
        return "not_applied"
    if "tex" in x or ("t2" in x and k == 1):
        return "unknown"
    return "done"


def done_value(tool: str, x: str):
    return None if tool in ("kwipe", "kpub") else "r" + x[:12]


def forma(args: list) -> list:
    """Os argumentos com a capacidade e a chave nas suas posições (terceira revisão da E2)."""
    return [("cap",) if isinstance(a, Cap) else ("key", a.n) if isinstance(a, Key) else e4.canon(a) for a in args]


class World(e4.World):
    def __init__(self, log: list):
        super().__init__(log)
        self.args_of = {}  # chave → argumentos visíveis da operação
        self.contacts = {}  # chave → tentativas de reconciliação já feitas
        self.em_reconciliacao = None  # a obrigação que o runtime reconcilia agora
        self.em_compensacao = False  # a chamada em curso chegou por `compensate`

    def compensate(self, tool: str, args: list):
        self.em_compensacao = True
        try:
            return self.call(tool, args)
        finally:
            self.em_compensacao = False

    def call(self, tool: str, args: list):
        if (tool in COMPENSATORS) != self.em_compensacao:
            raise AssertionError(f"`{tool}`: o papel da chamada (compensação ou operação) não é o que chegou ao host")
        key = next((a.n for a in args if isinstance(a, Key)), None)
        if key is None:
            return super().call(tool, args)
        vals = [a for a in args if not isinstance(a, (Cap, Key))]
        self.log.append(("call", tool, [e4.canon(a) for a in vals], key))
        x = e4.arg1(vals)
        if tool == "krefund":
            if key not in self.args_of or forma(args) != self.args_of[key][2]:
                raise AssertionError(f"o compensador de k{key} não recebe os argumentos da operação")
            if "rf" in x:
                raise HostFailed(f"krefund recusou {x}")
            return None, 0.0
        if key not in self.args_of:
            self.args_of[key] = (tool, vals, forma(args))
            if tool in KEYED and "to" in x:
                raise HostTimeout(1.0)
            if tool in ("kpay", "kq", "ko") and "zz" in x:
                raise HostFailed(f"{tool} recusou {x}")
            return (None if tool in ("kwipe", "kpub") else "p" + x[:12]), 0.0
        # reenvio com a mesma chave (provedor `idempotent`): a mesma operação, igual
        if (tool, forma(args)) != (self.args_of[key][0], self.args_of[key][2]):
            raise AssertionError(f"o reenvio de k{key} não repete a chamada original")
        n = self.contacts.get(key, 0) + 1
        self.contacts[key] = n
        s = st(tool, x, n)
        if s == "not_applied":
            raise HostFailed(f"{tool} não aplicou {x}")
        if s == "unknown":
            raise HostTimeout(1.0)
        return done_value(tool, x), 0.0

    def status(self, tool: str, key: int):
        # o runtime Python consulta só pela chave; os argumentos do traço são os da obrigação que ele
        # está reconciliando (`em_reconciliacao`), não a memória do host (segunda revisão, R2-M1)
        p = self.em_reconciliacao
        if p is None or p.key != key or p.tool != tool:
            raise AssertionError(f"consulta de {tool} k{key} fora da reconciliação de {p and (p.tool, p.key)}")
        vals = [a for a in p.args if not isinstance(a, (Cap, Key))]
        self.log.append(("query", tool, [e4.canon(a) for a in vals], key))
        n = self.contacts.get(key, 0) + 1
        self.contacts[key] = n
        x = e4.arg1(vals)
        s = st(tool, x, n)
        if s == "done":
            return ("done", done_value(tool, x)), 0.0
        return (s, None), 0.0


TENTATIVA = ("timeout_unknown", "reconcile", "reconcile_exhausted")


def journal_em_ordem(entries: list) -> str | None:
    """A transferência de `kN` vem imediatamente depois de uma tentativa dessa chave
    (`timeout_unknown`, `reconcile`, `reconcile_exhausted`), e nenhuma tentativa nem outra
    transferência dessa chave vem depois dela (segunda revisão da E2, BAIXA 3)."""
    def tentativa(x, k):
        return x["kind"] in TENTATIVA and x["detail"].get("key") == k

    for i, e in enumerate(entries):
        if e["kind"] != "transfer":
            continue
        k = e["detail"]["key"]
        if i == 0 or not tentativa(entries[i - 1], k):
            antes = entries[i - 1]["kind"] if i else None
            return f"transferência de {k} não vem logo depois de uma tentativa dela (antes: {antes})"
        for x in entries[i + 1:]:
            if tentativa(x, k) or (x["kind"] == "transfer" and x["detail"].get("key") == k):
                return f"{x['kind']} de {k} depois da transferência"
    return None


def main(argv: list) -> int:
    path, rest = argv[0], argv[1:]
    salt, raw = "", []
    i = 0
    while i < len(rest):
        if rest[i] == "--salt":
            salt = rest[i + 1]
        elif rest[i] == "--arg-json":
            raw.append(json.loads(rest[i + 1]))
        i += 2
    prog = load_program(path)
    params = prog.agents["A"]["handlers"]["go"][1]
    args = [from_arg(shape, j) if shape is not None else j for (_, shape, _), j in zip(params, raw)]
    log: list = []
    world = World(log)
    rt = Runtime(prog, world, e4.Model(salt, log))
    transfer = rt.transfer

    def transfer_registrada(p):
        transfer(p)
        vals = [a for a in p.args if not isinstance(a, (Cap, Key))]
        log.append(("transfer", p.tool, [e4.canon(a) for a in vals], p.key))

    rt.transfer = transfer_registrada
    reconcile = rt.reconcile

    def reconcile_registrada(p, *a, **kw):
        world.em_reconciliacao = p
        try:
            return reconcile(p, *a, **kw)
        finally:
            world.em_reconciliacao = None

    rt.reconcile = reconcile_registrada
    try:
        v = rt.run("A", "go", args)
        ends = [e for e in rt.journal.entries if e["kind"] == "end"]
        aborted = bool(ends and ends[-1]["detail"].get("aborted_by_handler"))
        res = {"r": "abort" if aborted else "ok", "v": e4.canon(v)}
    except RtErr as e:
        res = {"r": "fail", "code": e.code}
    erro = journal_em_ordem(rt.journal.entries)
    feitas = [(f"k{ev[3]}", ev[1]) for ev in log if ev[0] == "transfer"]
    no_journal = [(e["detail"]["key"], e["detail"].get("tool")) for e in rt.journal.entries if e["kind"] == "transfer"]
    if not erro and feitas != no_journal:
        erro = f"transferências executadas {feitas} e no journal {no_journal}"
    if erro:
        print(json.dumps({"error": erro}))
        return 3
    decs = [e for e in rt.journal.entries if e["kind"] in ("endorse", "refine_exhausted")]
    trace, k = [], 0
    for ev in log:
        if ev[0] in ("call", "query", "transfer"):
            trace.append({ev[0]: ev[1], "args": ev[2]})
        elif ev[2].startswith("s"):
            continue  # `sample`: sem decisão de endosso
        elif ev[1] == "err":
            trace.append({"dec": "err"})
        else:
            if k >= len(decs):
                print(json.dumps({"error": "tentativa do provedor sem decisão no journal"}))
                return 3
            d = decs[k]
            k += 1
            if d["kind"] == "endorse":
                trace.append({"dec": "acc", "value": d["detail"]["value"]})
            else:
                trace.append({"dec": "exh"})
    if k != len(decs):
        print(json.dumps({"error": "decisão no journal sem tentativa do provedor"}))
        return 3
    print(json.dumps({"trace": trace, "result": res}, ensure_ascii=False, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

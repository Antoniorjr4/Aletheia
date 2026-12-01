"""Ciclo 2, endurecimento das chaves: por onde o compensador chega ao host no runtime Python.

    python3 papel.py programa.py --world w.json --models m.json --arg-json J [--at ponto:n]

Executa o programa emitido num `SimWorld` que registra o papel de cada chamada (`call` ou
`compensate`). Com `--at`, a execução cai nesse ponto da `n`-ésima operação com chave e um
runtime novo recupera a partir do WAL (como `python -m aletheia_runtime crash`). Imprime
`{"roles": [[papel, ferramenta], …], "compensators": […]}`.
"""

import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "runtimes", "python"))

from aletheia_runtime.__main__ import load_program  # noqa: E402
from aletheia_runtime.canon import loads  # noqa: E402
from aletheia_runtime.providers import Masked, Scripted  # noqa: E402
from aletheia_runtime.runtime import RtErr, Runtime  # noqa: E402
from aletheia_runtime.shape import from_arg  # noqa: E402
from aletheia_runtime.wal import Crash, Wal  # noqa: E402
from aletheia_runtime.world import SimWorld  # noqa: E402


class Papeis(SimWorld):
    def __init__(self, spec):
        super().__init__(spec)
        self.roles = []

    def call(self, tool, args):
        self.roles.append(["call", tool])
        return SimWorld.call(self, tool, args)

    def compensate(self, tool, args):
        self.roles.append(["compensate", tool])
        return SimWorld.call(self, tool, args)


def main(argv):
    path, rest = argv[0], argv[1:]
    opts = {rest[i].lstrip("-"): rest[i + 1] for i in range(0, len(rest), 2)}
    prog = load_program(path)
    world = Papeis(json.load(open(opts["world"], encoding="utf-8")))
    models = loads(open(opts["models"], encoding="utf-8").read())
    agent = next(iter(prog.agents))
    event = next(iter(prog.agents[agent]["handlers"]))
    params = prog.agents[agent]["handlers"][event][1]
    args = [from_arg(shape, j) if shape is not None else j for (_, shape, _), j in zip(params, [json.loads(opts["arg-json"])])]
    rt = Runtime(prog, world, Masked(Scripted(models)))
    rt.wal = Wal()
    crashed = False
    if "at" in opts:
        point, nth = opts["at"].split(":")
        rt.wal.crash = (point, int(nth))
    try:
        rt.run(agent, event, args)
    except Crash:
        crashed = True
    except RtErr:
        pass
    if "at" in opts:
        if not crashed:
            print(json.dumps({"error": "o programa terminou antes da queda"}))
            return 4
        rt2 = Runtime(prog, world, Masked(Scripted(models)))
        rt2.wal = Wal()
        rt2.wal.log, _ = Wal.read(rt.wal.to_jsonl().encode("utf-8"))
        rt2.recover(3)
    comps = sorted({t["compensator"] for t in prog.tools.values() if t.get("compensator")})
    print(json.dumps({"roles": world.roles, "compensators": comps}))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

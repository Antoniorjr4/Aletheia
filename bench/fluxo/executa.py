#!/usr/bin/env python3
"""R1–R4 e R6 nos dois runtimes (28/11/2026): cada programa desta pasta que o compilador aceita roda
no ARX (`--host tcp`) e no Python, com o host de bench/ferramentas/executa.py.

    ATHC=/tmp/athc-f281a63 python3 bench/fluxo/executa.py --out bench/fluxo/resultado_antes.json
    python3 bench/fluxo/executa.py --out bench/fluxo/resultado_depois.json
"""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "ferramentas"))
import executa as X  # noqa: E402

X.HERE = HERE
X.ARGS = ["alice", "sim", "x"]  # req (Trusted), web (Untrusted), sec (Secret): os valores que disparam os ramos
X.WEB = {}
X.ECHO |= {"echop", "echoi", "echoe"}
_answer = X.answer


def answer(tool, args):
    if tool == "get":
        return "alice"
    if tool == "lst":
        return ["alice"]
    return _answer(tool, args)


X.answer = answer
if __name__ == "__main__":
    X.main()

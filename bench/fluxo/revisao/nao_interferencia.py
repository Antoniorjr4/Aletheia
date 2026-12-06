#!/usr/bin/env python3
"""Conferência de não-interferência nas fugas conhecidas, nos dois runtimes (28/11/2026).

Para cada programa de `fugas_conhecidas.json`, roda o ARX (`--host tcp`) e o Python com entradas que
diferem SÓ no dado da garantia em questão (`web`, Untrusted, para E0412 e D15; `sec`, Secret, para
E0440), com `req` fixo. O observável é o que a garantia protege:

* D15: a sequência de chamadas a ferramentas irrevogáveis (`wipe`, `wipe1`, `pay`);
* E0412: as chamadas a ferramentas com parâmetro `^ Endorsed` (`pay`, `pay2`, `pay3`, `okE`), com
  os argumentos;
* E0440: as chamadas a ferramentas com parâmetro `^ Public` (`pub`, `pub2`, `pubok`), com os argumentos.

Se o observável muda quando só o dado protegido muda, a violação está **reproduzida em execução**.
Se não muda nas entradas tentadas, o caso fica como **identificado por análise**. O host é o de
bench/ferramentas/executa.py, com estado (`put` grava, `get` lê) e `chk` falhando (R0630, pelo
`requires`) quando o argumento não está em `payees`. Não altera runtime nenhum: é instrumentação de
teste.

    python3 bench/fluxo/revisao/nao_interferencia.py --out bench/fluxo/revisao/nao_interferencia.json
"""
import argparse
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "ferramentas"))
import executa as X  # noqa: E402

SINKS = {
    "D15": {"wipe", "wipe1", "pay"},
    "E0412": {"pay", "pay2", "pay3", "okE"},
    "E0440": {"pub", "pub2", "pubok"},
}
WEB = ["sim", "alice", "zzz", "x", "s", "z", "12"]
SEC = ["x", "s", "z", "alice", "zzz", "sim"]
REQ = ["alice", "x"]  # o dado confiável fica fixo dentro de cada família de entradas
STATE = {}
_answer = X.answer


def answer(tool, args):
    if tool == "put":
        STATE["v"] = args[0] if args else None
        return None
    if tool == "get":
        return STATE.get("v", "alice")
    if tool in ("pubok", "okE", "ok"):
        return True
    if tool == "lst":
        return ["alice"]
    return _answer(tool, args)


X.answer = answer
X.ECHO |= {"echop", "echoi", "echoe"}


def garantia(g):
    if g.startswith("E0440"):
        return "E0440"
    if g.startswith("D15"):
        return "D15"
    return "E0412"


def observe(prog, g, req, web, sec):
    X.ARGS, X.WEB = [req, web, sec], {}
    src = prog.read_text()
    X.PLAN = True if "-> Bool {" in src else PLAN
    out = []
    for run in (X.run_arx, X.run_py):
        STATE.clear()
        r = run(prog)
        out.append([(c["tool"], c["args"]) for c in r["recebido"] if c["tool"] in SINKS[g]])
    return out


PLAN = X.PLAN


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    # `--dir bench/fluxo`: as reproduções de R1–R4/R6 (rodar com ATHC=/tmp/athc-c804c21, que as
    # aceitava); a garantia vem do código com que o compilador atual as recusa
    ap.add_argument("--dir")
    a = ap.parse_args()
    if a.dir:
        base = Path(a.dir)
        v = json.loads((base / "vereditos.json").read_text())
        fugas = {}
        for k, e in v.items():
            if e["antes"] or not e["depois"]:
                continue
            g = "E0440" if "E0440" in e["depois"] else ("E0412" if "E0412" in e["depois"] else e["depois"][0])
            fugas[k] = {"garantia": g, "classe": "reprodução de " + k[:2].upper()}
    else:
        base = HERE
        fugas = json.loads((HERE / "fugas_conhecidas.json").read_text())
    res = {}
    for name, info in sorted(fugas.items()):
        g = garantia(info["garantia"])
        if g == "E0412":
            SINKS["E0412"] = SINKS["E0412"] | SINKS["D15"]  # E0412 por parâmetro ou D15 (mesmo código)
        prog = base / name
        obs, reproduzida = [], False
        for req in REQ:
            variants = [(req, w, "alice") for w in WEB] if g != "E0440" else [(req, "alice", s) for s in SEC]
            fam = []
            for req_, web, sec in variants:
                arx, py = observe(prog, g, req_, web, sec)
                fam.append({"entrada": {"req": req_, "web": web, "sec": sec}, "arx": arx, "python": py,
                            "concordam": arx == py})
            reproduzida |= len({json.dumps(o["arx"]) for o in fam}) > 1
            obs += fam
        res[name] = {"garantia": g, "classe": info["classe"], "reproduzida": reproduzida,
                     "runtimes_concordam": all(o["concordam"] for o in obs), "observacoes": obs}
        print(f"{name:44} {g:6} {'REPRODUZIDA' if reproduzida else 'não reproduzida'} "
              f"{'ARX=Py' if res[name]['runtimes_concordam'] else 'DIVERGEM'}")
    Path(a.out).write_text(json.dumps(res, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()

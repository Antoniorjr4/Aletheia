#!/usr/bin/env python3
"""E7.2b: gera os casos do tripé diferencial da CEE-S.

    python3 bench/cee/casos.py            # regrava bench/cee/casos.json e lean/Aletheia/CeeCasos.lean
    python3 bench/cee/casos.py --confere  # só confere que os dois arquivos estão em dia

O veredito esperado de cada caso vem da referência independente (`referencia.py`). O mesmo
arquivo é conferido pelo Rust (`crates/ath-cee/tests/diferencial.rs`) e pelo modelo Lean
(`#guard` em `CeeCasos.lean`, que o `lake build --wfail` do CI avalia). Determinístico: semente
fixa, sem rede.
"""

from __future__ import annotations

import json
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import referencia as ref  # noqa: E402

RAIZ = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
JSON = os.path.join(RAIZ, "bench", "cee", "casos.json")
LEAN = os.path.join(RAIZ, "lean", "Aletheia", "CeeCasos.lean")
SEMENTE = 20261206
N = {"contido": 150, "julga": 250, "decide": 150}


def padrao(g: random.Random) -> str:
    segs = [g.choice("ab") for _ in range(g.randrange(3))]
    if not segs or g.random() < 0.5:
        return ".".join(segs + ["*"]) if segs else "*"
    return ".".join(segs)


def escopo(g: random.Random, mundo: bool) -> dict:
    e = {}
    for c in ("corpo.x", "consulta.y"):
        k = g.randrange(4)
        if k < 2:
            e[c] = "12"[k]
    if mundo and g.randrange(6) == 0:
        e["mundo.m"] = "1"
    return e


def atomo(g: random.Random, mundo: bool = True) -> dict:
    return {"modo": g.choice(["observe", "alter"]), "dominio": "d", "recurso": padrao(g), "escopo": escopo(g, mundo)}


def cobertura(g: random.Random, base: list) -> list:
    """Π gerado em parte a partir dos átomos dados: mesmo modo, recurso alargado por prefixo."""
    pi = []
    for _ in range(2 + g.randrange(3)):
        if base and g.random() < 0.8:
            a = g.choice(base)
            segs, _ = ref.le_padrao(a["recurso"])
            pre = list(segs[: g.randrange(len(segs) + 1)])
            pi.append({"modo": a["modo"], "dominio": "d", "recurso": ".".join(pre + ["*"]) if pre else "*",
                       "escopo": escopo(g, True)})
        else:
            pi.append(atomo(g))
    return pi


def instancia(g: random.Random, cam: list) -> list:
    return [g.choice(["r", "s"]) if s.startswith("{") else s for s in cam]


def req(g: random.Random) -> dict:
    r = {}
    for c in ("corpo.x", "consulta.y"):
        k = g.randrange(3)
        if k < 2:
            r[c] = "12"[k]
    return r


def caminho(g: random.Random, cat: bool) -> list:
    n = 1 + g.randrange(2)
    return [("{v}" if cat and g.random() < 0.3 else g.choice(["r", "s"])) for _ in range(n)]


def gera() -> list:
    g = random.Random(SEMENTE)
    casos = []
    for _ in range(N["contido"]):
        a, b = padrao(g), padrao(g)
        casos.append({"tipo": "contido", "a": a, "b": b, "esperado": ref.contido(ref.le_padrao(a), ref.le_padrao(b))})
    for _ in range(N["julga"]):
        k = [atomo(g) for _ in range(1 + g.randrange(2))]
        pi = cobertura(g, k)
        gamma = escopo(g, False)
        reqs = [req(g) for _ in range(3)]
        j = ref.julga(pi, gamma, k)
        esperado = None if j is None else {"rotulos": "".join(x[0] for x in j), "confere": [[ref.confere(r, x) for x in j] for r in reqs]}
        casos.append({"tipo": "julga", "k": k, "pi": pi, "gamma": gamma, "reqs": reqs, "esperado": esperado})
    for i in range(N["decide"]):
        ops = []
        for j in range(1 + g.randrange(3)):
            ef = [dict(atomo(g, False), escopo={}) if g.random() < 0.6 else atomo(g, False) for _ in range(1 + g.randrange(2))]
            cam = ([f"v{j}"] if g.random() < 0.7 else []) + caminho(g, True)
            ops.append({"id": f"o{j}", "metodo": g.choice(["GET", "POST"]), "caminho": cam, "efeitos": ef})
        pi = cobertura(g, [a for o in ops for a in o["efeitos"]])
        if g.random() < 0.7:
            o = g.choice(ops)
            met, q = o["metodo"], instancia(g, o["caminho"])
        else:
            met, q = g.choice(["GET", "POST"]), caminho(g, False)
        r = req(g)
        casos.append({"tipo": "decide", "ops": ops, "pi": pi, "metodo": met, "caminho": q, "req": r,
                      "esperado": ref.decide(ops, pi, met, q, r)})
    return casos


# ------------------------------------------------------------------ Lean

def lstr(s: str) -> str:
    return json.dumps(s, ensure_ascii=False)


def lpad(s: str) -> str:
    segs, cur = ref.le_padrao(s)
    return "⟨[" + ", ".join(lstr(x) for x in segs) + "], " + ("true" if cur else "false") + "⟩"


def lcampo(c: str) -> str:
    return "⟨" + lstr(c) + ", " + ("true" if ref.avaliavel(c) else "false") + "⟩"


def lesc(e: dict) -> str:
    return "[" + ", ".join(f"({lcampo(c)}, {lstr(v)})" for c, v in sorted(e.items())) + "]"


def latomo(a: dict) -> str:
    modo = ".observa" if a["modo"] == "observe" else ".altera"
    return f"⟨{modo}, {lstr(a['dominio'])}, {lpad(a['recurso'])}, {lesc(a['escopo'])}⟩"


def llista(xs, f) -> str:
    return "[" + ", ".join(f(x) for x in xs) + "]"


def lseg(s: str) -> str:
    return ".var" if s.startswith("{") else f".lit {lstr(s)}"


def lop(o: dict) -> str:
    return f"⟨{lstr(o['id'])}, \"d\", {lstr(o['metodo'])}, {llista(o['caminho'], lseg)}, {llista(o['efeitos'], latomo)}⟩"


def lean(casos: list) -> str:
    out = [
        "import Aletheia.Cee",
        "",
        "/-!",
        "# E7.2b — casos do tripé diferencial (gerado por `bench/cee/casos.py`; não editar)",
        "",
        "Cada `#guard` confere o modelo `Aletheia.Cee` contra o veredito da referência independente",
        "em Python. O mesmo arquivo de casos (`bench/cee/casos.json`) é conferido pelo Rust.",
        "-/",
        "",
        "namespace Aletheia.Cee.Casos",
        "open Aletheia.Cee",
        "",
    ]
    for i, c in enumerate(casos):
        if c["tipo"] == "contido":
            out.append(f"#guard Padrao.contido {lpad(c['a'])} {lpad(c['b'])} == {'true' if c['esperado'] else 'false'}  -- {i}")
        elif c["tipo"] == "julga":
            k, pi, g = llista(c["k"], latomo), llista(c["pi"], latomo), lesc(c["gamma"])
            e = c["esperado"]
            if e is None:
                out.append(f"#guard (julga {pi} {g} {k}).isNone  -- {i}")
            else:
                rot = "[" + ", ".join(f"'{x}'" for x in e["rotulos"]) + "]"
                out.append(f"#guard rotulos {pi} {g} {k} == some {rot}  -- {i}")
                for r, conf in zip(c["reqs"], e["confere"]):
                    exp = "[" + ", ".join("true" if x else "false" for x in conf) + "]"
                    out.append(f"#guard ((julga {pi} {g} {k}).map fun l => l.map (confere (reqDe {lesc(r)}))) == some {exp}  -- {i}")
        else:
            esp = "none" if c["esperado"] is None else f"some {lstr(c['esperado'])}"
            q = llista(c["caminho"], lstr)
            out.append(
                f"#guard decideReq {llista(c['ops'], lop)} {llista(c['pi'], latomo)} \"d\" {lstr(c['metodo'])} {q} "
                f"(reqDe {lesc(c['req'])}) == {esp}  -- {i}"
            )
    out += ["", "end Aletheia.Cee.Casos", ""]
    return "\n".join(out)


def main() -> int:
    casos = gera()
    j = "[\n" + ",\n".join(json.dumps(c, ensure_ascii=False, sort_keys=True) for c in casos) + "\n]\n"
    l = lean(casos)
    if "--confere" in sys.argv:
        ok = True
        for p, t in ((JSON, j), (LEAN, l)):
            with open(p, encoding="utf-8") as f:
                if f.read() != t:
                    print(f"{p} desatualizado: rode bench/cee/casos.py", file=sys.stderr)
                    ok = False
        return 0 if ok else 1
    with open(JSON, "w", encoding="utf-8") as f:
        f.write(j)
    with open(LEAN, "w", encoding="utf-8") as f:
        f.write(l)
    tipos = {t: sum(c["tipo"] == t for c in casos) for t in N}
    recusas = sum(c["tipo"] == "julga" and c["esperado"] is None for c in casos)
    perm = sum(c["tipo"] == "decide" and c["esperado"] is not None for c in casos)
    print(f"{len(casos)} casos {tipos}; juízos recusados {recusas}; decisões permitidas {perm}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())

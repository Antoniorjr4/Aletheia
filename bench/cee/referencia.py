#!/usr/bin/env python3
"""E7.2b: referência independente da CEE-S, escrita a partir do desenho v2 (não do Rust).

Implementa, só com a biblioteca padrão:

* padrões `p`, `p.*`, `*` e a contenção pelas três regras; a denotação por prefixo de segmentos;
* escopos (conjunções de `campo = valor`; `mundo.*` não avaliável);
* o juízo residual por átomo (descarregada `D`, resíduo `Q`, recusa) e a conferência na requisição;
* a resolução única de operação e o decisor de requisições.

Serve de terceiro lado no tripé diferencial (modelo Lean × esta referência × `crates/ath-cee`).
"""

from __future__ import annotations

from typing import Dict, List, Optional, Tuple

Escopo = Dict[str, str]


def le_padrao(s: str) -> Tuple[Tuple[str, ...], bool]:
    if s == "*":
        return ((), True)
    curinga = s.endswith(".*")
    corpo = s[:-2] if curinga else s
    segs = tuple(corpo.split("."))
    if any(not x for x in segs):
        raise ValueError(f"padrão inválido {s!r}")
    return (segs, curinga)


def casa(rho, q) -> bool:
    segs, cur = rho
    q = tuple(q)
    return q[: len(segs)] == segs if cur else q == segs


def contido(a, b) -> bool:
    (p, ca), (p2, cb) = a, b
    if cb:
        return p[: len(p2)] == p2
    if ca:
        return False
    return p == p2


def avaliavel(campo: str) -> bool:
    return not campo.startswith("mundo.")


def satisfaz(r: Escopo, phi: Escopo) -> bool:
    return all(avaliavel(c) and r.get(c) == v for c, v in phi.items())


def contradiz(a: Escopo, b: Escopo) -> bool:
    return any(c in b and b[c] != v for c, v in a.items())


def implica(phi: Escopo, phi2: Escopo) -> bool:
    return all(phi.get(c) == v for c, v in phi2.items())


def julga_atomo(pi: List[dict], gamma: Escopo, a: dict):
    """`None` (recusa), `("D", Γ)` ou `("Q", Γ, [φ…])`."""
    if contradiz(a["escopo"], gamma):
        return None
    g = dict(a["escopo"])
    g.update(gamma)
    if not all(avaliavel(c) for c in g):
        return None
    ra = le_padrao(a["recurso"])
    cand = [
        b for b in pi
        if b["modo"] == a["modo"] and b["dominio"] == a["dominio"]
        and contido(ra, le_padrao(b["recurso"])) and not contradiz(b["escopo"], g)
    ]
    if not cand:
        return None
    if any(implica(g, b["escopo"]) for b in cand):
        return ("D", g)
    phi = []
    for b in cand:
        resto = {c: v for c, v in b["escopo"].items() if c not in g}
        if all(avaliavel(c) for c in resto):
            phi.append(resto)
    if not phi:
        return None
    return ("Q", g, phi)


def julga(pi, gamma, k) -> Optional[list]:
    out = []
    for a in k:
        j = julga_atomo(pi, gamma, a)
        if j is None:
            return None
        out.append(j)
    return out


def confere(r: Escopo, j) -> bool:
    if not satisfaz(r, j[1]):
        return False
    return True if j[0] == "D" else any(satisfaz(r, p) for p in j[2])


def casa_caminho(cam: List[str], q: List[str]) -> bool:
    if len(cam) != len(q):
        return False
    return all(s.startswith("{") or s == t for s, t in zip(cam, q))


def resolve(ops: List[dict], metodo: str, q: List[str]) -> Optional[dict]:
    c = [o for o in ops if o["metodo"] == metodo and casa_caminho(o["caminho"], q)]
    return c[0] if len(c) == 1 else None


def decide(ops, pi, metodo, q, r: Escopo) -> Optional[str]:
    o = resolve(ops, metodo, q)
    if o is None:
        return None
    for a in o["efeitos"]:
        if not satisfaz(r, a["escopo"]):
            return None
        ra = le_padrao(a["recurso"])
        if not any(
            b["modo"] == a["modo"] and b["dominio"] == a["dominio"]
            and contido(ra, le_padrao(b["recurso"])) and satisfaz(r, b["escopo"])
            for b in pi
        ):
            return None
    return o["id"]

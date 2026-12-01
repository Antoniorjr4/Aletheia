#!/usr/bin/env python3
"""Λgent-01, A2: as raízes do Codex dos programas existentes não mudam.

A A2 estendeu a sintaxe do `bind` com opções que só entram na forma canônica quando declaradas.
`codex_raizes_a1.json` guarda a raiz de cada programa `.ath` do repositório como o `athc` da
`main` em f088ce5 (antes da A2) a calculava. Este script recalcula com o `athc` dado e exige a
mesma raiz em todo programa registrado.

    python3 bench/agent01/confere_codex.py --athc target/release/athc            # confere
    python3 bench/agent01/confere_codex.py --athc <athc de f088ce5> --grava      # (uma vez)

(A raiz de `examples/agent01/cobranca.ath` no arquivo é a do programa da A1, `#075e5cf9e85b`,
posta à mão: o `athc` de f088ce5 não compila o programa de agora. `agent01_legado.rs` confere que
o programa sem as opções novas ainda tem essa raiz.)

Um programa registrado que some é erro. Programas novos, ou alterados de propósito, ficam em
`ALTERADOS`, com o motivo, e não são conferidos.
"""
import json, os, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ARQ = os.path.join(ROOT, "bench", "agent01", "codex_raizes_a1.json")
# programa → por que a raiz mudou depois de f088ce5
ALTERADOS = {
    "examples/agent01/cobranca.ath": "A2: o `bind` passou a declarar o contrato do provedor (body, send, expect, replay, window)",
}


def programas():
    out = []
    for d, dirs, files in os.walk(ROOT):
        dirs[:] = sorted(x for x in dirs if x not in ("target", ".git", ".lake", "node_modules", ".codex"))
        out += [os.path.relpath(os.path.join(d, f), ROOT) for f in sorted(files) if f.endswith(".ath")]
    return sorted(out)


def raiz(athc, prog, tmp):
    r = subprocess.run([athc, "hash", os.path.join(ROOT, prog), "--codex", tmp], capture_output=True, text=True,
                       env={**os.environ, "NO_COLOR": "1"})
    for l in r.stdout.splitlines():
        w = l.split()
        if w[:1] == ["raiz"]:
            return w[-1]
    return None  # o programa não compila: não há raiz


def main():
    athc = os.path.abspath(sys.argv[sys.argv.index("--athc") + 1])
    with tempfile.TemporaryDirectory() as tmp:
        agora = {p: raiz(athc, p, tmp) for p in programas()}
    if "--grava" in sys.argv:
        json.dump(agora, open(ARQ, "w", encoding="utf-8"), ensure_ascii=False, indent=0, sort_keys=True)
        print(f"{len(agora)} programas gravados ({sum(v is not None for v in agora.values())} com raiz)")
        return 0
    antes = json.load(open(ARQ, encoding="utf-8"))
    erros = []
    for p, r in sorted(antes.items()):
        if p in ALTERADOS:
            if agora.get(p) == r:
                erros.append(f"{p}: está em ALTERADOS e a raiz não mudou")
            continue
        if p not in agora:
            erros.append(f"{p}: o programa sumiu")
        elif agora[p] != r:
            erros.append(f"{p}: a raiz era {r} e agora é {agora[p]}")
    for e in erros:
        print(e)
    conf = len(antes) - len([p for p in antes if p in ALTERADOS])
    if not erros:
        print(f"ok: {conf} programas com a mesma raiz do Codex de antes da A2 ({sum(v is not None for v in antes.values())} têm raiz; os demais não compilam, antes e agora); alterados de propósito: {sorted(ALTERADOS)}")
    return 1 if erros else 0


if __name__ == "__main__":
    sys.exit(main())

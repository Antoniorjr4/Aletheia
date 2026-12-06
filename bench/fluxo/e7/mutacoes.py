#!/usr/bin/env python3
"""E7.1: os testes da correspondência semântica das políticas detectam as falhas da classe?

Cada mutação reintroduz, num runtime (ARX, Python), no emissor ou no oráculo de referência do Lean
(`lean/Aletheia/Flow/Run.lean`, `pol`), uma forma de descartar, substituir ou reordenar argumentos
de política, de confundir os caminhos direta × `refine` × `keeping`, ou de deixar a aridade errada
sem registro. Para cada uma, roda os testes indicados; a mutação é detectada se algum falha.
Restaura o arquivo (e recompila o `ath-flow`) depois de cada mutação, inclusive com SIGTERM.

    python3 bench/fluxo/e7/mutacoes.py --out bench/fluxo/e7/mutacoes.json

Requer `lake` no PATH e o `ath-flow` construído. Nada aqui chama modelo, rede ou API paga.
"""

import argparse
import json
import os
import signal
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

ARX = "crates/arx/src/lib.rs"
PY = "runtimes/python/aletheia_runtime/runtime.py"
EMIT = "crates/ath-emit/src/lib.rs"
RUN = "lean/Aletheia/Flow/Run.lean"

TRIPE = "ciclo2_e4:e7_politicas_de_n_argumentos_no_tripe"
MISTOS = "e7_aridade:e7_tipos_mistos_arx_python_e_referencia"
SEP = "e7_aridade:e7_direta_refine_e_keeping_separadas"
R0110 = "e7_aridade:e7_r0110_aridade_errada_e_erro_registrado"
A3 = "agent01_conciliacao:achado_politica_de_varios_parametros_chamada_diretamente"
KEEP = "ciclo1_keeping:"
TODOS = [TRIPE, MISTOS, SEP, R0110, A3, KEEP]

# (descrição, arquivo, [(trecho, substituto), …], testes)
MUTACOES = [
    ("ARX: o comportamento anterior à E7.1 (só os dois primeiros parâmetros ligados, sem R0110)", ARX,
     [("        if p.params.is_empty() || args.len() != p.params.len() {", "        if false {"),
      ("map(|prm| prm.name.name.clone()).zip(args).collect()", "map(|prm| prm.name.name.clone()).zip(args).take(2).collect()")],
     TODOS),
    ("ARX: descarta o último argumento da chamada direta (liga ao vazio)", ARX,
     [("            return Ok(Value::Bool(self.apply_policy(p, vals)?));",
       "            if vals.len() > 1 {\n                *vals.last_mut().unwrap() = Value::Text(String::new());\n            }\n            return Ok(Value::Bool(self.apply_policy(p, vals)?));")],
     TODOS),
    ("ARX: substitui o último argumento da chamada direta pelo primeiro", ARX,
     [("            return Ok(Value::Bool(self.apply_policy(p, vals)?));",
       "            if vals.len() > 1 {\n                let f = vals[0].clone();\n                *vals.last_mut().unwrap() = f;\n            }\n            return Ok(Value::Bool(self.apply_policy(p, vals)?));")],
     TODOS),
    ("ARX: inverte a ordem dos argumentos da chamada direta", ARX,
     [("            return Ok(Value::Bool(self.apply_policy(p, vals)?));",
       "            vals.reverse();\n            return Ok(Value::Bool(self.apply_policy(p, vals)?));")],
     TODOS),
    ("ARX: avalia os argumentos da chamada direta da direita para a esquerda", ARX,
     [("            for a in args {\n                vals.push(self.eval(a)?);\n            }\n            return Ok(Value::Bool(self.apply_policy(p, vals)?));",
       "            for a in args.iter().rev() {\n                vals.push(self.eval(a)?);\n            }\n            vals.reverse();\n            return Ok(Value::Bool(self.apply_policy(p, vals)?));")],
     TODOS),
    ("ARX: keeping com a lista dos aceitos na primeira posição", ARX,
     [("vec![x, Value::List(kept.to_vec())]", "vec![Value::List(kept.to_vec()), x]")],
     TODOS),
    ("ARX: keeping decide a forma pela aridade 2 da chamada, não pelo uso (sempre passa a lista)", ARX,
     [("let args = if q.params.len() == 2 { vec![x, Value::List(kept.to_vec())] } else { vec![x] };",
       "let args = vec![x, Value::List(kept.to_vec())];")],
     TODOS),
    ("Python: o comportamento anterior à E7.1 (len(args) == 2 com estado, senão só o primeiro)", PY,
     [("        return self._apply_policy(fn, list(args))\n",
       "        if len(args) == 2:\n            return fn(self, args[0], args[1])\n        return fn(self, args[0] if args else None)\n")],
     TODOS),
    ("Python: inverte a ordem dos argumentos da chamada direta", PY,
     [("        return self._apply_policy(fn, list(args))\n", "        return self._apply_policy(fn, list(reversed(args)))\n")],
     TODOS),
    ("Python: substitui o último argumento da chamada direta pelo primeiro", PY,
     [("        return self._apply_policy(fn, list(args))\n",
       "        return self._apply_policy(fn, list(args[:-1]) + [args[0]] if len(args) > 1 else list(args))\n")],
     TODOS),
    ("Python: sem a conferência de aridade (TypeError em vez de R0110)", PY,
     [("        if n == 0 or len(args) != n:\n", "        if False:\n")],
     TODOS),
    ("Python: keeping com a lista dos aceitos na primeira posição", PY,
     [("[x, list(kept)] if stateful else [x]", "[list(kept), x] if stateful else [x]")],
     TODOS),
    ("emissor: os argumentos da chamada de política em ordem inversa", EMIT,
     [("format!(\"R.call_policy(policy_{}, [{}])\", ident(&callee.name), a.join(\", \"))",
       "format!(\"R.call_policy(policy_{}, [{}])\", ident(&callee.name), a.iter().rev().cloned().collect::<Vec<_>>().join(\", \"))")],
     TODOS),
    ("oráculo do Lean: `Qk` ignora a ordem dos argumentos (o avaliador de referência não distinguiria)", RUN,
     [("(xs.mapM str?).map fun ss => .bool (contains (\"/\".intercalate ss) \"a/o\")",
       "(xs.mapM str?).map fun ss => .bool (contains (\"/\".intercalate ss.reverse) \"a/o\")")],
     [TRIPE]),
    ("oráculo do Lean: `Qk` descarta o 4º argumento em aridade ≥ 7 (mutação da revisão independente)", RUN,
     [("(xs.mapM str?).map fun ss => .bool (contains (\"/\".intercalate ss) \"a/o\")",
       "(xs.mapM str?).map fun ss => .bool (contains (\"/\".intercalate (if k ≥ 7 then ss.set 3 \"\" else ss)) \"a/o\")")],
     [TRIPE]),
    ("ARX: descarta o argumento do meio da chamada direta (liga ao vazio)", ARX,
     [("            return Ok(Value::Bool(self.apply_policy(p, vals)?));",
       "            if vals.len() > 2 {\n                let m = vals.len() / 2;\n                vals[m] = Value::Text(String::new());\n            }\n            return Ok(Value::Bool(self.apply_policy(p, vals)?));")],
     [TRIPE]),
    ("Python: troca o 2º e o 3º argumentos da chamada direta", PY,
     [("        return self._apply_policy(fn, list(args))\n",
       "        return self._apply_policy(fn, [args[0], args[2], args[1]] + list(args[3:]) if len(args) > 2 else list(args))\n")],
     [TRIPE]),
    ("oráculo do Lean: `Wk` sem a rotação (política que chama política)", RUN,
     [("    | v :: rest => if vs.length == k then polQ k (rest ++ [v]) else none",
       "    | v :: rest => if vs.length == k then polQ k (v :: rest) else none")],
     [TRIPE]),
    ("oráculo do Lean: contrato `requires` sempre aceito", RUN,
     [("&& reqPol t vs", "&& true")],
     [TRIPE]),
]


def sh(cmd, cwd=ROOT):
    return subprocess.run(cmd, cwd=cwd, shell=True, capture_output=True, text=True)


def run_test(spec: str):
    file, name = spec.split(":")
    t = sh(f"cargo test -q -p athc --test {file} {name} 2>&1")
    first = next((l.strip() for l in t.stdout.splitlines() if "panicked" in l or "assertion" in l), "")
    return t.returncode != 0, first


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--so", default="", help="só as mutações cujo nome contém este texto")
    a = ap.parse_args()
    signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))
    out = []
    for name, rel, edits, tests in MUTACOES:
        if a.so not in name:
            continue
        path = os.path.join(ROOT, rel)
        src = open(path, encoding="utf-8").read()
        mutated = src
        for old, new in edits:
            assert mutated.count(old) == 1, (rel, old)
            mutated = mutated.replace(old, new)
        try:
            open(path, "w", encoding="utf-8").write(mutated)
            if rel.startswith("lean/"):
                b = sh("lake build ath-flow", cwd=os.path.join(ROOT, "lean"))
                assert b.returncode == 0, b.stdout + b.stderr
            else:
                b = sh("cargo build -q -p athc 2>&1")
                assert b.returncode == 0, b.stdout
            falhas = {}
            for spec in tests:
                failed, why = run_test(spec)
                if failed:
                    falhas[spec] = why[:300]
            caught = bool(falhas)
            out.append({"mutacao": name, "arquivo": rel, "testes": tests, "detectada": caught, "falharam": falhas})
            print(("✓ detectada  " if caught else "✗ NÃO detectada  ") + name + "  ·  " + ", ".join(falhas))
        finally:
            open(path, "w", encoding="utf-8").write(src)
            if rel.startswith("lean/"):
                b = sh("lake build ath-flow", cwd=os.path.join(ROOT, "lean"))
                assert b.returncode == 0, b.stdout + b.stderr
    json.dump(out, open(a.out, "w", encoding="utf-8"), ensure_ascii=False, indent=2)
    open(a.out, "a").write("\n")
    return 0 if all(m["detectada"] for m in out) else 1


if __name__ == "__main__":
    raise SystemExit(main())

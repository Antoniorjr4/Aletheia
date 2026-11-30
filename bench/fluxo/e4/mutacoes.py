#!/usr/bin/env python3
"""Ciclo 2, E4: os casos hostis detectam cada divergência corrigida?

Para cada mutação, desfaz uma correção do modelo (`lean/Aletheia/Flow/Core.lean`) ou do ARX,
recompila o `ath-flow` (ou o ARX) e roda `e4_casos_hostis_por_divergencia`. A mutação precisa ser
detectada **pelo caso que a expõe**: o teste tem de falhar, e a primeira falha tem de citar esse
caso. Restaura o arquivo (e recompila o `ath-flow`) depois de cada mutação, com sucesso ou não,
inclusive se o processo receber SIGTERM.

    python3 bench/fluxo/e4/mutacoes.py --out bench/fluxo/e4/mutacoes.json

Requer `lake` no PATH. Nada aqui chama modelo, rede ou API paga.
"""

import argparse
import json
import os
import re
import signal
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

H = "e4_casos_hostis_por_divergencia"

# (descrição, arquivo, [(trecho, substituto), …], caso que tem de falhar, teste)
MUTACOES = [
    ("ack: a operação recusada depois de aplicada não é registrada (o modelo da E3)",
     "lean/Aletheia/Flow/Core.lean",
     # E2: o mesmo texto aparece na chamada com chave (`kcall`); a quebra de linha antes do `if`
     # escolhe a chamada comum, que é o que os casos da E4 exercitam
     [("\n            if o.ack t vs then ⟨.norm v, [.call t vs], reg⟩ else ⟨.fail (o.msg t vs), [.call t vs], reg⟩",
       "\n            if o.ack t vs then ⟨.norm v, [.call t vs], reg⟩ else ⟨.fail (o.msg t vs), [.call t vs], []⟩")],
     "ack_", H),
    ("ack: o runtime sempre aceita a resposta (sem R0701/R0640 no modelo)",
     "lean/Aletheia/Flow/Core.lean", [("\n            if o.ack t vs then", "\n            if true then")], "ack_", H),
    ("await: `awaitL` sem a avaliação obrigatória (o modelo da E3)",
     "lean/Aletheia/Flow/Core.lean", [("(o.polls s + 1)", "(o.polls s)")], "await_", H),
    ("await: um número de sondagens para todos os sítios (o oráculo de teste da E3)",
     "lean/Aletheia/Flow/Run.lean",
     [("  polls := fun s => match sites.lookup s with",
       "  polls := fun _ => let s := (sites.head?.map (·.1)).getD \"\"\n    match sites.lookup s with")],
     "await_10_depois_30", H),
    ("sum: soma em Int, sem volta (o modelo da E3)",
     "lean/Aletheia/Flow/Core.lean",
     [("quantL ev ρ q x b vs (wrap64 (acc + n))", "quantL ev ρ q x b vs (acc + n)")], "soma_com_volta", H),
    ("ARX: `-i64::MIN` sem volta",
     "crates/arx/src/lib.rs", [("Ok(Value::Int(n.wrapping_neg()))", "Ok(Value::Int(-n))")], "neg_com_volta", H),
    ("ARX: `i64::MIN / -1` sem volta",
     "crates/arx/src/lib.rs", [("Value::Int(a.wrapping_div(b))", "Value::Int(a / b)")], "div_com_volta", H),
    ("Python: `i64::MIN / -1` sem volta",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("return wrap_i64(q if (a >= 0) == (b >= 0) else -q)", "return q if (a >= 0) == (b >= 0) else -q")],
     "div_com_volta", H),
    ("ARX: prazo do `await` no relógio absoluto em f64 (antes da revisão A1)",
     "crates/arx/src/lib.rs",
     [("            if elapsed_us >= within_us {\n                self.journal.push(self.clock, \"await_timeout\"",
       "            if self.clock >= start + within {\n                self.journal.push(self.clock, \"await_timeout\""),
      ("            let step_us = (within_us - elapsed_us).min(poll_us);\n            elapsed_us += step_us;\n            self.clock += step_us as f64 / 1e6;",
       "            let step_us = (((start + within - self.clock).min(AWAIT_POLL)) * 1e6).round() as i64;\n            elapsed_us += step_us;\n            self.clock += (start + within - self.clock).min(AWAIT_POLL);")],
     "await_relogio_fracionario", H),
    ("Python: prazo do `await` no relógio absoluto em float (antes da revisão A1)",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("            if elapsed_us >= within_us:\n", "            if self.clock >= start + within:\n"),
      ("            step_us = min(within_us - elapsed_us, poll_us)\n            step = step_us / 1e6\n",
       "            step = min(start + within - self.clock, AWAIT_POLL)\n            step_us = us(step)\n")],
     "await_relogio_fracionario", H),
    ("ARX: tempo da condição pela diferença do relógio em f64 (antes da revisão do conserto, A1')",
     "crates/arx/src/lib.rs",
     [("            let before = self.ticks_us;\n", "            let before = self.clock;\n"),
      ("            elapsed_us += self.ticks_us - before;\n", "            elapsed_us += ((self.clock - before) * 1e6).round() as i64;\n")],
     "await_latencia_", H),
    ("Python: tempo da condição pela diferença do relógio em float (antes da revisão do conserto, A1')",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("            before = self.ticks_us\n", "            before = self.clock\n"),
      ("            elapsed_us += self.ticks_us - before\n", "            elapsed_us += us(self.clock - before)\n")],
     "await_latencia_", H),
    ("ARX: operação registrada depois do monitor e do contrato de latência",
     "crates/arx/src/lib.rs",
     [("        if t.class == EffClass::Compensable {\n            self.push_op(t, &args, held);\n        }\n        if let Some(k) = key_n {\n            self.wclose(k, \"done\", \"reply\");",
       "        if let Some(k) = key_n {\n            self.wclose(k, \"done\", \"reply\");"),
      ("            .into());\n        }\n        Ok(out)\n    }\n\n    /// Uma amostra do modelo",
       "            .into());\n        }\n        if t.class == EffClass::Compensable {\n            self.push_op(t, &args, held);\n        }\n        Ok(out)\n    }\n\n    /// Uma amostra do modelo")],
     "ack_compensa", H),
    ("Python: operação registrada depois do contrato de latência",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("        if t[\"class\"] == \"compensable\":\n            self._push_op(name, args, held_c)\n        if key_n is not None:\n            self._wclose(key_n, \"done\", \"reply\")",
       "        if key_n is not None:\n            self._wclose(key_n, \"done\", \"reply\")"),
      ("o contrato Δ declara {t['latency']:.2f} s\")\n        return out\n",
       "o contrato Δ declara {t['latency']:.2f} s\")\n        if t[\"class\"] == \"compensable\":\n            self._push_op(name, args, held_c)\n        return out\n")],
     "ack_compensa", H),
    ("tradução: condição de `await` com ramo dentro de F",
     "crates/ath-check/src/flow.rs",
     [("                if let Some(at) = branching(&c) {", "                if let Some(at) = branching(&c).filter(|_| false) {")],
     "await_com_ramo", "e4_await_com_ramo_fica_fora_de_f"),
    ("tradução: condição de `await` com chamada paga dentro de F",
     "crates/ath-check/src/flow.rs",
     [("                if let Some(at) = paid_call(&c, &self.tools) {", "                if let Some(at) = paid_call(&c, &self.tools).filter(|_| false) {")],
     "await_com_custo", "e4_await_com_custo_fica_fora_de_f"),
    ("tradução: condição de `await` com chamada compensável dentro de F (antes da revisão do conserto)",
     "crates/ath-check/src/flow.rs",
     [(".filter(|d| d.usd > 0.0 || d.class == EffClass::Compensable)", ".filter(|d| d.usd > 0.0)")],
     "await_com_custo", "e4_await_com_custo_fica_fora_de_f"),
    ("modelo do mundo: só o primeiro campo do `infer` (antes da revisão do conserto, M-a)",
     "lean/Aletheia/Flow/Run.lean",
     [("  let key := \";\".intercalate ((names.zip vals).map fun (n, v) => n ++ \"=\" ++ v)",
       "  let key := \";\".intercalate (((names.zip vals).take 1).map fun (n, v) => n ++ \"=\" ++ v)")],
     "infer_dois_campos", H),
    ("ARX: retomada recalcula o relógio em µs do relógio em f64 (antes da terceira revisão, R3-A1)",
     "crates/arx/src/lib.rs",
     [("                    (Some(dt), _) => self.ticks_us.saturating_add(dt),\n",
       "                    (Some(_), _) => self.ticks_us.max((self.clock * 1e6).round() as i64),\n")],
     "retomada", "e4_retomada_no_await_e_fiel"),
    ("ARX: retomada avança o relógio em µs até o absoluto da fita (antes da quarta revisão, R4-A1)",
     "crates/arx/src/lib.rs",
     [("                    (Some(dt), _) => self.ticks_us.saturating_add(dt),\n",
       "                    (Some(_), Some(t)) => self.ticks_us.max(t),\n                    (Some(dt), None) => self.ticks_us.saturating_add(dt),\n")],
     "retomada_wal", "ciclo2_e4_retomada:retomada_com_compensacao_pulada_nao_desloca_o_await"),
    ("ARX: compensações sem chave com uma só identidade na retomada (antes da quarta revisão)",
     "crates/arx/src/lib.rs",
     [("            let ident = key.clone().unwrap_or_else(|| format!(\"#{slot}\"));\n",
       "            let ident = key.clone().unwrap_or_default();\n")],
     "compensacoes_sem_chave", "ciclo2_e4_retomada:compensacoes_sem_chave_nao_colidem_na_retomada"),
    ("tradução: prazo do sítio do `await` em ms (antes da revisão, BAIXA)",
     "crates/ath-check/src/flow.rs",
     [("(within * 1e6).round() as u64, sp.lo)", "((within * 1000.0).round() * 1000.0) as u64, sp.lo)")],
     "await_submilissegundo", H),
    ("E6: tempo cru, sem arredondar o contrato e o prazo a µs (antes da quinta revisão)",
     "crates/ath-check/src/budget.rs",
     [("    (x * 1e6 - 1e-3).ceil().max(0.0) / 1e6\n", "    x\n")],
     "medidor_em_us", "ciclo2_e4_tempo5:medidor_em_us_confidencialidade"),
    ("ARX: o medidor liquida a latência crua (antes da quinta revisão)",
     "crates/arx/src/lib.rs",
     [("        us as f64 / 1e6\n", "        dt\n")],
     "medidor_em_us", "ciclo2_e4_tempo5:medidor_em_us_confidencialidade"),
    ("Python: o medidor liquida a latência crua (antes da quinta revisão)",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("        return us / 1e6\n", "        return dt\n")],
     "medidor_em_us", "ciclo2_e4_tempo5:medidor_em_us_confidencialidade"),
    ("ARX: `Timeout { elapsed }` inválido aceito (antes da quinta revisão)",
     "crates/arx/src/lib.rs",
     [("                let elapsed = if elapsed.is_finite() && elapsed >= 0.0 { elapsed } else { t.latency };\n", "")],
     "timeout_invalido", "ciclo2_e4_tempo5:timeout_com_elapsed_invalido_conta_como_o_contrato"),
    ("Python: `HostTimeout(elapsed)` inválido aceito (antes da quinta revisão)",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("                elapsed = t[\"latency\"]\n", "                pass\n")],
     "timeout_invalido", "ciclo2_e4_tempo5:timeout_com_elapsed_invalido_conta_como_o_contrato"),
    ("ARX: `dt_us` inválido na fita aceito (antes da quinta revisão)",
     "crates/arx/src/lib.rs",
     [("                if !rec[\"dt_us\"].is_null() && !rec[\"dt_us\"].as_i64().is_some_and(|d| d >= 0) {\n",
       "                if false {\n")],
     "dt_us_invalido", "ciclo2_e4_tempo5:retomada_com_dt_us_invalido_e_recusada"),
]


def sh(cmd, cwd=ROOT):
    return subprocess.run(cmd, cwd=cwd, shell=True, capture_output=True, text=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--so", default="", help="só as mutações cujo nome contém este texto")
    a = ap.parse_args()
    # SIGTERM vira exceção: o `finally` abaixo restaura o arquivo
    signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))
    out = []
    for name, rel, edits, case, test in MUTACOES:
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
            file, test_name = test.split(":") if ":" in test else ("ciclo2_e4", test)
            t = sh(f"cargo test -q -p athc --test {file} {test_name} -- --exact 2>&1")
            lines = t.stdout.splitlines()
            why = next((l.strip() for l in lines if "hostil/" in l and ("×" in l or "fora de F" in l)), "")
            if not why:
                # um pânico do runtime: o caso é o último que o teste começou
                why = next((l.strip() for l in lines if "panicked" in l or "overflow" in l), "")
                started = [l for l in lines if l.startswith("caso hostil/")]
                why = (started[-1].strip() + ": " if started else "") + why
            # o nome do caso inteiro ("hostil/opaco" não casa com "hostil/opaco_depois_da_saga");
            # um caso terminado em "_" nomeia uma família ("ack_", "await_") e casa como prefixo
            fim = "" if case.endswith("_") else "(?![A-Za-z0-9_])"
            caught = t.returncode != 0 and re.search(rf"hostil/{re.escape(case)}{fim}", why) is not None
            out.append({"mutacao": name, "arquivo": rel, "caso": case, "teste": test, "detectada": caught,
                        "primeira_falha": why[:300]})
            print(("✓ detectada  " if caught else "✗ NÃO detectada  ") + name + "  ·  " + why[:120])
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

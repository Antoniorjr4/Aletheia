#!/usr/bin/env python3
"""E7.1-R: os testes da recursão de políticas detectam a volta de cada defeito?

Cada mutação desfaz uma parte da correção: a recusa da autorrecursão, a medição da profundidade e o
limite no Codex (`crates/ath-codex/src/lib.rs`), e a defesa de cada runtime (reentrada `R0111`,
profundidade `R0112`, a pilha de políticas em avaliação). Usa a mesma máquina de
`bench/fluxo/e7/mutacoes.py` (restaura o arquivo depois de cada mutação). Uma mutação que tira a
defesa de profundidade do ARX derruba o processo de teste por estouro de pilha: conta como detectada
(o teste não passa).

    python3 bench/fluxo/e7/mutacoes_recursao.py --out bench/fluxo/e7/mutacoes_recursao.json

Nada aqui chama modelo, rede ou API paga. Não precisa do Lean.
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mutacoes as base  # noqa: E402

CODEX = "crates/ath-codex/src/lib.rs"
ARX = "crates/arx/src/lib.rs"
PY = "runtimes/python/aletheia_runtime/runtime.py"

T = ["e7_recursao:", "ciclo2_e4:e7r_recursao_dentro_e_fora_de_atomic"]

base.MUTACOES = [
    ("Codex: a autorrecursão não é registrada (o comportamento anterior à E7.1-R)", CODEX,
     [("            selfcalls.insert(item.name().to_string());", "            let _ = &mut selfcalls;")], T),
    ("Codex: o grafo de políticas não é conferido", CODEX,
     [("    if enforce {\n        policy_graph(m, &deps, &selfcalls)?;", "    if false {\n        policy_graph(m, &deps, &selfcalls)?;")], T),
    ("Codex: o limite de profundidade aceita um nível a mais", CODEX,
     [("                if d > POLICY_DEPTH_MAX && worst", "                if d > POLICY_DEPTH_MAX + 1 && worst")], T),
    ("Codex: a profundidade pelo último ramo, não pelo mais longo", CODEX,
     [("let d = 1 + kids.iter().map(|k| depth[k]).max().unwrap_or(0);", "let d = 1 + kids.last().map(|k| depth[k]).unwrap_or(0);")], T),
    ("Codex: a profundidade pelo primeiro ramo, não pelo mais longo", CODEX,
     [("let d = 1 + kids.iter().map(|k| depth[k]).max().unwrap_or(0);", "let d = 1 + kids.first().map(|k| depth[k]).unwrap_or(0);")], T),
    ("Codex: a profundidade pelo ramo mais curto, não pelo mais longo", CODEX,
     [("let d = 1 + kids.iter().map(|k| depth[k]).max().unwrap_or(0);", "let d = 1 + kids.iter().map(|k| depth[k]).min().unwrap_or(0);")], T),
    # o ciclo entre políticas diferentes é recusado duas vezes: por `policy_graph` e, depois, pelo
    # `visit` (como antes da E7.1-R). Desligar só a primeira não muda nenhum veredito (medido: a
    # mutação isolada não é detectada, e é equivalente); a mutação abaixo desliga as duas
    ("Codex: ciclo entre políticas aceito (em `policy_graph` e no `visit`)", CODEX,
     [("                    Some(_) => return Err(format!(\"ciclo de definições envolvendo `{k}` {UNSUPPORTED}\")),",
       "                    Some(_) => {\n                        depth.entry(k).or_insert(0);\n                    }"),
      ("        Some(1) => {\n            return Err(format!(\n                \"ciclo de definições envolvendo `{name}` (recursão entre definições não é suportada no Marco Zero)\"\n            ))\n        }",
       "        Some(1) => return Ok(()),")], T),
    ("ARX: sem a recusa da reentrada (R0111)", ARX,
     [("        if self.policy_stack.contains(&name) {", "        if false {")], T),
    ("ARX: sem o limite de profundidade (R0112)", ARX,
     [("        if self.policy_stack.len() >= ath_codex::POLICY_DEPTH_MAX {", "        if false {")], T),
    ("ARX: a política não sai da pilha ao terminar", ARX,
     [("        self.policy_stack.pop();\n", "")], T),
    ("ARX: a política só sai da pilha quando termina sem erro", ARX,
     [("        self.policy_stack.pop();\n", "        if r.is_ok() {\n            self.policy_stack.pop();\n        }\n")], T),
    ("ARX: o limite do runtime um nível abaixo do limite do compilador", ARX,
     [("        if self.policy_stack.len() >= ath_codex::POLICY_DEPTH_MAX {", "        if self.policy_stack.len() + 1 >= ath_codex::POLICY_DEPTH_MAX {")], T),
    ("Python: sem a recusa da reentrada (R0111)", PY,
     [("        if fn in stack:\n", "        if False:\n")], T),
    ("Python: sem o limite de profundidade (R0112)", PY,
     [("        if len(stack) >= POLICY_DEPTH_MAX:\n", "        if False:\n")], T),
    ("Python: a política não sai da pilha ao terminar", PY,
     [("        finally:\n            stack.pop()\n", "        finally:\n            pass\n")], T),
    ("Python: a política só sai da pilha quando termina sem erro", PY,
     [("        stack.append(fn)\n        try:\n            v = fn(self, *args)\n        finally:\n            stack.pop()\n",
       "        stack.append(fn)\n        v = fn(self, *args)\n        stack.pop()\n")], T),
    ("Python: limite diferente do compilador", PY,
     [("\nPOLICY_DEPTH_MAX = 64\n", "\nPOLICY_DEPTH_MAX = 65\n")], T),
]

if __name__ == "__main__":
    raise SystemExit(base.main())

#!/usr/bin/env python3
"""Ciclo 2, E2c: os casos hostis da chamada com chave detectam cada escolha de F₂?

Como `bench/fluxo/e4/mutacoes.py` (a mesma máquina), com mutações das escolhas da E2: cada uma
desfaz um ponto da semântica de F₂ no modelo (`lean/Aletheia/Flow/Core.lean`), no ARX ou no
Python, recompila e roda `e2c_casos_hostis`. A mutação precisa ser detectada, e a primeira falha
tem de citar o caso indicado. O arquivo é restaurado depois de cada mutação.

    python3 bench/fluxo/e2/mutacoes.py --out bench/fluxo/e2/mutacoes.json

Requer `lake` no PATH e `ATH_FLOW` apontando para `lean/.lake/build/bin/ath-flow`. Nada aqui chama
modelo, rede ou API paga.
"""

import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("mut_e4", os.path.join(HERE, "..", "e4", "mutacoes.py"))
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

T = "ciclo2_e2c:e2c_casos_hostis"
CORE = "lean/Aletheia/Flow/Core.lean"

m.MUTACOES = [
    ("F₂: \"não aplicada\" deixa a operação no quadro (sem o `unlog` do R0611)",
     CORE, [("    | some (.notapp m) => ⟨.fail m, .call t vs :: rr.1, []⟩",
             "    | some (.notapp m) => ⟨.fail m, .call t vs :: rr.1, reg⟩")], "saga_compensa_pendente", T),
    ("F₂: a operação em aberto não entra no quadro (sem o `push_op` do timeout)",
     CORE, [("if o.unk t vs then unkOut o t vs pv h reg", "if o.unk t vs then unkOut o t vs pv h []")],
     "saga_compensa_pendente", T),
    ("F₂: sem o evento de transferência",
     CORE, [("    | _ => ⟨.abort w, .call t vs :: rr.1 ++ [.xfer t vs], reg⟩",
             "    | _ => ⟨.abort w, .call t vs :: rr.1, reg⟩")], "reenvio", T),
    ("F₂: as tentativas contadas a partir de 0",
     CORE, [("reconL o t vs (if pv = 0 then .call t vs else .query t vs) fuel 1",
             "reconL o t vs (if pv = 0 then .call t vs else .query t vs) fuel 0")], "reenvio", T),
    ("F₂: o provedor opaco também reconcilia",
     CORE, [("let rr := if pv = 2 then ([], none) else", "let rr := if pv = 3 then ([], none) else")], "opaco", T),
    ("F₂: o encerramento sai do `atomic` sem compensar (como `return`)",
     CORE, [("      | .abort w => afterAbort o P (eval o P n) ρ w ob rc hc cx cb",
             "      | .abort w => ⟨.abort w, ob.tr, []⟩")], "saga_compensa_pendente", T),
    ("F₂: o encerramento recuperado vira falha (o `on failure` roda)",
     CORE, [("  else if bad.isEmpty && probeOk op.r then ⟨.abort w, pre, []⟩",
             "  else if bad.isEmpty && probeOk op.r then ⟨.fail w, pre, []⟩")], "saga_compensa_pendente", T),
    ("ARX: \"não aplicada\" deixa a operação no quadro",
     "crates/arx/src/lib.rs", [("                self.unlog(key);\n", "")], "saga_compensa_pendente", T),
    ("Python: \"não aplicada\" deixa a operação no quadro",
     "runtimes/python/aletheia_runtime/runtime.py", [("            self._unlog(p.key)\n", "")],
     "saga_compensa_pendente", T),
    ("Python: a transferência não fica no journal",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("        self.journal.push(self.clock, \"transfer\", {\"key\": f\"k{p.key}\", \"tool\": p.tool})\n", "")],
     "reenvio", T),
    # revisão da E2 (M1): a transferência fora do lugar
    ("Python: a transferência vai ao journal só no fim da execução",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("        self.journal.push(self.clock, \"transfer\", {\"key\": f\"k{p.key}\", \"tool\": p.tool})\n",
       "        self.__dict__.setdefault(\"_tarde\", []).append({\"key\": f\"k{p.key}\", \"tool\": p.tool})\n"),
      ("        self.journal.push(self.clock, \"end\", {",
       "        for d in self.__dict__.pop(\"_tarde\", []):\n            self.journal.push(self.clock, \"transfer\", d)\n"
       "        self.journal.push(self.clock, \"end\", {")],
     "saga_compensa_pendente", T),
    ("ARX: a transferência cita outra chave",
     "crates/arx/src/lib.rs",
     [("self.journal.push(self.clock, \"transfer\", json!({ \"key\": format!(\"k{key}\"), \"tool\": tool }));",
       "self.journal.push(self.clock, \"transfer\", json!({ \"key\": format!(\"k{}\", key + 1), \"tool\": tool }));")],
     "reenvio", T),
    ("ARX: a transferência vai ao journal só no fim da execução (revisão 2)",
     "crates/arx/src/lib.rs",
     [("                self.journal.push(self.clock, \"transfer\", json!({ \"key\": format!(\"k{key}\"), \"tool\": tool }));\n",
       "                TARDE.with(|t| t.borrow_mut().push(json!({ \"key\": format!(\"k{key}\"), \"tool\": tool })));\n"),
      ("        self.journal.push(\n            self.clock,\n            \"end\",\n",
       "        for d in TARDE.with(|t| std::mem::take(&mut *t.borrow_mut())) { self.journal.push(self.clock, \"transfer\", d); }\n"
       "        self.journal.push(\n            self.clock,\n            \"end\",\n"),
      ("const RECONCILE_BACKOFF: f64 = 2.0;",
       "const RECONCILE_BACKOFF: f64 = 2.0;\nthread_local! { static TARDE: std::cell::RefCell<Vec<serde_json::Value>> = std::cell::RefCell::new(Vec::new()); }")],
     "saga_compensa_pendente", T),
    # segunda revisão da E2: a consulta, o combustível e a ferramenta no journal
    ("ARX: a consulta vai ao host sem os argumentos da operação (R2-M1)",
     "crates/arx/src/lib.rs",
     [("ProviderClass::Queryable => self.host.status_with(&tool, key, &args),",
       "ProviderClass::Queryable => self.host.status_with(&tool, key, &[]),")], "consulta", T),
    ("ARX: a consulta vai ao host sem a capacidade, fora de posição (terceira revisão)",
     "crates/arx/src/lib.rs",
     [("ProviderClass::Queryable => self.host.status_with(&tool, key, &args),",
       "ProviderClass::Queryable => { let a: Vec<Value> = args.iter().filter(|v| !matches!(v, Value::Cap(_))).cloned().collect(); self.host.status_with(&tool, key, &a) }")],
     "consulta", T),
    ("Python: a consulta cita outra chave (R2-M1)",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("status, lat = self.host.status(p.tool, p.key)", "status, lat = self.host.status(p.tool, p.key + 1)")],
     "consulta", T),
    ("Python: o reenvio leva os argumentos em outra ordem (terceira revisão)",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("v, lat = self.host.call(p.tool, p.args)", "v, lat = self.host.call(p.tool, list(reversed(p.args)))")],
     "reenvio", T),
    ("Python: a reconciliação ignora o combustível (sempre 2 tentativas)",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("        for attempt in range(1, fuel + 1):", "        for attempt in range(1, 3):")], "combustivel_1", T),
    ("tradução: o combustível que vai ao modelo é sempre 2",
     "crates/ath-check/src/flow.rs", [("    Ok((*fuel, w))", "    Ok((2, w))")], "combustivel_1", T),
    ("Python: a transferência no journal cita outra ferramenta",
     "runtimes/python/aletheia_runtime/runtime.py",
     [("        self.journal.push(self.clock, \"transfer\", {\"key\": f\"k{p.key}\", \"tool\": p.tool})\n",
       "        self.journal.push(self.clock, \"transfer\", {\"key\": f\"k{p.key}\", \"tool\": \"kq\"})\n")],
     "reenvio", T),
]

if __name__ == "__main__":
    sys.exit(m.main())

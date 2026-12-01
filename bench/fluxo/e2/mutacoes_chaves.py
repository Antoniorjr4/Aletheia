#!/usr/bin/env python3
"""Ciclo 2, endurecimento das chaves: os testes detectam cada escolha da derivação?

Cada mutação desfaz um ponto do endurecimento (`arx::keyid`, os hosts, o `athc`, o WAL, o
provedor de teste, o runtime Python), recompila e roda o teste indicado. A mutação precisa ser
detectada: o teste nomeado tem de falhar. O arquivo é restaurado depois de cada mutação.

    python3 bench/fluxo/e2/mutacoes_chaves.py --out bench/fluxo/e2/mutacoes_chaves.json

Os testes de `ciclo2_e2c` requerem `ATH_FLOW` (caminho absoluto de `lean/.lake/build/bin/ath-flow`).
Nada aqui chama modelo, rede externa ou API paga.
"""

import argparse
import json
import os
import signal
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
LIB, BIND, REMOTE, KEYID = (f"crates/arx/src/{f}.rs" for f in ("lib", "bind", "remote", "keyid"))
MAIN, WORLD = "crates/athc/src/main.rs", "crates/ath-world/src/lib.rs"
PY = "runtimes/python/aletheia_runtime/runtime.py"
CH = "-p athc --test ciclo2_chaves"
E2C = "-p athc --test ciclo2_e2c e2c_casos_hostis"

# (o que a mutação desfaz, arquivo, [(de, para)], alvo do `cargo test`, o teste que tem de falhar)
MUTACOES = [
    ("ARX: o compensador da saga chega ao host como chamada comum",
     LIB, [("let res = match self.host.compensate(&comp.name.name, &op.args) {",
            "let res = match self.host.call(&comp.name.name, &op.args) {")], E2C, "e2c_casos_hostis"),
    ("ARX: o compensador da saga chega como chamada comum (visto no provedor)",
     LIB, [("let res = match self.host.compensate(&comp.name.name, &op.args) {",
            "let res = match self.host.call(&comp.name.name, &op.args) {")],
     CH, "hmac_o_provedor_ve_identidades_opacas_e_a_compensacao_tem_a_sua"),
    ("ARX: o compensador da recuperação chega como chamada comum",
     LIB, [("let ok = match args.map(|a| self.host.compensate(&comp.name.name, &a)) {",
            "let ok = match args.map(|a| self.host.call(&comp.name.name, &a)) {")],
     CH, "hmac_a_recuperacao_compensa_com_a_identidade_da_compensacao"),
    ("Python: o compensador da saga chega ao host como chamada comum",
     PY, [("                out, lat = keyid.compensate(self.host, comp, args)",
           "                out, lat = self.host.call(comp, args)")], E2C, "e2c_casos_hostis"),
    ("derivação: a compensação no domínio da operação",
     KEYID, [('Role::Comp => b"comp",', 'Role::Comp => b"op",')],
     CH, "hmac_o_provedor_ve_identidades_opacas_e_a_compensacao_tem_a_sua"),
    ("derivação: o contador fora da mensagem (todas as chaves com a mesma identidade)",
     KEYID, [("    m.extend_from_slice(&n.to_be_bytes());\n", "    let _ = n;\n")],
     CH, "hmac_queda_e_retomada_em_todos_os_pontos"),
    ("derivação: outra codificação da mensagem (a execução sem o comprimento)",
     KEYID, [("    m.extend_from_slice(&(run.len() as u32).to_be_bytes());\n", "")],
     "-p arx keyid", "keyid::tests::os_vetores_fixos_sao_os_do_python"),
    ("derivação: versão desconhecida no WAL aceita",
     KEYID, [("            Some(VERSION) => {}\n", "            Some(VERSION) | Some(2) => {}\n")],
     CH, "versao_desconhecida_ou_segredo_malformado_param_antes_de_qualquer_envio"),
    ("host TCP: a compensação não cita a operação",
     REMOTE, [('            req["compensates"] = json!(of);\n', "            let _ = of;\n")],
     CH, "hmac_o_provedor_ve_identidades_opacas_e_a_compensacao_tem_a_sua"),
    ("host HTTP: a compensação com a identidade da operação",
     BIND, [("        self.ids.wire(k, if self.comp { Role::Comp } else { Role::Op })",
             "        self.ids.wire(k, Role::Op)")], CH, "hmac_pela_ligacao_http"),
    ("host HTTP: a compensação não cita a operação",
     BIND, [("        if let Some(of) = &self.comp_of {\n            headers.push((COMPENSATES, of));\n        }\n", "")],
     CH, "hmac_pela_ligacao_http"),
    ("host HTTP: a consulta por chave com a identidade da compensação (segunda revisão)",
     BIND, [("        let wire = self.ids.wire(key, Role::Op);\n        let mut fields = Map::new();\n        fields.insert(\"tool\".into(), json!(tool));",
             "        let wire = self.ids.wire(key, Role::Comp);\n        let mut fields = Map::new();\n        fields.insert(\"tool\".into(), json!(tool));")],
     CH, "hmac_pela_ligacao_http"),
    ("host em camadas: a derivação não chega ao host de dentro (segunda revisão)",
     BIND, [("        if !self.inner.set_key_ids(ids) {\n            return false;\n        }\n", "")],
     CH, "hmac_atravessa_um_host_em_camadas"),
    ("host em camadas: o compensador não ligado perde o papel (segunda revisão)",
     BIND, [("            return if self.comp { self.inner.compensate(tool, args) } else { self.inner.call(tool, args) };",
             "            return self.inner.call(tool, args);")], CH, "hmac_atravessa_um_host_em_camadas"),
    ("Python: o compensador da recuperação chega como chamada comum (segunda revisão)",
     PY, [("                    keyid.compensate(self.host, comp, args)", "                    self.host.call(comp, args)")],
     CH, "no_python_o_compensador_chega_pelo_papel"),
    ("runtime: um host que não adota a derivação é aceito",
     LIB, [("        if !self.host.set_key_ids(&ids) {", "        if false && !self.host.set_key_ids(&ids) {")],
     "-p athc --test ciclo2_e2c um_host_que_nao_adota", "um_host_que_nao_adota_a_derivacao_e_recusado"),
    ("athc: o cabeçalho com segredo com o tipo `run` (um executor antigo o retomaria como legado)",
     MAIN, [("        w.append(0.0, if key_ids.hardened() { RUN_KEYIDS } else { \"run\" }, head);",
             "        w.append(0.0, \"run\", head);")], CH, "hmac_o_provedor_ve_identidades_opacas_e_a_compensacao_tem_a_sua"),
    ("athc: o WAL com segredo e permissões abertas é retomado",
     MAIN, [("            w.require_private().map_err(|mode| {", "            w.require_private().or(Ok::<(), String>(())).map_err(|mode: String| {")],
     CH, "o_wal_com_o_segredo_e_so_do_dono"),
    ("WAL: o arquivo que já existia não é recriado (o segredo iria para um arquivo 0644)",
     "crates/arx/src/wal.rs", [("        o.create_new(true).append(true);", "        o.create(true).append(true);"),
                               ("        match std::fs::remove_file(&p) {\n            Ok(()) => {}",
                                "        match Ok::<(), std::io::Error>(()) {\n            Ok(()) => {}"),
                               ("            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;\n", "")],
     CH, "o_wal_com_o_segredo_e_so_do_dono"),
    ("provedor de teste: o estorno ignora a operação citada",
     WORLD, [("let Some(k) = of.or(key) else", "let Some(k) = key else")],
     CH, "hmac_o_provedor_ve_identidades_opacas_e_a_compensacao_tem_a_sua"),
    ("athc: a retomada gera outro segredo em vez de reler o do WAL",
     MAIN, [("        Some((_, head)) => KeyIds::from_head(head, &run_id)?,",
             "        Some((_, head)) if head[\"keyids\"].is_null() => KeyIds::from_head(head, &run_id)?,\n"
             "        Some(_) => KeyIds::fresh(&run_id)?,")], CH, "hmac_duas_quedas_e_o_mesmo_segredo"),
    ("athc: um WAL legado retomado com --key-ids hmac troca de derivação",
     MAIN, [("        Some((_, head)) => KeyIds::from_head(head, &run_id)?,",
             "        Some((_, head)) if opts.one(\"key-ids\") != Some(\"hmac\") => KeyIds::from_head(head, &run_id)?,\n"
             "        Some(_) => KeyIds::fresh(&run_id)?,")], CH, "um_wal_legado_e_retomado_no_formato_legado"),
    ("athc: o WAL com o segredo não é protegido (0600)",
     MAIN, [("            w.protect().map_err(|e| format!(\"K0004: o WAL `{wp}` não pôde ser protegido ({e}); nada foi enviado\"))?;\n",
             "")], CH, "hmac_o_provedor_ve_identidades_opacas_e_a_compensacao_tem_a_sua"),
    ("derivação: aceita com autoridade temporal (a âncora da RC4)",
     KEYID, [("    if m.items.iter().any(|i| matches!(i, Item::Authority(d) if d.guarantee() == Guarantee::Temporal)) {",
              "    if false && m.items.iter().any(|i| matches!(i, Item::Authority(d) if d.guarantee() == Guarantee::Temporal)) {")],
     CH, "com_a_ancora_da_rc4_a_derivacao_nova_e_recusada"),
    ("derivação: aceita com ferramentas ligadas por MCP",
     KEYID, [("    if m.items.iter().any(|i| matches!(i, Item::Bind(b) if b.mcp.is_some())) {",
              "    if false && m.items.iter().any(|i| matches!(i, Item::Bind(b) if b.mcp.is_some())) {")],
     CH, "com_mcp_a_derivacao_nova_e_recusada"),
    ("athc run: a recusa só depois de montar o host (o servidor MCP é iniciado)",
     MAIN, [("    if let Some(why) = arx::keyid::refusal(&c.module).filter(|_| key_ids.hardened()) {\n        return Err(why);\n    }\n    if resumed.is_some()",
             "    if resumed.is_some()")], CH, "com_mcp_a_derivacao_nova_e_recusada"),
    ("athc recover: a recusa só depois de montar o host (WAL forjado; o servidor MCP é iniciado)",
     MAIN, [("    if let Some(why) = arx::keyid::refusal(&c.module).filter(|_| key_ids.hardened()) {\n        return Err(why);\n    }\n    println!(",
             "    println!(")], CH, "um_wal_forjado_nao_fura_os_bloqueios"),
    ("athc resume: a âncora é consultada antes da recusa (WAL forjado)",
     MAIN, [("            if wal.log.entries.first().is_some_and(|e| e[\"kind\"] == RUN_KEYIDS) {",
             "            if false && wal.log.entries.first().is_some_and(|e| e[\"kind\"] == RUN_KEYIDS) {")],
     CH, "um_wal_forjado_nao_fura_os_bloqueios"),
    ("WAL: o `append` recria um WAL com segredo que sumiu",
     "crates/arx/src/wal.rs", [("                .create(!self.private)", "                .create(true)")],
     "-p arx wal_with_the_secret", "wal::tests::a_wal_with_the_secret_is_born_private_and_is_never_recreated"),
    ("WAL: um link simbólico é trocado em silêncio por um arquivo local",
     "crates/arx/src/wal.rs",
     [("        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {",
       "        if false && std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {")],
     "-p arx wal_with_the_secret", "wal::tests::a_wal_with_the_secret_is_born_private_and_is_never_recreated"),
]


def sh(cmd):
    return subprocess.run(cmd, shell=True, cwd=ROOT, capture_output=True, text=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--so", default="", help="só as mutações cujo nome contém este texto")
    a = ap.parse_args()
    # SIGTERM vira exceção: o `finally` abaixo restaura o arquivo
    signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))
    out = []
    for name, rel, edits, target, test in MUTACOES:
        if a.so not in name:
            continue
        path = os.path.join(ROOT, rel)
        src = open(path, encoding="utf-8").read()
        mutated = src
        for old, new in edits:
            assert mutated.count(old) == 1, (rel, old, mutated.count(old))
            mutated = mutated.replace(old, new)
        try:
            open(path, "w", encoding="utf-8").write(mutated)
            t = sh(f"cargo test -q {target} 2>&1")
            text = t.stdout
            built = "could not compile" not in text
            failed = [l.strip() for l in text.splitlines() if l.startswith("test ") and l.rstrip().endswith("FAILED")]
            failed += [l.strip() for l in text.splitlines() if l.strip().startswith(("---- ",)) and "stdout" in l]
            caught = built and t.returncode != 0 and any(test in l for l in failed)
            why = next((l.strip() for l in text.splitlines() if "panicked at" in l), "")
            idx = text.find("panicked at")
            detail = " ".join(text[idx:idx + 400].split()) if idx >= 0 else ""
            out.append({"mutacao": name, "arquivo": rel, "alvo": target, "teste": test, "compila": built,
                        "detectada": caught, "primeira_falha": detail[:300] or why[:300]})
            print(("✓ detectada  " if caught else "✗ NÃO detectada  ") + name + "  ·  " + detail[:140])
        finally:
            open(path, "w", encoding="utf-8").write(src)
    json.dump(out, open(a.out, "w", encoding="utf-8"), ensure_ascii=False, indent=2)
    open(a.out, "a", encoding="utf-8").write("\n")
    return 0 if out and all(m["detectada"] for m in out) else 1


if __name__ == "__main__":
    sys.exit(main())

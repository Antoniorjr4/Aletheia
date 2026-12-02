#!/usr/bin/env python3
"""Λgent-01, A2: mutações do runtime, do analisador e do Codex.

Cada mutação troca um trecho (que tem de aparecer exatamente uma vez) de um arquivo de
`crates/`, roda as suítes do Λgent-01 e exige que alguma falhe. No fim o arquivo original é
restaurado. Não rode em paralelo com outra compilação; rode DEPOIS de `cargo fmt` (as âncoras são
do código formatado). Nada aqui usa rede.

    python3 bench/agent01/mutacoes_a2.py [--out bench/agent01/mutacoes_a2.json] [--so S-2,C-2]
"""
import json, os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BIND = "crates/arx/src/bind.rs"
LIB = "crates/arx/src/lib.rs"
AST = "crates/ath-syntax/src/ast.rs"
PARSER = "crates/ath-syntax/src/parser.rs"
CHECK = "crates/ath-check/src/check.rs"
CODEX = "crates/ath-codex/src/lib.rs"
MAIN = "crates/athc/src/main.rs"

MUTATIONS = [
    # ---- L2: a leitura da resposta pelo histórico (`classify`)
    ("L2-1 409 na primeira tentativa volta a ser falha", BIND,
     "            Some(_) if !resend && !stored => Err(s != 409),", "            Some(_) if !resend && !stored => Err(true),"),
    ("L2-2 no reenvio, toda recusa volta a ser 'não aplicada' (o defeito da A1)", BIND,
     "            Some(r) => Err(stored && r.refused.contains(&s)),", "            Some(_) => Err(true),"),
    ("L2-3 o cabeçalho de repetição sozinho prova a não execução", BIND,
     "            Some(r) => Err(stored && r.refused.contains(&s)),", "            Some(_) => Err(stored),"),
    ("L2-4 o código declarado basta, sem a resposta ser a guardada", BIND,
     "            Some(r) => Err(stored && r.refused.contains(&s)),", "            Some(r) => Err(r.refused.contains(&s)),"),
    ("L2-5 o cabeçalho de repetição nunca é lido", BIND,
     '                    self.stored.set(marked.is_some_and(|v| v.eq_ignore_ascii_case("true")));', "                    self.stored.set(marked.is_some() && false);"),
    ("L2-6 toda resposta é tida como guardada", BIND,
     '                    self.stored.set(marked.is_some_and(|v| v.eq_ignore_ascii_case("true")));', "                    self.stored.set(marked.is_some() || true);"),
    ("L2-7 a reconciliação volta a usar a chamada comum", LIB,
     "                ProviderClass::Idempotent => match self.host.resend(&tool, &args) {", "                ProviderClass::Idempotent => match self.host.call(&tool, &args) {"),
    ("L2-8 a recuperação volta a usar a chamada comum", LIB,
     "match args.as_ref().map(|a| self.host.resend(&tool, a)) {", "match args.as_ref().map(|a| self.host.call(&tool, a)) {"),
    # ---- L7: o estado de negócio
    ("L7-1 o estado esperado não é conferido", BIND,
     "        200 | 201 | 204 => Err(false),", "        200 | 201 | 204 => Ok(()),"),
    ("L7-2 o que foi observado não vai ao journal", BIND,
     "                    self.seen = Some(seen);", "                    self.seen = None;"),
    # ---- L3: a janela
    ("L3-1 a janela vencida não bloqueia", LIB,
     "        if limit == 0 || age > limit {", "        if limit == 0 {"),
    ("L3-2 o relógio para trás não bloqueia", LIB,
     "        if now < latest {", "        if now < latest && false {"),
    ("L3-3 a intenção sem o instante não bloqueia", LIB,
     '            return Some("o instante do primeiro envio não está registrado".into());', "            return None;"),
    ("L3-4 o relógio indisponível não bloqueia", LIB,
     '            return Some("o relógio do executor está indisponível".into());', "            return None;"),
    ("L3-5 o tratador reenvia sem a guarda", LIB,
     "                if let Some(why) = self.resend_blocked(&tool, at) {", "                if let Some(why) = self.resend_blocked(&tool, at).filter(|_| false) {"),
    ("L3-6 a recuperação reenvia sem a guarda", LIB,
     '                        window = self.resend_blocked(&tool, d["at"].as_u64());', "                        window = None;"),
    ("L3-6b a recuperação só confere a janela antes do primeiro reenvio", LIB,
     '                        window = self.resend_blocked(&tool, d["at"].as_u64());',
     '                        window = if tries == 0 { self.resend_blocked(&tool, d["at"].as_u64()) } else { None };'),
    ("L3-5b o tratador só confere a janela antes do primeiro reenvio", LIB,
     "                if let Some(why) = self.resend_blocked(&tool, at) {",
     "                if let Some(why) = self.resend_blocked(&tool, at).filter(|_| attempt == 1) {"),
    ("L3-7 o limite é a retenção inteira, sem margem", AST,
     "    window.saturating_sub((window / 24).max(3600))", "    window"),
    ("L3-8 o instante gravado é uma hora depois do real", LIB,
     "        let at = (self.wall)()?;\n        self.sent_at.insert(k, at);", "        let at = (self.wall)()? + 3600;\n        self.sent_at.insert(k, at);"),
    ("L3-9 a intenção não grava o instante", LIB,
     '                    d["at"] = json!(at);', "                    let _ = at;"),
    ("L3-10 a ligação não informa a janela", BIND,
     "            Some(b) => b.window,", "            Some(_) => None,"),
    ("L3-11 retenção de até uma hora admite reenvio", LIB,
     "        if limit == 0 || age > limit {", "        if age > limit {"),
    # ---- L1: o corpo
    ("L1-1 o corpo em formulário volta a ser JSON", BIND,
     "            if own && b.form {\n                let pairs", "            if own && b.form && false {\n                let pairs"),
    ("L1-2 as constantes não são enviadas", BIND,
     "                    .chain(b.send.iter().cloned())\n", ""),
    # ---- a sintaxe, a conferência e o Codex
    ("S-1 `body = \"form\"` não liga o formulário", PARSER,
     '                            "form" => d.form = true,', '                            "form" => d.form = false,'),
    ("S-2 as opções de deduplicação valem em ferramenta sem chave", CHECK,
     '                    } else if !dedup {',
     '                    } else if !dedup && false {'),
    ("S-3 uma constante pode substituir um parâmetro da ferramenta", CHECK,
     "                        if decl.params.iter().any(|p| p.name.name == *k) {", "                        if decl.params.iter().any(|p| p.name.name == *k) && false {"),
    ("S-4 a opção de uma ferramenta não ligada é aceita", CHECK,
     "                if !b.routes.iter().any(|(t, _)| t.name == n.name) {", "                if !b.routes.iter().any(|(t, _)| t.name == n.name) && false {"),
    ("S-5 `.replay` aceita código fora de 4xx", AST,
     "            if !(400..=499).contains(&n) || n == 408 || refused.contains(&n) {", "            if n == 408 || refused.contains(&n) {"),
    # ---- as correções da revisão independente
    ("R-A1 o contrato é aceito em operação de saga", CHECK,
     '                    if decl.class == EffClass::Compensable || in_saga(&t.name) {',
     '                    if (decl.class == EffClass::Compensable || in_saga(&t.name)) && false {'),
    ("R-A1b o compensador não conta como operação de saga", CHECK,
     '                    if decl.class == EffClass::Compensable || in_saga(&t.name) {',
     '                    if decl.class == EffClass::Compensable {'),
    ("R-A2 o contrato é aceito com autoridade temporal", CHECK,
     '                    } else if temporal {',
     '                    } else if temporal && false {'),
    ("R-B4 a janela e o estado são aceitos sem `.replay`", CHECK,
     '                        if !declared.contains(&"replay") {',
     '                        if !declared.contains(&"replay") && false {'),
    ("R-M1 a consulta por chave leva o formulário e as constantes", BIND,
     "            if own && b.form {\n                let pairs", "            if b.form {\n                let pairs"),
    ("R-M2 as constantes são aceitas em corpo JSON", CHECK,
     "                    if !b.form {", "                    if !b.form && false {"),
    ("R-M3 a recuperação não grava o que observou na escalada", LIB,
     "                    if let Some(seen) = self.host.observed().filter(|_| tries > 0) {",
     "                    if let Some(seen) = None::<serde_json::Value>.filter(|_| tries > 0) {"),
    ("R-R3-4 sem combustível, o motivo da janela se perde", LIB,
     "            if fuel == 0 && decl.provider == ProviderClass::Idempotent {",
     "            if fuel == 0 && decl.provider == ProviderClass::Idempotent && false {"),
    ("R-B1 `null` e campo ausente casam com o estado esperado", BIND,
     "        Json::Number(_) | Json::Bool(_) => serde_json::from_str::<Json>(want).is_ok_and(|w| w == *got),",
     "        Json::Number(_) | Json::Bool(_) | Json::Null => serde_json::from_str::<Json>(want).is_ok_and(|w| w == *got),"),
    ("R-B2 `body` duas vezes é aceito", PARSER,
     "                        if has_body {", "                        if has_body && false {"),
    ("R-B3 retenção de até uma hora é aceita", CHECK,
     '                        if short {',
     '                        if short && false {'),
    ("R-B5 `recover` lê só a última escalada", MAIN,
     '        .find(|r| *r != "transferred")', "        .next()"),
    ("R-N3 `recover` acha qualquer escalada de janela do histórico", MAIN,
     '        .find(|r| *r != "transferred")', '        .find(|r| r.starts_with("window: "))'),
    ("R-N6 `.replay` aceita 408", AST,
     "            if !(400..=499).contains(&n) || n == 408 || refused.contains(&n) {", "            if !(400..=499).contains(&n) || refused.contains(&n) {"),
    ("R-B7 formulário aceita parâmetro que não é escalar", CHECK,
     '                if b.form && route.method != "GET" && !odd.is_empty() {', '                if b.form && route.method != "GET" && !odd.is_empty() && false {'),
    ("C-1 o Codex passa a endereçar `body` em todo programa", CODEX,
     "                if d.form {", "                if d.form || true {"),
    ("C-2 o Codex não endereça a janela", CODEX,
     "                let mut windows: Vec<_> = d.windows.iter().collect();", "                let mut windows: Vec<_> = d.windows.iter().take(0).collect();"),
    ("C-3 o Codex não endereça a resposta guardada", CODEX,
     "                let mut replays: Vec<_> = d.replays.iter().collect();", "                let mut replays: Vec<_> = d.replays.iter().take(0).collect();"),
    ("C-4 o Codex não endereça o estado esperado", CODEX,
     "                let mut expects: Vec<_> = d.expects.iter().collect();", "                let mut expects: Vec<_> = d.expects.iter().take(0).collect();"),
    ("C-5 o Codex não endereça as constantes", CODEX,
     "                let mut sends: Vec<_> = d.sends.iter().collect();", "                let mut sends: Vec<_> = d.sends.iter().take(0).collect();"),
    ("C-6 o Codex não endereça a lista de códigos da resposta guardada", CODEX,
     '                    let _ = write!(self.out, " {:?} {:?})", r.header, r.refused);', '                    let _ = write!(self.out, " {:?})", r.header);'),
]

# (A3: a suíte da conciliação também depende do runtime, e entra na rodada)
SUITES = ["agent01", "agent01_legado", "agent01_janela", "agent01_provedor", "agent01_conciliacao"]


def suites():
    """As suítes do Λgent-01 e os testes de unidade do `arx`; devolve os testes que falharam."""
    env = {**os.environ, "RUST_BACKTRACE": "0"}
    failed = []
    cmds = [["cargo", "test", "-p", "arx", "--lib"]] + [["cargo", "test", "-p", "athc", "--test", t] for t in SUITES]
    for cmd in cmds:
        r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, env=env)
        out = r.stdout + r.stderr
        if "error: could not compile" in out:
            return ["COMPILAÇÃO"]
        failed += [l.split()[1] for l in out.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
    return failed


def main():
    if "--help" in sys.argv or "-h" in sys.argv:
        print(__doc__)
        return
    out_path = sys.argv[sys.argv.index("--out") + 1] if "--out" in sys.argv else None
    for name, path, old, new in MUTATIONS:
        n = open(os.path.join(ROOT, path), encoding="utf-8").read().count(old)
        if n != 1:
            sys.exit(f"{name}: a âncora aparece {n} vez(es) em {path}")
    if "--ancoras" in sys.argv:
        print(f"{len(MUTATIONS)} âncoras, cada uma aparece uma vez")
        return
    only = sys.argv[sys.argv.index("--so") + 1].split(",") if "--so" in sys.argv else None
    todo = [m for m in MUTATIONS if only is None or any(m[0].startswith(o + " ") for o in only)]
    commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    dirty = subprocess.run(["git", "status", "--porcelain", "--untracked-files=no"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    base = suites()
    if base:
        sys.exit(f"as suítes não passam sem mutação: {base}")
    results = []
    if only is not None and out_path and os.path.exists(os.path.join(ROOT, out_path)):
        # (uma rodada parcial substitui só as mutações que rodou)
        old_doc = json.load(open(os.path.join(ROOT, out_path), encoding="utf-8"))
        names = [m[0] for m in todo]
        results = [r for r in old_doc["mutacoes"] if r["mutacao"] not in names and r["mutacao"] in [m[0] for m in MUTATIONS]]
    for name, path, old, new in todo:
        full = os.path.join(ROOT, path)
        src = open(full, encoding="utf-8").read()
        try:
            open(full, "w", encoding="utf-8").write(src.replace(old, new))
            failed = suites()
        finally:
            open(full, "w", encoding="utf-8").write(src)
        ok = bool(failed) and failed != ["COMPILAÇÃO"]
        print(("detectada " if ok else "SOBREVIVEU ") + name + (f": {', '.join(failed[:4])}" if failed else ""), flush=True)
        results.append({"mutacao": name, "arquivo": path, "detectada": ok, "testes": failed})
    survived = [r["mutacao"] for r in results if not r["detectada"]]
    # (A3, dívida B1 da quarta revisão: o documento diz de que commit é e se a rodada foi inteira)
    doc = {
        "commit": commit,
        "arvore_limpa": dirty == "",
        "rodada": "integral" if only is None else "parcial (fundida com a anterior)",
        "suites": SUITES,
        "total": len(results),
        "detectadas": len(results) - len(survived),
        "sobreviventes": survived,
        "mutacoes": results,
    }
    if out_path:
        with open(os.path.join(ROOT, out_path), "w", encoding="utf-8") as f:
            json.dump(doc, f, ensure_ascii=False, indent=1)
            f.write("\n")
    print(f"{doc['detectadas']} de {doc['total']} detectadas (commit {commit[:7]}, árvore {'limpa' if not dirty else 'ALTERADA'})")
    sys.exit(1 if survived else 0)


if __name__ == "__main__":
    main()

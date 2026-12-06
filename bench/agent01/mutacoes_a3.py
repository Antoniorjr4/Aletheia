#!/usr/bin/env python3
"""Λgent-01, A3: mutações dos utilitários (`estado.py`, `relacao.py`, `missao.py`), do programa de
conciliação e das leituras do provedor local.

Cada mutação troca um trecho (que tem de aparecer exatamente uma vez) de um arquivo, roda as
regressões do Λgent-01 que dependem dele e exige que alguma falhe. No fim o arquivo original é
restaurado. Não rode em paralelo com outra compilação; rode DEPOIS de `cargo fmt`. Nada aqui usa
rede. O documento de saída registra o commit testado e se a árvore estava limpa.

    python3 bench/agent01/mutacoes_a3.py [--out bench/agent01/mutacoes_a3.json] [--so E-1,M-2] [--ancoras]

As rodadas inteiras ficam versionadas: `mutacoes_a3_rodada1.json` (f01dae0, 34/37),
`mutacoes_a3_rodada2.json` (aa4c7c4, 49/50) e `mutacoes_a3.json` (a rodada sobre o commit final,
gravada por `--out`).
"""
import json, os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EST = "examples/agent01/estado.py"
REL = "examples/agent01/relacao.py"
MIS = "examples/agent01/missao.py"
PRG = "examples/agent01/conciliacao.ath"
SIM = "crates/athc/tests/agent01/stripe_sim.rs"
ATHC = "crates/athc/src/main.rs"
ARX = "crates/arx/src/lib.rs"

MUTATIONS = [
    # ---- estado.py (A3, item 5)
    ("E-1 a cadeia de hashes não é conferida", EST,
     "    prev = GENESIS\n    for i, e in enumerate(entradas):", "    prev = GENESIS\n    for i, e in enumerate(entradas[:0]):"),
    ("E-2 só `prev` é conferido, não o hash do conteúdo", EST,
     '        if blake3.hexdigest(canon.dumps(corpo).encode("utf-8")) != e["hash"]:', "        if False:"),
    ("E-3 a operação do WAL ausente do journal que chegou ao fim passa", EST,
     "            if k not in cunhadas:", "            if k not in cunhadas and False:"),
    ("E-4 a mesma chave com outros argumentos passa", EST,
     '            if e["kind"] == "tool" and canon.dumps(d.get("args")) != canon.dumps(intencoes[k]):',
     '            if e["kind"] == "tool" and False:'),
    ("E-5 o desfecho no journal sem o desfecho no WAL passa", EST,
     "            if fechou and k not in desfechos:", "            if fechou and k not in desfechos and False:"),
    ("E-6 a transferência no journal sem a escalada no WAL passa", EST,
     '            if e["kind"] == "transfer" and k not in escaladas:', '            if e["kind"] == "transfer" and False:'),
    ("E-7 a operação do journal que o WAL não tem passa", EST,
     "        if k not in intencoes:\n            raise OutraExecucao(\n                f\"WAL incompleto ou de outra execução",
     "        if k not in intencoes and False:\n            raise OutraExecucao(\n                f\"WAL incompleto ou de outra execução"),
    ("E-8 aplicada volta a ser só `done` (B4)", EST,
     '            if d.get("status") != "failed" and k not in aplicadas:', '            if d.get("status") == "done" and k not in aplicadas:'),
    ("E-9 o `start` pode estar em qualquer lugar do journal", EST,
     '    inicio = journal[0] if journal and journal[0]["kind"] == "start" else None',
     '    inicio = next((e for e in journal if e["kind"] == "start"), None)'),
    ("E-10 a fita não é exigida", EST,
     "    if fita is None and exigir_fita and tem_operacao:", "    if False:"),
    ("E-11 a fita de outra execução é aceita", EST,
     '        raise OutraExecucao("a fita não é desta execução (`run` ou `program` diferentes dos do WAL)")', "        pass"),
    ("E-12 o resultado do journal não é conferido contra a fita", EST,
     "                if k in valores and valores[k] != got:", "                if False:"),
    ("E-13 a operação da fita que o WAL não tem passa", EST,
     "            if k not in intencoes:\n                raise OutraExecucao(f\"WAL incompleto: a fita registra",
     "            if k not in intencoes and False:\n                raise OutraExecucao(f\"WAL incompleto: a fita registra"),
    ("E-14 a resposta no journal com o fechamento só pela recuperação passa", EST,
     "            if quer and fechou and quer not in evidencias.get(k, set()):", "            if False:"),
    ("E-19 a chamada recusada (`tool_failed`) de outra operação passa", EST,
     '_COM_INTENCAO = ("tool", "tool_failed", "resolved",', '_COM_INTENCAO = ("tool", "resolved",'),
    # ---- a identidade do passo (decisão de 06/12)
    ("E-15 o journal sem a identidade do passo conta como ligado", EST,
     '            )\n        return "nao_conferida"', '            )\n        return "conferida"'),
    ("E-16 o `run` da identidade do passo não é conferido", EST,
     '    if step["run"] != wal[0]["detail"].get("run"):', "    if False:"),
    ("E-17 o número do passo não é conferido", EST,
     '    if step["n"] != passo:', "    if False:"),
    ("E-18 o `nonce` do passo não é conferido", EST,
     '    if passo >= len(ms) or ms[passo] != step["nonce"]:', "    if passo >= len(ms):"),
    ("E-20 o journal vazio (queda antes do `start`) vira erro", EST,
     '    if not journal:\n        vazio_genuino', '    if not journal:\n        raise OutraExecucao("journal vazio")\n        vazio_genuino'),
    ("E-21 a identidade do passo sem a fita é aceita", EST,
     '    if fita is None:\n        raise OutraExecucao(f"{nome}: traz a identidade', '    if fita is None:\n        return "conferida"\n        raise OutraExecucao(f"{nome}: traz a identidade'),
    ("E-22 o journal vazio conta como ligado mesmo com o passo tendo executado algo", EST,
     '        return "conferida" if vazio_genuino else "nao_conferida"', '        return "conferida"'),
    ("E-23 o journal sem a identidade num passo cuja marca tem `nonce` é aceito", EST,
     "        if 0 <= passo < len(ms) and ms[passo] is not None:\n            raise",
     "        if False:\n            raise"),
    ("E-24 qualquer valor na fita conta como gravado pela recuperação", EST,
     'elif n == passo and not (e.get("kind") == "value" and e.get("detail", {}).get("key") in pela_recuperacao):',
     'elif n == passo and not (e.get("kind") == "value"):'),
    ("E-25 o valor da recuperação no segmento do passo vazio tira a ligação", EST,
     'elif n == passo and not (e.get("kind") == "value" and e.get("detail", {}).get("key") in pela_recuperacao):',
     'elif n == passo and True:'),
    # ---- o executor grava a identidade (athc, arx)
    ("A-1 a retomada grava na fita outro `nonce` que o do journal", ATHC,
     't.append(0.0, "resume", json!({ "generation": gen, "nonce": nonce }));',
     't.append(0.0, "resume", json!({ "generation": gen, "nonce": arx::step_nonce()? }));'),
    ("A-2 o `run` não grava a identidade do passo no journal", ATHC,
     'arx.step = Some(json!({ "run": run_id, "n": 0, "nonce": nonce }));', "arx.step = None;"),
    ("A-3 o `start` não leva a identidade do passo", ARX,
     '            start["step"] = st.clone();', "            let _ = st;"),
    # ---- relacao.py
    ("R-7 a fita não é exigida", REL,
     '    if fita is None and exigir_fita and any(e.get("kind") == "intent" for e in wal[1:]):', "    if False:"),
    ("R-8 o estorno de outra cobrança é aceito", REL,
     "        if alvo is None or (cobrada is not None and alvo != cobrada):", "        if False:"),
    ("R-9 os journals não são ligados à fita", REL,
     '        ligacoes.append(estado.ligacao(wal, j, fita, i, f"journal {i}"))', '        ligacoes.append("conferida")'),
    ("R-10 os journals podem não ser todos os passos", REL,
     "        if passos != len(journals):", "        if False:"),
    ("R-11 um journal sem ligação não tira a ligação da relação", REL,
     'all(x == "conferida" for x in ligacoes)', 'any(x == "conferida" for x in ligacoes)'),
    ("R-1 identificadores contraditórios: fica o primeiro", REL,
     "        if len(achados) > 1:", "        if len(achados) > 1 and False:"),
    ("R-2 a fita do `recover` não é lida", REL,
     '        if e["kind"] == "value" and isinstance(d.get("value"), dict):', '        if e["kind"] == "value" and False:'),
    ("R-3 o `observed.id` do journal não é lido", REL,
     '                achou(k, obs.get("id"), f"journal {i}: observed.id")', "                pass"),
    ("R-4 journal de outra execução é aceito", REL,
     '            raise OutraExecucao(f"o journal {i} não é desta execução")', "            pass"),
    ("R-5 a cadeia dos journals não é conferida", REL,
     '        estado.cadeia(j, f"journal {i}")', "        pass"),
    ("R-6 a fita não é conferida (cadeia, execução, contradição)", REL,
     "        estado.conferir_fita(wal, fita)", "        pass"),
    # ---- missao.py
    ("M-1 a conciliação de outro identificador é aceita", MIS,
     '    if not args or args[0] != c["id"]:', "    if not args:"),
    ("M-2 a relação sem a linha dos registros é aceita", MIS,
     "        if not any(r.split(\"|\")[:3] == list(quer) and r.split(\"|\")[-1] == c[\"id\"] for r in rows):",
     "        if False:"),
    ("M-3 a leitura de outro pedido com missão concluída é aceita", MIS,
     '                raise OutraExecucao(f"a conciliação leu outro {campo} e não declarou a missão desconhecida")', "                pass"),
    ("M-4 vale a primeira conciliação, não a última", MIS,
     "        veredito, situacao, concluida = vistos[-1]", "        veredito, situacao, concluida = vistos[0]"),
    ("M-5 veredito desconhecido conta como concluída", MIS,
     '        raise OutraExecucao(f"veredito desconhecido da conciliação: {veredito!r}")', '        return veredito, "cobrado_e_atendivel", True'),
    ("M-6 a conciliação abortada conta pelo resultado", MIS,
     '    if doc["programa"] != "terminou":', '    if doc["programa"] not in ("terminou", "abortou", "interrompido"):'),
    ("M-7 cobrança recusada e depois escalada conta como sem cobrança", MIS,
     '        cobranca_falhou = bool(fechos) and all(f.get("status") == "failed" for f in fechos if "status" in f) and all(\n            "status" in f for f in fechos\n        )',
     '        cobranca_falhou = bool(fechos) and all(f.get("status") == "failed" for f in fechos if "status" in f)'),
    ("M-8 a conciliação com operação com chave é aceita", MIS,
     '    if doc["aplicadas"] or doc["transferidas"] or doc["sem_desfecho"]:', "    if False:"),
    ("M-9 o estorno consultado não é conferido", MIS,
     '        if e is None or e["id"] is None or len(args) != 2 or args[1] != e["id"]:', "        if False:"),
    ("M-10 pendente conta como concluída", MIS,
     '    "pendente: a cobrança não chegou a estado final": ("pendente", False),', '    "pendente: a cobrança não chegou a estado final": ("pendente", True),'),
    ("M-11 sem identificador e sem conciliação: não conferida em vez de desconhecida", MIS,
     '    elif c["id"] is None:\n        m = ("desconhecida"', '    elif c["id"] is None and False:\n        m = ("desconhecida"'),
    ("M-12 a conciliação de outro programa é aceita", MIS,
     '    if cwal[0]["detail"].get("program") != CONCILIADOR:', "    if False:"),
    ("M-13 a conciliação desmentida pelo estorno aplicado é aceita", MIS,
     "        if estorno_aplicado and v[1] in _SEM_ESTORNO:", "        if False:"),
    ("M-14 a conciliação desmentida pela cobrança aplicada é aceita", MIS,
     '        if cobranca_aplicada and v[1] == "sem_cobranca":', "        if False:"),
    ("M-15 a execução interrompida conclui a missão", MIS,
     '    if obr["programa"] == "interrompido" and m[1]:', "    if False:"),
    ("M-16 a conciliação que vale pode ser de antes dos registros de agora", MIS,
     "        if sorted(regs or []) != atuais:", "        if False:"),
    ("M-17 o veredito não é conferido contra o evento", MIS,
     '    if veredito not in POR_EVENTO[inicio["event"]]:', "    if False:"),
    ("M-18 a fita da conciliação não é exigida", MIS,
     "    if cfita is None:\n        raise OutraExecucao(\"a fita da conciliação", "    if False:\n        raise OutraExecucao(\"a fita da conciliação"),
    ("M-19 a missão é concluída sem a ligação dos journals", MIS,
     "    if not ligado and m[1]:", "    if False:"),
    ("M-20 a conciliação sem a ligação do journal dela conclui", MIS,
     '    if doc["ligacao"] != "conferida":', "    if False:"),
    # ---- o programa de conciliação
    ("P-1 o vínculo não confere a relação", PRG,
     '      s.binds("payments", customer, order, amount, currency, payment),', "      true,"),
    ("P-2 o vínculo não confere o identificador", PRG,
     '      s.binds("payments", customer, order, amount, currency, payment),', '      s.binds("payments", customer, order, amount, currency, "pi_sim_000001"),'),
    ("P-3 uma leitura só do estado da cobrança", PRG,
     "    let s2 = if ChargeOpen(s1) { charge_state(pay, payment) } else { s1 }", "    let s2 = s1"),
    ("P-4 `requires_action` deixa de ser estado aberto", PRG,
     '  st == "requires_action" || st == "processing"', '  st == "processing"'),
    ("P-5 o estorno de outra cobrança é aceito", PRG,
     "    if refund_payment(pay, refund) != payment {", "    if false {"),
    ("P-6 estorno parcial conta como integral", PRG,
     "        if refunded >= amount {\n          \"concluída: estornado; pedido sem estoque\"",
     "        if refunded >= 0 {\n          \"concluída: estornado; pedido sem estoque\""),
    ("P-7 o estoque é ignorado na cobrança", PRG,
     "    if refunded == 0 {\n      if stock {", "    if refunded == 0 {\n      if true {"),
    ("P-8 uma leitura só do estado do estorno", PRG,
     '    let r2 = if r1 == "pending" { refund_state(pay, refund) } else { r1 }', "    let r2 = r1"),
    ("P-9 `requires_payment_method` volta a ser fim", PRG,
     '    || st == "requires_payment_method"', ""),
    ("P-10 estado desconhecido vira sem cobrança", PRG,
     '      return "desconhecida: estado da cobrança desconhecido"', '      return "sem cobrança: a cobrança foi cancelada"'),
    # ---- o provedor local (leituras da A3)
    ("S-1 o estorno não aparece na `charge`", SIM,
     "            c[\"amount_refunded\"] = json!(total);", "            let _ = total;"),
    ("S-2 a mudança roteirizada na leitura nunca acontece", SIM,
     "        for s in due {\n            self.apply_status(id, &s);\n        }", "        let _ = due;"),
    ("S-3 o estorno que falha não devolve o valor", SIM,
     "                self.refund_on_charge(re[\"charge\"].as_str().unwrap_or_default(), -amount);", ""),
]


def suites(path):
    """As regressões que dependem do arquivo mutado; devolve os testes que falharam."""
    env = {**os.environ, "RUST_BACKTRACE": "0"}
    failed = []
    cmds = [["python3", "-m", "unittest", "discover", "-s", "bench/agent01/tests"]]
    cmds.append(["cargo", "test", "-p", "athc", "--test", "agent01_conciliacao"])
    if path == EST:
        cmds.append(["cargo", "test", "-p", "athc", "--test", "agent01", "evidencia_dos_cenarios"])
    if path == SIM:
        cmds.append(["cargo", "test", "-p", "athc", "--test", "agent01_provedor"])
    for cmd in cmds:
        r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, env=env)
        out = r.stdout + r.stderr
        if "error: could not compile" in out:
            return ["COMPILAÇÃO"]
        if cmd[0] == "python3":
            failed += [l.split()[1] for l in out.splitlines() if l.startswith(("FAIL: ", "ERROR: "))]
        else:
            failed += [l.split()[1] for l in out.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
    return failed


def git(*a):
    return subprocess.run(["git", *a], cwd=ROOT, capture_output=True, text=True).stdout.strip()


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
    commit, dirty = git("rev-parse", "HEAD"), git("status", "--porcelain", "--untracked-files=no")
    for path in sorted({m[1] for m in todo}):
        base = suites(path)
        if base:
            sys.exit(f"as regressões não passam sem mutação ({path}): {base}")
    results = []
    for name, path, old, new in todo:
        full = os.path.join(ROOT, path)
        src = open(full, encoding="utf-8").read()
        try:
            open(full, "w", encoding="utf-8").write(src.replace(old, new))
            failed = suites(path)
        finally:
            open(full, "w", encoding="utf-8").write(src)
        ok = bool(failed) and failed != ["COMPILAÇÃO"]
        print(("detectada " if ok else "SOBREVIVEU ") + name + (f": {', '.join(failed[:4])}" if failed else ""), flush=True)
        results.append({"mutacao": name, "arquivo": path, "detectada": ok, "testes": failed})
    survived = [r["mutacao"] for r in results if not r["detectada"]]
    doc = {
        "commit": commit,
        "arvore_limpa": dirty == "",
        "rodada": "integral" if only is None else "parcial",
        "total": len(results),
        "detectadas": len(results) - len(survived),
        "sobreviventes": survived,
        "mutacoes": results,
    }
    if out_path:
        with open(os.path.join(ROOT, out_path), "w", encoding="utf-8") as f:
            json.dump(doc, f, ensure_ascii=False, indent=1)
            f.write("\n")
    print(f"{doc['detectadas']} de {doc['total']} detectadas (commit {commit[:7]}, árvore {'limpa' if dirty == '' else 'ALTERADA'})")
    sys.exit(1 if survived else 0)


if __name__ == "__main__":
    main()

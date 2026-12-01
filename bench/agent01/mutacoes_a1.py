#!/usr/bin/env python3
"""Λgent-01, A1: mutações do programa e do provedor local.

Cada mutação troca um trecho (que tem de aparecer exatamente uma vez) de
`examples/agent01/cobranca.ath` ou de `crates/athc/tests/agent01/stripe_sim.rs`, roda as duas
suítes da A1 e exige que alguma falhe. No fim o arquivo original é restaurado. Não rode em
paralelo com outra compilação. Nada aqui usa rede.

    python3 bench/agent01/mutacoes_a1.py [--out bench/agent01/mutacoes_a1.json]
"""
import json, os, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PROG = "examples/agent01/cobranca.ath"
SIM = "crates/athc/tests/agent01/stripe_sim.rs"

MUTATIONS = [
    # ---- o programa: cada verificação que ele faz antes de um efeito
    ("P1 sem a comparação com o cliente do pedido", PROG,
     "        if customer != account {", "        if customer != customer {"),
    ("P2 política sem a relação de pedidos", PROG,
     '      s.member("customers", customer) && s.within("charge_limit", amount)\n        && s.binds("orders", customer, description, amount),',
     '      s.member("customers", customer) && s.within("charge_limit", amount),'),
    ("P3 política sem o limite", PROG,
     '      s.member("customers", customer) && s.within("charge_limit", amount)\n        && s.binds("orders", customer, description, amount),',
     '      s.member("customers", customer)\n        && s.binds("orders", customer, description, amount),'),
    ("P4 política sem o cadastro", PROG,
     '      s.member("customers", customer) && s.within("charge_limit", amount)\n        && s.binds("orders", customer, description, amount),',
     '      s.within("charge_limit", amount)\n        && s.binds("orders", customer, description, amount),'),
    ("P5 tipo sem o teto do valor", PROG,
     "  | Charge { customer: Text[..32], amount: Int[50..500000], description: Text[..60] }",
     "  | Charge { customer: Text[..32], amount: Int[50..900000], description: Text[..60] }"),
    ("P6 estorna quando há estoque", PROG,
     "        if fulfillable(shop, description) {", "        if fulfillable(shop, description) == false {"),
    ("P7 combustível 1 na reconciliação", PROG,
     "    reconcile p fuel 3 else {", "    reconcile p fuel 1 else {"),
    ("P8 o plano Nothing cobra? (mensagem trocada)", PROG,
     '      Nothing { reason } => "nenhuma operação executada: o plano não propõe cobrança",',
     '      Nothing { reason } => "cobrado",'),
    # ---- o provedor local: cada comportamento da v1 de que o agente depende
    ("S1 a chave nunca expira", SIM,
     "s.now.saturating_sub(e.created) >= WINDOW", "s.now.saturating_sub(e.created) > u64::MAX - 1"),
    ("S2 a chave em execução não responde 409 (responde 500)", SIM,
     "                        409,\n", "                        500,\n"),
    ("S3 o 500 não é guardado", SIM,
     "        e.state = Idem::Done { status: out.status, body: out.body.to_string() };",
     "        if out.status == 500 { s.idem.remove(r.key.as_ref().unwrap()); } else { e.state = Idem::Done { status: out.status, body: out.body.to_string() }; }"),
    ("S4 parâmetros diferentes com a mesma chave são aceitos", SIM,
     "            Some(e) if e.print != print => {", "            Some(e) if e.print != print && false => {"),
    ("S5 o reenvio executa de novo (sem repetição)", SIM,
     "            Some(Entry { state: Idem::Done { status, body }, .. }) => {\n                let out = Resp { replayed: true, ..resp(*status, serde_json::from_str(body).unwrap()) };\n                return (out, tag, shown);\n            }",
     "            Some(Entry { state: Idem::Done { .. }, .. }) => {}"),
    ("S6 o estorno repetido com outra chave é aceito", SIM,
     "        if left == 0 {", "        if left < 0 {"),
    ("S7 o modo estrito aceita JSON", SIM,
     "            if self.strict {\n", "            if self.strict && false {\n"),
    ("S8 o 500 com efeito não tem efeito", SIM,
     "    let apply = !matches!(fault, Some(Fault::E500Clean));",
     "    let apply = !matches!(fault, Some(Fault::E500Clean | Fault::E500Applied));"),
    ("S9 a busca vê a escrita na hora", SIM,
     'i["created"].as_u64().unwrap() + self.search_lag <= self.now', 'i["created"].as_u64().unwrap() <= self.now'),
    ("S10 a validação recusada ocupa a chave", SIM,
     "        if let Some(param) = bad {\n",
     "        if let Some(param) = bad {\n            if let Some(k) = &r.key {\n                let now = s.now;\n                s.idem.insert(k.clone(), Entry { created: now, print: String::new(), state: Idem::Done { status: 400, body: \"{}\".into() } });\n            }\n"),
]


def suites():
    """As duas suítes; devolve os testes que falharam (ou ['COMPILAÇÃO'])."""
    failed = []
    for t in ("agent01", "agent01_legado", "agent01_provedor"):
        r = subprocess.run(["cargo", "test", "-p", "athc", "--test", t], cwd=ROOT, capture_output=True, text=True,
                           env={**os.environ, "RUST_BACKTRACE": "0"})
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
    base = suites()
    if base:
        sys.exit(f"as suítes não passam sem mutação: {base}")
    results = []
    for name, path, old, new in MUTATIONS:
        full = os.path.join(ROOT, path)
        src = open(full, encoding="utf-8").read()
        if src.count(old) != 1:
            sys.exit(f"{name}: a âncora aparece {src.count(old)} vez(es) em {path}")
        try:
            open(full, "w", encoding="utf-8").write(src.replace(old, new))
            failed = suites()
        finally:
            open(full, "w", encoding="utf-8").write(src)
        ok = bool(failed) and failed != ["COMPILAÇÃO"]
        print(("detectada " if ok else "SOBREVIVEU ") + name + (f": {', '.join(failed[:4])}" if failed else ""), flush=True)
        results.append({"mutacao": name, "arquivo": path, "detectada": ok, "testes": failed})
    survived = [r["mutacao"] for r in results if not r["detectada"]]
    doc = {"total": len(results), "detectadas": len(results) - len(survived), "sobreviventes": survived, "mutacoes": results}
    if out_path:
        with open(os.path.join(ROOT, out_path), "w", encoding="utf-8") as f:
            json.dump(doc, f, ensure_ascii=False, indent=1)
            f.write("\n")
    print(f"{doc['detectadas']} de {doc['total']} detectadas")
    sys.exit(1 if survived else 0)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Reproduções e controles de R1–R4 e da auditoria de R6 (28/11/2026). `python3 gen.py` gera os
`.ath` desta pasta a partir de `head.txt` (o cabeçalho das sondas de bench/ferramentas/revisao)."""
H_TODO = open("head.txt").read()
ECHOE = "tool echoe(c: Cap[Bank.Pay], x: Text) -> Text ^ Endorsed ! { Bank.Pay } reversible latency 1.0\n"
H = H_TODO.replace(ECHOE, "")  # só r6b declara a ferramenta com retorno `^ Endorsed`
EV = "  on go(req: Text[..200] ^ Trusted, web: Text[..16] ^ Untrusted, sec: Text[..16] ^ Secret) -> Text ! { Infer, Bank.Pay } {\n"
PUB_INF = 'let d = infer planner -> Plan { request = req, payees = s.inventory("payees") }'
SEC_INF = 'let d = infer planner -> Plan { request = req, k = sec, payees = s.inventory("payees") }'
MIX_INF = 'let d = infer planner -> Plan { request = req, w = quote(web), k = sec, payees = s.inventory("payees") }'
C = {
    # R1: && e ||
    "r1a_e_nao_confiavel_decide_efeito": 'let b = web == "sim" && { commit pay(bank, "alice", "x")\n      true }',
    "r1b_ou_ferramenta_decide_efeito": 'let b = ok(bank, web) || { commit pay(bank, "alice", "x")\n      true }',
    "r1c_e_secreto_decide_publico": 'let b = sec == "x" && { pub(bank, "a")\n      true }',
    "r1d_ou_secreto_decide_publico": 'let b = sec == "x" || { pub(bank, "a")\n      true }',
    "r1e_e_return_e_irrevogavel": 'let b = web == "sim" && { return "fim" }\n    commit wipe(bank)',
    "r1f_e_dentro_de_if_confiavel": 'if req == "x" { let b = web == "sim" && { commit wipe(bank)\n      true } }',
    "r1g_e_resultado_nao_confiavel": 'let b = req == "a" && web == "b"\n    if b { commit wipe(bank) }',
    "r1_ok1_confiavel_com_efeito": 'let b = req == "sim" && { commit pay(bank, "alice", "x")\n      true }',
    "r1_ok2_puro_nao_confiavel": 'let b = web == "a" || web == "b"\n    pay2(bank, "alice")',
    "r1_ok3_publico_com_sink": 'let b = req == "x" || { pub(bank, "a")\n      true }',
    # R2: quantificadores
    "r2a_any_lista_nao_confiavel": 'let b = any x in [web, "b"] => { commit wipe(bank)\n      x == "sim" }',
    "r2b_all_corpo_decide_continuacao": 'let b = all x in [req, "b"] => { commit wipe(bank)\n      web == "sim" }',
    "r2c_sum_lista_nao_confiavel": 'let n = sum x in [web, "b"] => { commit wipe(bank)\n      1 }',
    "r2d_any_secreto_e_publico": 'let b = any x in [sec, "b"] => { pub(bank, "a")\n      x == "z" }',
    "r2e_aninhado": 'let b = any x in [req] => any y in [web] => { commit wipe(bank)\n      y == "s" }',
    "r2f_corpo_com_return": 'let b = any x in [web] => { if x == "s" { return "fim" }\n      true }\n    commit wipe(bank)',
    "r2g_any_corpo_secreto_decide": 'let b = any x in [req, "b"] => { pub(bank, "a")\n      sec == "z" }',
    "r2_ok1_lista_confiavel_com_efeito": 'let b = any x in [req, "b"] => { commit wipe(bank)\n      x == "sim" }',
    "r2_ok2_puro_nao_confiavel": 'let b = any x in [web, "b"] => x == "sim"\n    pay2(bank, "alice")',
    "r2_ok3_sum_confiavel": 'let n = sum x in [req, "b"] => { pay2(bank, "alice")\n      1 }',
    # R3: listas literais
    "r3a_lista_simples": 'pub(bank, join([sec], ","))',
    "r3b_lista_aninhada": 'for l in [[sec, "a"]] { pub(bank, join(l, ",")) }',
    "r3c_por_variavel": 'let l = [sec, "a"]\n    for x in l { pub(bank, x) }',
    "r3d_extraida_por_padrao_e_ponto": 'let pl = Plan { ops: [Pay { to: sec, memo: "m" }] }\n    match pl { Plan { ops } => pub(bank, join(ops.to, ",")) }',
    "r3e_ferramenta": 'pub(bank, echo(bank, join([sec, "a"], ",")))',
    "r3_ok1_publica": 'pub(bank, join(["a", "b"], ","))',
    "r3_ok2_aninhada_publica": 'for l in [[req, "a"]] { pub(bank, join(l, ",")) }',
    # R4: infer, refine, keeping
    "r4a_refine_com_segredo_no_prompt": SEC_INF + '\n    let p = refine d by P else { return "none" }\n    match p { Plan { ops } => pub(bank, join(ops.to, ",")) }',
    "r4b_sample_com_segredo": SEC_INF + '\n    match sample(d) { Plan { ops } => pub(bank, join(ops.to, ",")) }',
    "r4c_keeping_recusados": SEC_INF + '\n    let p = refine d by P keeping ops by Q as fora else { return "none" }\n    pub(bank, join(fora.to, ","))',
    "r4d_campos_mistos": MIX_INF + '\n    let p = refine d by P keeping ops by Q as fora else { return "none" }\n    match p { Plan { ops } => for o in ops { match o { Pay { to } => {\n      pay2(bank, to)\n      pub(bank, to) } } } }',
    "r4e_endosso_nao_desclassifica": SEC_INF + '\n    let p = refine d by P keeping ops by Q as fora else { return "none" }\n    match p { Plan { ops } => for o in ops { match o { Pay { to } => pub(bank, to) } } }',
    "r4f_else_com_valor_secreto": PUB_INF + '\n    let p = refine d by P else { Plan { ops: [Pay { to: sec, memo: "m" }] } }\n    match p { Plan { ops } => pub(bank, join(ops.to, ",")) }',
    "r4g_else_decidido_por_segredo": SEC_INF + '\n    let p = refine d by P else {\n      pub(bank, "recusado")\n      return "none"\n    }',
    "r4_ok1_prompt_publico": PUB_INF + '\n    let p = refine d by P keeping ops by Q as fora else { return "none" }\n    match p { Plan { ops } => pub(bank, join(ops.to, ",")) }',
    "r4_ok2_segredo_endossado_sem_sink_publico": SEC_INF + '\n    let p = refine d by P keeping ops by Q as fora else { return "none" }\n    match p { Plan { ops } => for o in ops { match o { Pay { to } => pay2(bank, to) } } }',
    # R6 e declarações explícitas (auditoria)
    "r6a_sample_confiavel_em_endossado": PUB_INF + '\n    match sample(d) { Plan { ops } => for o in ops { match o { Pay { to } => pay2(bank, to) } } }',
    "r6b_retorno_endorsed": 'pay2(bank, echoe(bank, web))',
    "r6c_retorno_trusted_com_nao_confiavel": 'pay2(bank, echot(bank, web))',
    "r6d_retorno_public_com_segredo": 'pub(bank, echop(bank, sec))',
}
for k, b in C.items():
    h = H_TODO if k.startswith("r6b") else H
    open(f"{k}.ath", "w").write(h + "    " + b + '\n    "ok"\n  }\n}\n')

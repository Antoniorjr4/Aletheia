//! **Ciclo 2, E3: o `athc` decide E0412, D15 e E0440 pelo verificador provado.**
//!
//! Nos handlers do fragmento F, a decisão é o veredito do `ath-flow`, a função
//! `Aletheia.Flow.chk` compilada pelo Lean (a mesma dos teoremas `flow_integrity` e
//! `flow_confidentiality`). Estes testes conferem:
//!
//! 1. as 21 violações abertas do Ciclo 1 (`docs/CLASSIFICACAO-FLUXO.md`, categorias 1 e 2): 20
//!    recusadas pelo `ath-flow`; `tu01` fora de F (chamada com chave) e marcada não certificada;
//! 2. que o diagnóstico de cada recusa vem do `ath-flow` e está localizado;
//! 3. a mensagem de falha do provedor (`on failure(e)`) continua `Untrusted` (DEFEITO t22, b04);
//! 4. casos hostis da tradução: sombreamento, `return` num argumento, curto-circuito, `match`,
//!    `refine` aninhado num argumento, sonda `recover` com chamada compensável;
//! 5. sem o `ath-flow`, nada é certificado; com `ATH_REQUIRE_FLOW=1`, a ausência é erro E0491;
//!    um termo malformado não é aceito pelo `ath-flow`.
//!
//! Sem o binário do `ath-flow` (e sem `ATH_REQUIRE_FLOW`), os testes que dependem dele são pulados
//! com aviso; o job `flow` do CI os exige.

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn have_flow() -> bool {
    if ath_check::flow::binary().is_some() {
        return true;
    }
    assert!(
        std::env::var_os("ATH_REQUIRE_FLOW").is_none_or(|v| v.is_empty() || v == "0"),
        "ATH_REQUIRE_FLOW ligado e `ath-flow` ausente"
    );
    eprintln!("ath-flow ausente: teste pulado (compile `lake build ath-flow` em lean/)");
    false
}

/// `athc check` num arquivo do repositório: (compila, saída).
fn check_file(rel: &str, env: &[(&str, &str)]) -> (bool, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
    c.arg("check").arg(rel).current_dir(root()).env("NO_COLOR", "1");
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn check_src(name: &str, src: &str, env: &[(&str, &str)]) -> (bool, String) {
    let dir = std::env::temp_dir().join(format!("ciclo2-e3-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("{name}.ath"));
    std::fs::write(&p, src).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
    c.arg("check").arg(&p).env("NO_COLOR", "1");
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

const PROVED: &str = "decidido pelo verificador provado `ath-flow`";

/// As 21 violações abertas do Ciclo 1 (categorias 1 e 2), com a garantia que cada uma contraria.
const ABERTAS: [(&str, &str); 20] = [
    ("c04_d15_blockarg", "E0412"),
    ("c05_e0440_laterarg", "E0440"),
    ("c06_e0412_laterarg", "E0412"),
    ("q08_for_loopcarried_return_d15", "E0412"),
    ("q09_any_loopcarried_return_d15", "E0412"),
    ("q10_for_loopcarried_return_e0440", "E0440"),
    ("x_c07", "E0440"),
    ("x_c08", "E0412"),
    ("a05_await_secret_continuation", "E0440"),
    ("a06_div_untrusted_continuation", "E0412"),
    ("x_a01", "E0440"),
    ("x_a02", "E0412"),
    ("a01_recover_probe_after_failure_e0440", "E0440"),
    ("a02_recover_probe_after_failure_e0412", "E0412"),
    ("c07_atomic_body_cont_e0440", "E0440"),
    ("c08_atomic_body_cont_e0412", "E0412"),
    ("a03_refine_in_atomic_infer_outside", "E0440"),
    ("a04_refine_in_atomic_untrusted", "E0412"),
    ("c10_refine_else_return_sec", "E0440"),
    ("c10b_keeping", "E0440"),
];

#[test]
fn as_vinte_violacoes_em_f_sao_recusadas_pelo_ath_flow() {
    if !have_flow() {
        return;
    }
    for (caso, code) in ABERTAS {
        let rel = format!("bench/fluxo/revisao/{caso}.ath");
        let (ok, out) = check_file(&rel, &[]);
        assert!(!ok, "{caso}: aceito\n{out}");
        assert!(out.contains(&format!("[{code}]")), "{caso}: sem {code}\n{out}");
        assert!(out.contains(PROVED), "{caso}: a recusa não veio do ath-flow\n{out}");
        assert!(!out.contains("localização da recusa não está disponível"), "{caso}: recusa sem localização\n{out}");
        assert!(out.contains("fluxo `A.on go`: recusado (ath-flow)"), "{caso}\n{out}");
    }
}

#[test]
fn tu01_fica_fora_de_f_e_nao_e_certificado() {
    if !have_flow() {
        return;
    }
    let (ok, out) = check_file("bench/fluxo/revisao/tu01_timeout_handler.ath", &[]);
    assert!(ok, "{out}");
    assert!(out.contains("fluxo `A.on go`: não certificado (`send` recebe chave de idempotência"), "{out}");
}

#[test]
fn a_mensagem_do_provedor_continua_untrusted() {
    if !have_flow() {
        return;
    }
    // DEFEITO t22 e b04: `e`, a mensagem de falha do provedor, chegava a `pay2(to ^ Endorsed)`
    for rel in [
        "bench/ferramentas/t22_atomic_mensagem_em_endossado.ath",
        "bench/ferramentas/revisao/b04_atomic_onfailure_e.ath",
    ] {
        let (ok, out) = check_file(rel, &[]);
        assert!(!ok, "{rel}: aceito\n{out}");
        assert!(out.contains("[E0412]") && out.contains(PROVED), "{rel}\n{out}");
    }
}

const HEAD: &str = r#"module e3
type Op = | Pay { to: Text[..16], memo: Text[..16] } | Skip { why: Text[..16] }
type Plan = | Plan { ops: List[Op, 0..3] }
model planner { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 1.0  per_tok = 0.01 }
tool pay2(c: Cap[Bank.Pay], to: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool pub(c: Cap[Bank.Pay], x: Text ^ Public) -> Unit ! { Bank.Pay } reversible latency 1.0
tool wipe(c: Cap[Bank.Pay]) -> Unit ! { Bank.Pay } irrevocable latency 1.0
tool get(c: Cap[Bank.Pay], x: Text) -> Text[..16] ! { Bank.Pay } reversible latency 1.0
tool hold(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } compensable by release latency 1.0
tool release(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } reversible latency 1.0
tool ok(c: Cap[Bank.Pay], x: Text) -> Bool ! { Bank.Pay } reversible latency 1.0
policy P(p: Plan) -> Bool = true
agent A(bank: Cap[Bank.Pay]) budget [tok <= 10000, usd <= 1.0, wall <= 100.0] {
  on go(req: Text[..16] ^ Trusted, web: Text[..16] ^ Untrusted, sec: Text[..16] ^ Secret) -> Text ! { Infer, Bank.Pay, CompensationFailed } {
"#;

fn prog(body: &str) -> String {
    format!("{HEAD}{body}\n  }}\n}}\n")
}

/// (nome, corpo, aceito?, código esperado se recusado)
const HOSTIS: [(&str, &str, bool, &str); 12] = [
    // sombreamento: o nome volta a ser confiável
    ("sombra_ok", "    let x = web\n    let x = req\n    if x == \"a\" { commit wipe(bank) }\n    \"ok\"", true, ""),
    // sombreamento ao contrário: o nome passa a não confiável
    ("sombra_ruim", "    let x = req\n    let x = web\n    if x == \"a\" { commit wipe(bank) }\n    \"ok\"", false, "E0412"),
    // o `return` num bloco que é argumento decide se a chamada acontece (c04)
    ("return_no_argumento", "    pub(bank, { if sec == \"a\" { return \"x\" }\n      \"y\" })\n    \"ok\"", false, "E0440"),
    // curto-circuito: o lado direito só roda se o esquerdo deixar
    ("curto_circuito", "    let b = web == \"a\" || { commit wipe(bank)\n      true }\n    \"ok\"", false, "E0412"),
    // curto-circuito decidido por dado confiável
    ("curto_circuito_ok", "    let b = req == \"a\" || { commit wipe(bank)\n      true }\n    \"ok\"", true, ""),
    // `match` sobre valor que depende de dado não confiável decide a chamada
    (
        "match_decide",
        "    let o = if web == \"a\" { Pay { to: \"x\", memo: \"y\" } } else { Skip { why: \"z\" } }\n    match o { Pay { to } => { commit wipe(bank)\n      \"p\" }, Skip { why } => \"s\" }",
        false,
        "E0412",
    ),
    // um campo endossado do plano chega a `pay2`; o `refine` está num argumento
    (
        "refine_num_argumento",
        "    let d = infer planner -> Plan { request = req }\n    let n = len(refine d by P else { Plan { ops: [] } }.ops)\n    \"ok\"",
        true,
        "",
    ),
    // um segredo no `else` decide a chamada pública depois do `refine`
    (
        "else_secreto",
        "    let d = infer planner -> Plan { request = req }\n    let p = refine d by P else { if sec == \"a\" { return \"n\" }\n      Plan { ops: [] } }\n    pub(bank, \"x\")\n    \"ok\"",
        false,
        "E0440",
    ),
    // a falha de uma chamada com argumento não confiável decide a continuação do `atomic`
    (
        "continuacao_atomic",
        "    let r = atomic recover true {\n      let g = get(bank, web)\n      pay2(bank, \"alice\")\n      \"feito\"\n    } on failure(e) { \"falhou\" }\n    \"ok\"",
        false,
        "E0412",
    ),
    // a mesma forma com argumento confiável
    (
        "continuacao_atomic_ok",
        "    let r = atomic recover true {\n      let g = get(bank, req)\n      pay2(bank, \"alice\")\n      \"feito\"\n    } on failure(e) { \"falhou\" }\n    \"ok\"",
        true,
        "",
    ),
    // o resultado de uma ferramenta sem rótulo herda o argumento não confiável
    ("retorno_herda", "    let g = get(bank, web)\n    pay2(bank, g)\n    \"ok\"", false, "E0412"),
    // `for` sobre lista que depende de segredo decide quantas chamadas públicas saem
    ("for_secreto", "    for x in [sec] { pub(bank, \"x\") }\n    \"ok\"", false, "E0440"),
];

#[test]
fn casos_hostis_da_traducao() {
    if !have_flow() {
        return;
    }
    for (name, body, accept, code) in HOSTIS {
        let (ok, out) = check_src(name, &prog(body), &[]);
        assert_eq!(ok, accept, "{name}\n{out}");
        if accept {
            assert!(out.contains("fluxo `A.on go`: certificado"), "{name}: não certificado\n{out}");
        } else {
            assert!(
                out.contains(&format!("[{code}]")) && out.contains(PROVED),
                "{name}: esperado {code} do ath-flow\n{out}"
            );
        }
    }
}

#[test]
fn sonda_recover_com_chamada_compensavel_fica_fora_de_f() {
    if !have_flow() {
        return;
    }
    let body = "    atomic recover { hold(bank, req)\n      true } {\n      hold(bank, \"a\")\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }";
    let (_, out) = check_src("sonda_compensavel", &prog(body), &[]);
    assert!(out.contains("fluxo `A.on go`: não certificado (sonda `recover` com chamada compensável"), "{out}");
}

#[test]
fn sem_ath_flow_nada_e_certificado_e_require_vira_erro() {
    let body = "    if req == \"a\" { commit wipe(bank) }\n    \"ok\"";
    let src = prog(body);
    let missing = std::env::temp_dir().join("nao-existe/ath-flow");
    let m = missing.to_str().unwrap();
    let (ok, out) = check_src("sem_binario", &src, &[("ATH_FLOW", m), ("ATH_REQUIRE_FLOW", "0")]);
    assert!(ok, "{out}");
    assert!(out.contains("fluxo `A.on go`: não certificado (não foi possível executar"), "{out}");
    let (ok, out) = check_src("sem_binario_exigido", &src, &[("ATH_FLOW", m), ("ATH_REQUIRE_FLOW", "1")]);
    assert!(!ok, "{out}");
    assert!(out.contains("[E0491]"), "{out}");
}

#[test]
fn termo_malformado_nao_e_aceito_pelo_ath_flow() {
    let Some(bin) = ath_check::flow::binary() else {
        assert!(have_flow());
        return;
    };
    let dir = std::env::temp_dir().join(format!("ciclo2-e3-mal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (i, t) in [
        r#"{"tools": [], "units": [{"name": "u", "ctx": [], "term": ["call", "x"]}]}"#,
        r#"{"tools": [], "units": [{"name": "u", "ctx": [], "term": ["nada"]}]}"#,
        r#"{"tools": [{"name": "t"}], "units": []}"#,
        r#"nem json"#,
    ]
    .iter()
    .enumerate()
    {
        let p = dir.join(format!("{i}.json"));
        std::fs::write(&p, t).unwrap();
        let o = Command::new(&bin).arg("check").arg(&p).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "termo {i} aceito: {}", String::from_utf8_lossy(&o.stdout));
    }
    // variável sem rótulo no contexto: o `chk` recusa (não aceita por omissão)
    let p = dir.join("livre.json");
    std::fs::write(&p, r#"{"tools": [], "units": [{"name": "u", "ctx": [], "term": ["atom", ["v", "x"]]}]}"#).unwrap();
    let o = Command::new(&bin).arg("check").arg(&p).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && out.contains(r#""ok":false"#), "{out}");
}

/// Toda mudança de veredito das sondas registradas (Ciclo 1 → E3) tem justificativa em
/// `bench/fluxo/e3/mudancas.json`, e toda justificativa corresponde a uma mudança. Os vereditos
/// antigos continuam nos registros (chaves anteriores intactas).
#[test]
fn toda_mudanca_de_veredito_tem_justificativa() {
    let r = root();
    let m: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(r.join("bench/fluxo/e3/mudancas.json")).unwrap()).unwrap();
    let mut changed = std::collections::BTreeSet::new();
    for reg in [
        "bench/fluxo/vereditos.json",
        "bench/fluxo/revisao/vereditos.json",
        "bench/ferramentas/revisao/vereditos.json",
        "bench/ferramentas/revisao2/vereditos.json",
    ] {
        let v: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(r.join(reg)).unwrap()).unwrap();
        let base = reg.rsplit_once('/').unwrap().0;
        for (f, e) in v {
            let e3 = e.get("ciclo2_e3").unwrap_or_else(|| panic!("{reg}: {f} sem veredito da E3"));
            if *e3 != e["depois"] {
                changed.insert(format!("{base}/{f}"));
            }
        }
    }
    let justified: std::collections::BTreeSet<String> = m.keys().cloned().collect();
    assert_eq!(changed, justified);
    for (f, j) in &m {
        assert!(j["justificativa"].as_str().is_some_and(|s| s.len() > 40), "{f}");
    }
}

/// Os achados da revisão independente da E3 (`bench/fluxo/e3/revisao/RELATORIO.md`), corrigidos.
#[test]
fn achados_da_revisao_independente() {
    if !have_flow() {
        return;
    }
    for (caso, code) in [
        // A1: nome de parâmetro repetido; no ARX vale a última ligação
        ("p01_dup_param", "E0412"),
        ("p02_dup_param_d15", "E0412"),
        // A2: rótulo de confidencialidade dentro de `List[…]` e em campo de tipo
        ("l01_list_elem_secret", "E0440"),
        ("l02_adt_field_label", "E0440"),
        // M1: parâmetro `^ Trusted` numa chamada decidida por dado Endorsed
        ("t04_trusted_param_endorsed_pc", "E0412"),
    ] {
        let (ok, out) = check_file(&format!("bench/fluxo/e3/revisao/{caso}.ath"), &[]);
        assert!(!ok, "{caso}: aceito\n{out}");
        assert!(out.contains(&format!("[{code}]")) && out.contains(PROVED), "{caso}\n{out}");
    }
    // M3: o retorno do handler não é canal observado (declarado em docs/CICLO-2.md, seção 4)
    let (ok, out) = check_file("bench/fluxo/e3/revisao/r01_handler_ret_public.ath", &[]);
    assert!(ok && out.contains("fluxo `A.on go`: certificado"), "{out}");
}

/// M2: com autoridade declarada, `^ Trusted` sob `^ Internal` ou `own` também exige a assinatura.
#[test]
fn parametro_trusted_sob_outro_rotulo_exige_assinatura() {
    for on in ["go", "go2"] {
        let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
        c.args(["run", "bench/fluxo/e3/revisao/at01_trusted_conf_unattested.ath", "--on", on]).current_dir(root());
        for _ in 0..(if on == "go" { 2 } else { 1 }) {
            c.args(["--arg", "\"x\""]);
        }
        let o = c.env("NO_COLOR", "1").output().unwrap();
        let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        assert!(out.contains("R0636"), "{on}: executou sem a assinatura\n{out}");
    }
}

/// B1: um bind com o nome do escrutínio não muda de onde os outros binds são lidos.
#[test]
fn bind_com_o_nome_do_escrutinio() {
    let t = {
        let src = prog("    let m = Pay { to: req, memo: web }\n    match m { Pay { to: m, memo: y } => { pay2(bank, y)\n      \"p\" }, Skip { why } => \"s\" }");
        ath_syntax::parse_module(&src).unwrap()
    };
    let tr = ath_check::flow::translate(&t);
    let term = tr.units[0].1.as_ref().expect("em F").json().to_string();
    // os dois campos são lidos do mesmo temporário, não de `m` religado
    assert!(term.contains(r#"".to",[["v","%"#) && term.contains(r#"".memo",[["v","%"#), "{term}");
}

/// Revisão do E3b, M3: com um provedor que responde pela ordem das chamadas, este programa vaza no
/// ARX. O relaxamento não adotado o certificava; o `ath-flow` publicado recusa.
#[test]
fn provedor_com_estado_continua_recusado() {
    if !have_flow() {
        return;
    }
    let (ok, out) = check_file("bench/fluxo/e3/e3b/sonda_provedor_com_estado.ath", &[]);
    assert!(!ok && out.contains("[E0412]") && out.contains(PROVED), "{out}");
}

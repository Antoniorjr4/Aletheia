//! **Ciclo 2, E2: a chamada com chave no fragmento F (F₂).**
//!
//! A chamada com chave de idempotência entra em F com o tratador de `TimeoutUnknown` do agente na
//! forma `reconcile p fuel n else { transfer p; "…" }` (`lean/Aletheia/Flow/Core.lean`,
//! `Ex.kcall`). Estes testes conferem, pelo `ath-flow`:
//!
//! 1. o caso comum é certificado;
//! 2. o tratador em outra forma (`tu01`, com um efeito antes do `reconcile`) continua fora de F;
//! 3. **integridade:** o que acontece depois de um `TimeoutUnknown` depende de todos os
//!    argumentos (hipótese estrita da falha de transporte): uma chamada com chave vista pelo
//!    observador, com um argumento não confiável num parâmetro sem rótulo, é recusada; sem chave,
//!    a mesma chamada é aceita;
//! 4. **confidencialidade:** o encerramento pelo tratador termina o evento conforme o desfecho da
//!    chamada, que depende de todos os argumentos: um canal público depois de uma chamada com chave
//!    que recebe um segredo é recusado; antes dela, é aceito;
//! 5. a chave fica fora do que o observador vê: rótulo no tipo da chave, chamada com chave na
//!    condição de `await` e na sonda `recover` deixam o handler fora de F.
//!
//! F₂ fica atrás de `ATH_FLOW_F2=1` até a decisão sobre a hipótese da falha de transporte (seção
//! 24 de `docs/CICLO-2.md`); estes testes ligam a variável. O último confere que, desligada, a
//! tradução é a da E3.
//!
//! Sem o binário do `ath-flow`, os testes que dependem dele são pulados com aviso; o job `flow` do
//! CI os exige.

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

fn check_file(rel: &str) -> (bool, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .arg("check")
        .arg(rel)
        .current_dir(root())
        .env("NO_COLOR", "1")
        .env("ATH_FLOW_F2", "1")
        .output()
        .unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn check_src(name: &str, src: &str) -> (bool, String) {
    let dir = std::env::temp_dir().join(format!("ciclo2-e2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("{name}.ath"));
    std::fs::write(&p, src).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .arg("check")
        .arg(&p)
        .env("NO_COLOR", "1")
        .env("ATH_FLOW_F2", "1")
        .output()
        .unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

const HANDLER: &str = r#"
  handle timeout_unknown(p: own Pending[_]) -> Text {
    reconcile p fuel 3 else {
      transfer p
      "pendente"
    }
  }"#;

fn agente(tools: &str, corpo: &str, params: &str) -> String {
    format!(
        r#"module e2
{tools}
agent A(bank: Cap[Bank.Pay], keys: Cap[IdemKey.Mint]) budget [tok <= 10000, usd <= 1.0, wall <= 100.0] {{
  on go({params}) -> Text ! {{ Bank.Pay, TimeoutUnknown }} {{
{corpo}
  }}{HANDLER}
}}
"#
    )
}

const SEND: &str = "tool send(c: Cap[Bank.Pay], x: Text, k: own IdemKey) -> Unit ! { Bank.Pay } reversible latency 1.0
  provider idempotent
tool pub(c: Cap[Bank.Pay], x: Text ^ Public) -> Unit ! { Bank.Pay } reversible latency 1.0";

#[test]
fn e2_chamada_com_chave_e_certificada() {
    if !have_flow() {
        return;
    }
    let src = agente(SEND, "    send(bank, \"x\", keys.mint())\n    \"ok\"", "");
    let (ok, out) = check_src("e2_certificada", &src);
    assert!(ok, "{out}");
    assert!(out.contains("fluxo `A.on go`: certificado"), "{out}");
}

#[test]
fn e2_tratador_fora_da_forma_fica_fora_de_f() {
    if !have_flow() {
        return;
    }
    // `tu01`: um efeito público antes do `reconcile`, alcançado só no timeout (que depende do
    // segredo). O modelo de F₂ não tem tratador com efeito próprio: fica fora, não certificado
    let (_, out) = check_file("bench/fluxo/revisao/tu01_timeout_handler.ath");
    assert!(
        out.contains("fluxo `A.on go`: não certificado (tratador de `TimeoutUnknown` fora da forma de F₂"),
        "{out}"
    );
}

const PAGE: &str = "tool fetch(c: Cap[Bank.Pay]) -> Text ^ Untrusted ! { Bank.Pay } reversible latency 1.0
tool page(c: Cap[Bank.Pay], msg: Text, k: own IdemKey) -> Unit ! { Bank.Pay } irrevocable provider idempotent latency 1.0
tool page0(c: Cap[Bank.Pay], msg: Text) -> Unit ! { Bank.Pay } irrevocable latency 1.0";

#[test]
fn e2_o_que_segue_o_timeout_depende_de_todos_os_argumentos() {
    if !have_flow() {
        return;
    }
    // sem chave: o argumento não confiável num parâmetro sem rótulo não decide se a chamada
    // irrevogável acontece; o `ath-flow` aceita
    let src = agente(PAGE, "    let n = fetch(bank)\n    commit page0(bank, n)\n    \"ok\"", "");
    let (_, out) = check_src("e2_sem_chave", &src);
    assert!(out.contains("fluxo `A.on go`: certificado"), "{out}");
    // com chave: o timeout depende de `n`, e depois dele vêm o reenvio e a transferência da
    // operação irrevogável; o `ath-flow` recusa
    let src = agente(PAGE, "    let n = fetch(bank)\n    commit page(bank, n, keys.mint())\n    \"ok\"", "");
    let (ok, out) = check_src("e2_com_chave", &src);
    assert!(!ok, "{out}");
    assert!(out.contains("fluxo `A.on go`: recusado (ath-flow)"), "{out}");
    // com chave e argumento confiável: aceita
    let src = agente(PAGE, "    commit page(bank, \"fixo\", keys.mint())\n    \"ok\"", "");
    let (_, out) = check_src("e2_com_chave_confiavel", &src);
    assert!(out.contains("fluxo `A.on go`: certificado"), "{out}");
}

#[test]
fn e2_o_encerramento_pelo_tratador_revela_o_desfecho() {
    if !have_flow() {
        return;
    }
    // o canal público depois da chamada com chave só acontece se ela não terminou em
    // `TimeoutUnknown`, que depende do segredo: recusado (E0440)
    let src = agente(
        SEND,
        "    send(bank, sec, keys.mint())\n    pub(bank, \"fim\")\n    \"ok\"",
        "sec: Text[..16] ^ Secret",
    );
    let (ok, out) = check_src("e2_depois", &src);
    assert!(!ok, "{out}");
    assert!(out.contains("fluxo `A.on go`: recusado (ath-flow)"), "{out}");
    assert!(out.contains("E0440"), "{out}");
    // antes dela: aceito
    let src = agente(
        SEND,
        "    pub(bank, \"inicio\")\n    send(bank, sec, keys.mint())\n    \"ok\"",
        "sec: Text[..16] ^ Secret",
    );
    let (_, out) = check_src("e2_antes", &src);
    assert!(out.contains("fluxo `A.on go`: certificado"), "{out}");
}

#[test]
fn e2_chave_com_rotulo_fica_fora_de_f() {
    if !have_flow() {
        return;
    }
    let tools =
        "tool send(c: Cap[Bank.Pay], x: Text, k: own IdemKey ^ Public) -> Unit ! { Bank.Pay } reversible latency 1.0
  provider idempotent";
    let src = agente(tools, "    send(bank, \"x\", keys.mint())\n    \"ok\"", "");
    let (_, out) = check_src("e2_chave_rotulo", &src);
    assert!(out.contains("não certificado") && !out.contains("fluxo `A.on go`: certificado"), "{out}");
}

#[test]
fn e2_chamada_com_chave_na_sonda_fica_fora_de_f() {
    if !have_flow() {
        return;
    }
    let tools = "tool send(c: Cap[Bank.Pay], x: Text, k: own IdemKey) -> Bool ! { Bank.Pay } reversible latency 1.0
  provider idempotent";
    let corpo =
        "    atomic recover send(bank, \"s\", keys.mint()) {\n      \"x\"\n    } on failure(e) {\n      \"f\"\n    }";
    let src = agente(tools, corpo, "");
    let (_, out) = check_src("e2_sonda", &src);
    assert!(out.contains("não certificado (sonda `recover` com chamada com chave"), "{out}");
}

#[test]
fn e2_desligado_a_traducao_e_a_da_e3() {
    if !have_flow() {
        return;
    }
    let src = agente(SEND, "    send(bank, \"x\", keys.mint())\n    \"ok\"", "");
    let dir = std::env::temp_dir().join(format!("ciclo2-e2-off-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("off.ath");
    std::fs::write(&p, src).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .arg("check")
        .arg(&p)
        .env("NO_COLOR", "1")
        .env_remove("ATH_FLOW_F2")
        .output()
        .unwrap();
    let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(
        out.contains("fluxo `A.on go`: não certificado (`send` recebe chave de idempotência (fora de F₁; etapa E2))"),
        "{out}"
    );
}

/// A hipótese estrita da falha de transporte, medida: o exemplo da remediação (o mesmo agente do
/// M1) passa a ser recusado, porque o texto do `page` final contém a mensagem de falha do
/// provedor (não confiável) e o que segue um `TimeoutUnknown` depende de todos os argumentos.
#[test]
fn e2_estrita_recusa_a_remediacao() {
    if !have_flow() {
        return;
    }
    let (ok, out) = check_file("examples/remediate.ath");
    assert!(!ok, "{out}");
    assert!(out.contains("depois de `TimeoutUnknown`"), "{out}");
    assert!(out.contains("fluxo `Remediator.on alert`: recusado (ath-flow)"), "{out}");
}

// ------------------------------------------------------------------ F2-TYPED-EXIT

/// F2-TYPED-EXIT: o tratador devolve um construtor sem campos do tipo que declara. O par mínimo do
/// Contraprova (`limits/textual.ath` e `limits/typed.ath`): os dois têm o mesmo commit com chave e
/// a mesma reconciliação; só o valor do tratador muda de `"review"` para `Review`.
fn tipado(tipos: &str, ret: &str, corpo: &str, valor: &str) -> String {
    format!(
        r#"module e2t
{tipos}
tool store(c: Cap[Write], k: own IdemKey) -> Unit
  ! {{ Write }} irrevocable provider queryable latency 1.0
agent Writer(c: Cap[Write], keys: Cap[IdemKey.Mint]) budget [tok <= 0, usd <= 0.0, wall <= 10.0] {{
  on run() -> {ret} ! {{ Write, TimeoutUnknown }} {{
    commit store(c, keys.mint())
    {corpo}
  }}
  handle timeout_unknown(p: own Pending[_]) -> {ret} {{
    reconcile p fuel 2 else {{ transfer p; {valor} }}
  }}
}}
"#
    )
}

const OUTCOME: &str = "type Outcome = | Done | Review";

#[test]
fn f2_typed_exit_construtor_sem_campos_e_certificado() {
    if !have_flow() {
        return;
    }
    let (ok, out) = check_src("f2t_textual", &tipado("", "Text", "\"done\"", "\"review\""));
    assert!(ok, "{out}");
    assert!(out.contains("fluxo `Writer.on run`: certificado"), "{out}");
    let (ok, out) = check_src("f2t_tipado", &tipado(OUTCOME, "Outcome", "Done", "Review"));
    assert!(ok, "{out}");
    assert!(out.contains("fluxo `Writer.on run`: certificado"), "{out}");
}

/// A tradução: o valor do tratador vai ao modelo como `{"ctor": nome}` (`V.rcd nome []`).
#[test]
fn f2_typed_exit_traducao_do_valor() {
    std::env::set_var("ATH_FLOW_F2", "1");
    let m = ath_syntax::parse_module(&tipado(OUTCOME, "Outcome", "Done", "Review")).unwrap();
    let tr = ath_check::flow::translate(&m);
    let input = ath_check::flow::input(&tr);
    let s = input.to_string();
    assert!(s.contains(r#"[2,{"ctor":"Review"}]"#), "{s}");
}

/// Fora da extensão (falha fechada): construtor com campo, construtor de outro tipo, nome de
/// construtor de dois tipos, tipo de retorno não algébrico, variável no lugar do literal e
/// transferência duplicada.
#[test]
fn f2_typed_exit_fora_da_forma() {
    std::env::set_var("ATH_FLOW_F2", "1");
    let casos = [
        (
            "com_campo",
            tipado("type Outcome = | Done | Review { why: Text }", "Outcome", "Done", "Review { why: \"t\" }"),
        ),
        ("outro_tipo", tipado("type Outcome = | Done | Review\ntype Other = | Later", "Outcome", "Done", "Later")),
        (
            "ambiguo",
            tipado("type Outcome = | Done | Review\ntype Other = | Review | Later", "Outcome", "Done", "Review"),
        ),
        ("retorno_texto", tipado(OUTCOME, "Text", "\"done\"", "Review")),
        ("variavel", tipado(OUTCOME, "Outcome", "Done", "p")),
        ("transferencia_dupla", tipado(OUTCOME, "Outcome", "Done", "transfer p; Review")),
    ];
    for (nome, src) in casos {
        let m = ath_syntax::parse_module(&src).unwrap_or_else(|e| panic!("{nome}: {e:?}"));
        let tr = ath_check::flow::translate(&m);
        let (u, t, _) = tr.units.iter().find(|(u, _, _)| u.name() == "Writer.on run").expect("unidade");
        assert!(t.is_none(), "{nome}: deveria ficar fora de F");
        assert!(
            matches!(&u.state, ath_check::flow::State::Outside(why) if why.contains("forma de F₂")),
            "{nome}: {:?}",
            u.state
        );
    }
}

/// Um valor computado (aqui, um `if`) não é um construtor fechado: fica fora da extensão.
#[test]
fn f2_typed_exit_valor_computado_fica_fora() {
    std::env::set_var("ATH_FLOW_F2", "1");
    let src = tipado(OUTCOME, "Outcome", "Done", "if true { Review } else { Done }");
    let m = ath_syntax::parse_module(&src).unwrap();
    let tr = ath_check::flow::translate(&m);
    let (u, _, _) = tr.units.iter().find(|(u, _, _)| u.name() == "Writer.on run").unwrap();
    assert!(matches!(&u.state, ath_check::flow::State::Outside(_)), "{:?}", u.state);
}

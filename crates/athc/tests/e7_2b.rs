//! E7.2b: a linha CEE-S do `athc check`, a saída de um programa rejeitado sem ambiguidade e os
//! caminhos de teste que não podem contornar as validações do perfil certificado.

use std::path::{Path, PathBuf};
use std::process::Command;

const RAIZ: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const AGORA: &str = "1796000000";

fn raiz(p: &str) -> String {
    format!("{RAIZ}/{p}")
}

fn check(prog: &str, manifesto: &str) -> (bool, String) {
    let chave = std::fs::read_to_string(raiz("cee/referencia/operador-teste.pub")).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .args(["check", prog, "--cee-k", &raiz("cee/referencia/K.json"), "--cee-pi", &raiz("cee/referencia/Pi.json")])
        .args(["--cee-manifesto", manifesto, "--cee-chave", chave.trim(), "--cee-agora", AGORA])
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}

fn tmp(nome: &str, conteudo: &[u8]) -> PathBuf {
    let d = std::env::temp_dir().join(format!("athc-e7-2b-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(nome);
    std::fs::write(&p, conteudo).unwrap();
    p
}

#[test]
fn cee_s_certifica_a_tesouraria_e_diz_que_nao_e_execucao() {
    let (ok, out) = check(&raiz("examples/rc5/treasury.ath"), &raiz("cee/referencia/manifestos/rc5.json"));
    assert!(ok, "{out}");
    assert!(out.contains("✓ cee `refund` compensação de `pay` `POST /v1/refunds` → bank.refund.create"), "{out}");
    assert!(out.contains("resultado: programa aceito pelo verificador convencional · CEE-S certificada"), "{out}");
    assert!(out.contains("não é certificação de execução"), "{out}");
}

/// X1 pelo CLI: a leitura religada ao estorno. O arquivo histórico não é tocado: a variante é
/// escrita num diretório temporário.
#[test]
fn cee_s_recusa_x1_e_sai_com_erro() {
    let src = std::fs::read_to_string(raiz("examples/agent01/cobranca.ath")).unwrap().replace(
        "customer_note = \"GET /v1/customers/{customer} -> description\"",
        "customer_note = \"POST /v1/refunds -> id\"",
    );
    let p = tmp("x1.ath", src.as_bytes());
    let (ok, out) = check(p.to_str().unwrap(), &raiz("cee/referencia/manifestos/agent01.json"));
    assert!(!ok, "{out}");
    assert!(out.contains("! cee `customer_note` principal `POST /v1/refunds`: nenhuma entrada de Π contém"), "{out}");
    assert!(out.contains("programa aceito pelo verificador convencional · CEE-S não certificada"), "{out}");
}

#[test]
fn cee_s_recusa_manifesto_adulterado_ou_de_outra_familia() {
    let m =
        std::fs::read_to_string(raiz("cee/referencia/manifestos/rc5.json")).unwrap().replace("\"seq\":1", "\"seq\":2");
    let p = tmp("adulterado.json", m.as_bytes());
    let (ok, out) = check(&raiz("examples/rc5/treasury.ath"), p.to_str().unwrap());
    assert!(!ok && out.contains("CEE-S: não avaliada: assinatura do manifesto inválida"), "{out}");
    let (ok, out) = check(&raiz("examples/rc5/treasury.ath"), &raiz("cee/referencia/manifestos/agent01.json"));
    assert!(!ok && out.contains("o manifesto não dá domínio a esta ligação"), "{out}");
}

/// A saída ambígua (5ª diretriz): num programa rejeitado, `fluxo …: certificado` não pode ser lido
/// como aprovação. A linha de fluxo continua no formato medido pelo corpus; a nota vem antes.
#[test]
fn programa_rejeitado_nao_parece_aprovado() {
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .args(["check", &raiz("bench/agentdojo/banking.ath")])
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(!o.status.success());
    let rej = out.find("rejeitado:").expect("linha de rejeição");
    let nota = out.find("nota: o programa foi rejeitado").expect("nota");
    // no CI o `ath-flow` certifica o handler (veredito do corpus); sem ele, o estado é "não
    // certificado". Nos dois casos a nota vem antes de qualquer linha de fluxo.
    let fluxo = out.find("\nfluxo `").expect("linha de fluxo");
    assert!(rej < nota && nota < fluxo, "{out}");
    // com a CEE pedida, ela nem é avaliada
    let (ok, out) = check(&raiz("bench/agentdojo/banking.ath"), &raiz("cee/referencia/manifestos/rc5.json"));
    assert!(
        !ok && out.contains("CEE-S: não avaliada (o programa foi rejeitado pelo verificador convencional)"),
        "{out}"
    );
}

fn fontes(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            fontes(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `address_unchecked` (sem as recusas da E7.1-R) e `FlowMode::Legacy` existem só para testes:
/// nenhum código de produção de crate algum os chama, e o `athc` só executa o que `compile` aceitou.
#[test]
fn caminhos_de_teste_nao_alcancam_a_producao() {
    let mut arqs = Vec::new();
    for c in std::fs::read_dir(raiz("crates")).unwrap() {
        let src = c.unwrap().path().join("src");
        if src.is_dir() {
            fontes(&src, &mut arqs);
        }
    }
    assert!(arqs.len() > 20);
    for p in &arqs {
        let t = std::fs::read_to_string(p).unwrap();
        let nome = p.to_string_lossy();
        let usos = t.matches("address_unchecked(").count();
        if nome.ends_with("ath-codex/src/lib.rs") {
            assert_eq!(usos, 1, "só a definição em {nome}");
        } else {
            assert_eq!(usos, 0, "address_unchecked chamado em produção: {nome}");
        }
        if !nome.ends_with("ath-check/src/lib.rs") && !nome.ends_with("athc/src/lib.rs") {
            assert!(!t.contains("FlowMode::Legacy"), "FlowMode::Legacy fora dos testes: {nome}");
        }
    }
    // o CLI compila pelo caminho certificado antes de executar, recuperar ou julgar a CEE-S
    let main = std::fs::read_to_string(raiz("crates/athc/src/main.rs")).unwrap();
    assert!(!main.contains("compile_with"), "o CLI não escolhe o modo do fluxo");
    for cmd in ["fn cmd_check", "fn cmd_run"] {
        let i = main.find(cmd).unwrap();
        let corpo = &main[i..i + main[i..].find("\n}\n").unwrap()];
        assert!(corpo.contains("compile_or_report("), "{cmd} sem compile_or_report");
    }
}

/// Achado 11 da revisão: uma opção `--cee-*` sozinha não é ignorada em silêncio.
#[test]
fn opcao_cee_incompleta_e_erro() {
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .args(["check", &raiz("examples/rc5/treasury.ath"), "--cee-agora", AGORA])
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("a CEE-S exige `--cee-k`"));
}

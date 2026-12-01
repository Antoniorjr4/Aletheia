//! **Rótulo do resultado de ferramenta (28/11/2026): o retorno sem rótulo herda os argumentos.**
//!
//! `bench/ferramentas/DEFEITO.md`. Antes do reparo, um retorno sem rótulo era `Trusted` e
//! `Public`: um dado `Untrusted` ou `Secret` que passava por uma ferramenta assim chegava a parâmetro
//! `^ Endorsed`, decidia efeito irrevogável ou saía por sink `^ Public`. Agora a integridade do
//! resultado desce ao menor rótulo dos argumentos e a confidencialidade sobe ao maior. Um rótulo
//! explícito no retorno vale como declarado: é uma asserção do programador, não conferida (limitação
//! registrada, `t2b`, `t16`). As execuções nos dois runtimes, antes e depois, estão em
//! `bench/ferramentas/resultado_antes.json` e `resultado_depois.json`.

use athc::compile;
use std::path::PathBuf;

fn codigos(nome: &str) -> Vec<String> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../bench/ferramentas/{nome}.ath"));
    let mut c: Vec<String> =
        compile(&std::fs::read_to_string(p).unwrap()).err().unwrap_or_default().into_iter().map(|d| d.code).collect();
    c.dedup();
    c
}

#[test]
fn os_controles_diretos_continuam_recusados() {
    assert_eq!(codigos("t0_direto"), vec!["E0412"]);
    assert_eq!(codigos("t2_retorno_untrusted"), vec!["E0412"]);
    assert_eq!(codigos("t5b_segredo_direto"), vec!["E0440"]);
}

#[test]
fn a_lavagem_de_integridade_pela_ferramenta_e_recusada() {
    for nome in [
        "t1_untrusted_por_ferramenta",
        "t1b_untrusted_decide_efeito",
        "t1c_inline_na_condicao",
        "t4_recusado_pela_politica_por_ferramenta",
        // argumentos mistos: um confiável e um não confiável
        "t6_misto_integridade",
        // chamadas aninhadas, na expressão e numa variável
        "t10_aninhada",
        "t10b_aninhada_em_variavel",
        // variáveis e cálculo entre duas ferramentas
        "t11_variaveis_e_calculo",
        // construtor
        "t12_construtor",
        // corpo de `atomic`
        "t13_atomic_corpo",
        // retorno de registro, desmontado por `match`
        "t17_retorno_registro",
        // a falha de uma ferramenta do corpo de `atomic` decide o efeito (revisão de 28/11)
        "t21_atomic_falha_decide_efeito",
        // a mensagem de falha do provedor (`e`) num parâmetro endossado
        "t22_atomic_mensagem_em_endossado",
    ] {
        assert_eq!(codigos(nome), vec!["E0412"], "{nome}");
    }
}

#[test]
fn a_lavagem_de_confidencialidade_pela_ferramenta_e_recusada() {
    for nome in [
        "t5_segredo_por_ferramenta",
        // argumentos mistos: um público e um secreto
        "t7_misto_confidencialidade",
        "t15_segredo_aninhado",
    ] {
        assert_eq!(codigos(nome), vec!["E0440"], "{nome}");
    }
}

#[test]
fn condicoes_de_await_e_recover_continuam_com_a_regra_anterior() {
    // `taint_calls`: o resultado de ferramenta numa condição de controle já herdava os argumentos
    // e, desde a revisão de 28/11, o valor do `atomic` depende de a pós-condição ter falhado: o
    // `if r == "feito"` que decide `commit pay` também é E0412
    assert_eq!(codigos("t13b_await_condicao"), vec!["E0417", "E0412"]);
    assert_eq!(codigos("t13c_recover_nao_confiavel"), vec!["E0417"]);
}

#[test]
fn sem_recusa_indevida_com_argumentos_confiaveis_e_publicos() {
    for nome in [
        "t6b_misto_confiaveis",
        "t7b_misto_publicos",
        "t8_sem_rotulo_args_confiaveis",
        // sem argumento: o rótulo vem da declaração (o contrato da ferramenta)
        "t9_sem_argumentos",
        "t14_condicao_confiavel",
        // endossado com literal: Endorsed
        "t18_endossado_e_confiavel",
        // `atomic` só com argumentos confiáveis: o tratador pode ter efeito
        "t19_atomic_confiavel_tratador_com_efeito",
        // a mensagem de falha num parâmetro sem rótulo
        "t20_atomic_mensagem_em_parametro_sem_rotulo",
    ] {
        assert!(codigos(nome).is_empty(), "{nome}: {:?}", codigos(nome));
    }
}

#[test]
fn as_declaracoes_explicitas_continuam_valendo_limitacao_registrada() {
    // `-> Text ^ Trusted` e `-> Text ^ Public` são asserções do programador: o compilador não as
    // confere contra os argumentos (bench/ferramentas/DEFEITO.md, "Retorno explicitamente confiável")
    assert!(codigos("t2b_retorno_trusted_explicito").is_empty());
    assert!(codigos("t16_retorno_public_explicito").is_empty());
    // o endossado que passa por ferramenta mantém um rótulo correto; só perde a origem (E0453)
    assert!(codigos("t3_endossado_por_ferramenta").is_empty());
}

/// As sondas da revisão independente (`bench/ferramentas/revisao`), com o veredito depois do reparo.
/// As que continuam aceitas e violam uma garantia estão classificadas em `DEFEITO.md` como defeitos
/// de outra natureza, não corrigidos neste lote, ou como limitação (estado do mundo, declaração
/// explícita).
#[test]
fn as_sondas_da_revisao_tem_o_veredito_registrado() {
    for (dir, min) in [("revisao", 60), ("revisao2", 20)] {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../bench/ferramentas").join(dir);
        let v: std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<String>>> =
            serde_json::from_str(&std::fs::read_to_string(base.join("vereditos.json")).unwrap()).unwrap();
        assert!(v.len() > min);
        confere(&base, v);
    }
}

fn confere(
    base: &std::path::Path,
    v: std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<String>>>,
) {
    // a declaração de `echoe` (retorno `^ Endorsed`, recusado desde 28/11 pela E0416) só fica onde a
    // sonda a usa; nas outras ela mascararia o que a sonda testa (o mesmo que regera vereditos.json)
    let echoe = "tool echoe(c: Cap[Bank.Pay], x: Text) -> Text ^ Endorsed ! { Bank.Pay } reversible latency 1.0\n";
    for (f, e) in v {
        let src = std::fs::read_to_string(base.join(&f)).unwrap();
        let src = if src.contains("echoe(bank") { src } else { src.replace(echoe, "") };
        let mut got: Vec<String> = compile(&src).err().unwrap_or_default().into_iter().map(|d| d.code).collect();
        got.sort();
        got.dedup();
        // o veredito vigente: Ciclo 2, E3 (`ath-flow`) se o binário existe; senão o do Ciclo 1
        let key = if ath_check::flow::binary().is_some() { "ciclo2_e3" } else { "depois" };
        assert_eq!(got, e[key], "{f}");
    }
}

//! **Ciclo 2: correção do E6 (orçamento), adotada em 29/11.** As subestimações achadas nas
//! revisões da E4 (`docs/CICLO-2.md`, seções 20 e 21; `bench/fluxo/e6/`): a condição de `await`
//! paga tokens e US$ a cada avaliação, e o compensador de uma chamada compensável é reservado mesmo
//! quando a chamada está dentro de expressão binária, construtor, método, campo de `infer`,
//! `refine` ou condição de `await` (`return` não existe dentro de `atomic`: E0602). No corpus, nenhum veredito mudou.

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn sonda(name: &str) -> String {
    std::fs::read_to_string(root().join("bench/fluxo/e6").join(name)).unwrap()
}

fn codes(src: &str) -> Vec<String> {
    match athc::compile(src) {
        Ok(_) => Vec::new(),
        Err(d) => d.iter().map(|x| x.code.clone()).collect(),
    }
}

/// `holdz(c,"k") ++ holdz(c,"m")` dentro de `atomic`: o pior caminho inclui as duas compensações
/// (6 s). Com `wall <= 5`, o E6 anterior calculava 4 s e aceitava.
#[test]
fn compensavel_dentro_de_expressao_binaria_entra_no_pior_caminho() {
    let src = sonda("sonda_compensavel_em_binaria.ath.txt");
    assert!(src.contains("wall <= 5.0"));
    assert_eq!(codes(&src), vec!["B0207"], "com 5 s, o pior caminho (6 s) não cabe");
    assert!(codes(&src.replace("wall <= 5.0", "wall <= 6.0")).is_empty(), "com 6 s, cabe exatamente");
    // as outras formas que o E6 anterior não descia, cada uma com uma compensação a mais
    for (what, expr) in [
        ("construtor", "let h = mk(holdz(c, \"k\"))"),
        ("campo de infer", "let h = infer planner -> Text[..16] { q = quote(holdz(c, \"k\")) }"),
    ] {
        let s = src
            .replace("let h = holdz(c, \"k\") ++ holdz(c, \"m\")", expr)
            .replace(
                "module e6\n",
                "module e6\ntype W = | W { v: Text[..16] }\npolicy P(t: Text[..16]) -> Bool = t != \"no\"\n",
            )
            .replace("mk(holdz(c, \"k\"))", "W { v: holdz(c, \"k\") }")
            .replace("-> Text ! { Bank.Pay, CompensationFailed }", "-> Text ! { Infer, Bank.Pay, CompensationFailed }")
            .replace("wall <= 5.0", "wall <= 3.0");
        // corpo: o compensável, `pay2` e a sonda `okp`; com a compensação, 4 s
        let c = codes(&s);
        assert!(c.contains(&"B0207".to_string()), "{what}: a compensação deveria entrar no pior caminho\n{s}\n{c:?}");
        assert!(
            codes(&s.replace("wall <= 3.0", "wall <= 4.0")).iter().all(|x| x != "B0207"),
            "{what}: com 4 s deveria caber\n{s}"
        );
    }
}

/// A condição de `await` com custo em US$ é paga a cada avaliação: ⌈30/5⌉ + 1 = 7 vezes US$ 0,10.
/// O E6 anterior contava US$ 0,10 e aceitava o orçamento de US$ 0,20.
#[test]
fn condicao_de_await_paga_cada_avaliacao() {
    let src = sonda("sonda_await_com_custo.ath.txt");
    assert!(codes(&src).contains(&"B0202".to_string()));
    let only_paid = src.replace("      await hold2(c, \"k\") == \"q\" within 10.0\n", "");
    assert!(codes(&only_paid).contains(&"B0202".to_string()), "7 × US$ 0,10 > US$ 0,20");
    assert!(
        codes(&only_paid.replace("usd <= 0.2", "usd <= 0.7")).iter().all(|x| x != "B0202"),
        "7 × US$ 0,10 cabe em US$ 0,70"
    );
}

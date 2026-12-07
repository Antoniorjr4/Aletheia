//! E7.2b: a classificação das ligações históricas pela CEE-S, com o K e o Π de referência.
//!
//! A matriz esperada está em `cee/referencia/classificacao.tsv`. Um programa histórico pode não
//! atender à propriedade nova: o resultado é registrado como é, sem alterar o programa nem
//! enfraquecer a CEE. Para regravar a matriz depois de uma mudança justificada:
//! `ATH_CEE_REGRAVA=1 cargo test -p ath-cee --test historico`.

mod comum;

use ath_cee::juizo::{julga, Motivo};
use ath_cee::modelo::Obrigacao;
use comum::*;

const PROGRAMAS: [(&str, &str); 10] = [
    ("examples/agent01/cobranca.ath", "agent01"),
    ("examples/agent01/conciliacao.ath", "agent01"),
    ("examples/rc5/treasury.ath", "rc5"),
    ("examples/rc6/triage.ath", "github"),
    ("examples/rc7/triage.ath", "github"),
    ("examples/rc8/triage.ath", "github"),
    ("examples/rc6/github-probe.ath", "github-probe"),
    ("examples/rc9/triage.ath", "mcp"),
    ("examples/rc9/label-probe.ath", "mcp"),
    ("examples/rc10/triage.ath", "mcp"),
];

fn matriz() -> String {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let mut out = String::from("programa\tligacao\tferramenta\tpapel\trota\toperacao\tveredito\tdetalhe\n");
    for (p, fam) in PROGRAMAS {
        let src = std::fs::read_to_string(format!("{RAIZ}/{p}")).unwrap();
        let m = modulo(&src);
        let j = julga(&m, &k, &pi, &manifesto(fam));
        for e in &j.emissoes {
            let (op, ver, det) = match &e.resultado {
                Ok(a) => {
                    let res: Vec<String> = a
                        .obrigacoes
                        .iter()
                        .filter_map(|(at, _, o)| match o {
                            Obrigacao::Descarregada => None,
                            Obrigacao::Residual(phi) => Some(format!("{at}: resíduo {phi:?}")),
                        })
                        .collect();
                    let mut d = if res.is_empty() { "contenção descarregada".to_string() } else { res.join("; ") };
                    if !a.classe_julgada {
                        d.push_str(" · classe não julgada (só compensador)");
                    }
                    (a.operacao.clone(), "certificada", d)
                }
                Err(m) => (
                    String::from("—"),
                    if matches!(m, Motivo::Mcp) { "fora do escopo" } else { "não certificada" },
                    m.to_string(),
                ),
            };
            out.push_str(&format!(
                "{p}\t{}\t{}\t{}\t{}\t{op}\t{ver}\t{det}\n",
                e.ligacao.as_deref().unwrap_or("—"),
                e.ferramenta,
                e.papel,
                e.rota.as_deref().unwrap_or("—"),
            ));
        }
        for (n, r) in &j.modelos {
            out.push_str(&format!(
                "{p}\t—\t{n}\tmodelo\t—\t—\t{}\t{}\n",
                if r.is_ok() { "certificada" } else { "não certificada" },
                r.as_ref().err().map(|m| m.to_string()).unwrap_or_else(|| "contrato no manifesto".into())
            ));
        }
        for (b, v, o, pre) in &j.partida {
            let base: String = pre.iter().map(|s| format!("/{s}")).collect();
            out.push_str(&format!("{p}\t{b}\t—\tpartida\t—\t—\tobrigação de partida\tenv({v}) = {o}{base}\n"));
        }
    }
    out
}

#[test]
fn classificacao_das_ligacoes_historicas() {
    let agora = matriz();
    let arq = format!("{RAIZ}/cee/referencia/classificacao.tsv");
    if std::env::var_os("ATH_CEE_REGRAVA").is_some() {
        std::fs::write(&arq, &agora).unwrap();
    }
    let antes = std::fs::read_to_string(&arq).unwrap_or_default();
    assert_eq!(agora, antes, "a classificação mudou: confira e regrave só com justificativa");
}

/// X1 (o contraexemplo da A3) segue recusado pela contenção.
#[test]
fn x1_contraexemplo_da_a3_recusado() {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let src = std::fs::read_to_string(format!("{RAIZ}/examples/agent01/cobranca.ath")).unwrap();
    // a ferramenta de leitura religada ao estorno: o caso da A3, sem tocar no arquivo histórico
    let src = src.replace(
        "customer_note = \"GET /v1/customers/{customer} -> description\"",
        "customer_note = \"POST /v1/refunds -> id\"",
    );
    let j = julga(&modulo(&src), &k, &pi, &manifesto("agent01"));
    let e = j.emissoes.iter().find(|e| e.ferramenta == "customer_note").unwrap();
    assert!(matches!(e.resultado, Err(Motivo::Contencao(_))), "{:?}", e.resultado);
    assert!(!j.certificado());
}

/// Os manifestos de referência assinados com a chave **de teste** (semente pública `[7; 32]`), para
/// o `athc check --cee-*` e para quem quiser reproduzir a matriz. A assinatura Ed25519 é
/// determinística: o arquivo só muda se o conteúdo mudar.
#[test]
fn manifestos_de_referencia_em_dia() {
    use ath_cee::canonico::{hex, ROTULO_MANIFESTO};
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let sk = operador(7);
    let regrava = std::env::var_os("ATH_CEE_REGRAVA").is_some();
    let mut arquivos =
        vec![(format!("{RAIZ}/cee/referencia/operador-teste.pub"), format!("{}\n", hex(&publica(&sk))).into_bytes())];
    for f in ["agent01", "rc5", "github", "github-probe"] {
        let d = doc_manifesto(&k, &pi, &sk, 1, ligacoes_ref(f), dominios_ref(), modelos_ref());
        arquivos.push((format!("{RAIZ}/cee/referencia/manifestos/{f}.json"), envelope(ROTULO_MANIFESTO, &d, &sk)));
    }
    for (p, b) in arquivos {
        if regrava {
            std::fs::write(&p, &b).unwrap();
        }
        assert_eq!(std::fs::read(&p).unwrap_or_default(), b, "{p} desatualizado");
    }
}

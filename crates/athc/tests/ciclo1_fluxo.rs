//! **R1–R4 e R6 (28/11/2026): lacunas de integridade e confidencialidade fechadas.**
//!
//! `bench/fluxo` (`gen.py`): reproduções que o compilador f281a63 aceitava e controles legítimos.
//! R1: `&&`/`||` avaliam o lado direito sob o contexto decidido pelo esquerdo. R2: o corpo de um
//! quantificador roda sob o contexto da lista (como `for`, inclusive para D15) e, em `any`/`all`,
//! também sob o do próprio valor (curto-circuito). R3: a lista literal junta a confidencialidade
//! dos itens. R4: `infer` junta a confidencialidade do prompt; `refine` endossa a integridade sem
//! desclassificar; o `else` e os recusados (`keeping … as`) guardam a confidencialidade. R6: um
//! retorno de ferramenta `^ Endorsed` é recusado (E0416), e `sample` devolve dado `Untrusted` (só
//! `refine` concede Endorsed). Os retornos `^ Trusted`/`^ Public` explícitos continuam asserções não
//! conferidas (r6c, r6d: limitação registrada). Execuções nos dois runtimes em
//! `bench/fluxo/resultado_antes.json` e `resultado_depois.json`.

use athc::compile;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../bench/fluxo")
}

fn codigos(f: &str) -> Vec<String> {
    let mut c: Vec<String> = compile(&std::fs::read_to_string(dir().join(f)).unwrap())
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|d| d.code)
        .collect();
    c.sort();
    c.dedup();
    c
}

/// O veredito vigente de uma sonda: o do Ciclo 2, E3 (`ciclo2_e3`, decidido pelo `ath-flow`), se o
/// binário existe; senão o do Ciclo 1 (`depois`), que é o do checker anterior. As chaves antigas
/// ficam como estão (histórico).
fn vigente(e: &BTreeMap<String, Vec<String>>) -> &Vec<String> {
    if ath_check::flow::binary().is_some() {
        &e["ciclo2_e3"]
    } else {
        &e["depois"]
    }
}

fn vereditos() -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
    serde_json::from_str(&std::fs::read_to_string(dir().join("vereditos.json")).unwrap()).unwrap()
}

#[test]
fn as_sondas_geradas_estao_versionadas() {
    let tmp = std::env::temp_dir().join(format!("fluxo-gen-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::copy(dir().join("head.txt"), tmp.join("head.txt")).unwrap();
    let st = std::process::Command::new("python3").arg(dir().join("gen.py")).current_dir(&tmp).status().unwrap();
    assert!(st.success());
    for e in std::fs::read_dir(&tmp).unwrap() {
        let p = e.unwrap().path();
        let n = p.file_name().unwrap().to_str().unwrap().to_string();
        if n.ends_with(".ath") {
            assert_eq!(std::fs::read_to_string(&p).unwrap(), std::fs::read_to_string(dir().join(&n)).unwrap(), "{n}");
        }
    }
}

#[test]
fn cada_reproducao_falhava_antes_e_e_recusada_depois() {
    let mut n = 0;
    for (f, v) in vereditos() {
        assert_eq!(&codigos(&f), vigente(&v), "{f}");
        let controle = f.contains("_ok") || f.starts_with("r6c") || f.starts_with("r6d");
        if controle {
            // controles legítimos e declarações explícitas auditadas: aceitos antes e depois
            assert!(v["antes"].is_empty() && v["depois"].is_empty(), "{f}: {v:?}");
        } else if !v["antes"].is_empty() {
            // já recusados antes (preservados)
            assert_eq!(v["antes"], v["depois"], "{f}");
        } else {
            n += 1;
            assert!(!v["depois"].is_empty(), "{f}: aceita depois do reparo");
        }
    }
    assert_eq!(n, 26, "{n} reproduções");
}

#[test]
fn cada_lacuna_e_recusada_pela_garantia_certa() {
    for f in ["r1a", "r1b", "r1e", "r1f", "r2a", "r2b", "r2c", "r2e"] {
        let n = vereditos().keys().find(|k| k.starts_with(f)).unwrap().clone();
        assert_eq!(codigos(&n), vec!["E0412"], "{n}");
    }
    for f in
        ["r1c", "r1d", "r2d", "r2g", "r3a", "r3b", "r3c", "r3d", "r3e", "r4a", "r4b", "r4c", "r4d", "r4e", "r4f", "r4g"]
    {
        let n = vereditos().keys().find(|k| k.starts_with(f)).unwrap().clone();
        assert_eq!(codigos(&n), vec!["E0440"], "{n}");
    }
    assert_eq!(codigos("r6b_retorno_endorsed.ath"), vec!["E0416"]);
    // a saída do modelo lida por `sample` não é confiável, mesmo de prompt confiável
    assert_eq!(codigos("r6a_sample_confiavel_em_endossado.ath"), vec!["E0412"]);
}

/// A revisão adversarial de 96daf4b (`bench/fluxo/revisao`): o veredito de cada sonda, e as fugas
/// conhecidas, **não corrigidas** (`fugas_conhecidas.json`): programas aceitos que violam E0412, D15
/// ou E0440. A implementação foi interrompida (bench/fluxo/RELATORIO.md, seção 7): cada rodada de
/// revisão achou uma classe nova de saída abrupta não modelada. Se uma mudança passar a recusar uma
/// fuga, o teste falha para que o registro seja atualizado.
#[test]
fn a_revisao_adversarial_e_as_fugas_conhecidas_estao_registradas() {
    let base = dir().join("revisao");
    let v: BTreeMap<String, BTreeMap<String, Vec<String>>> =
        serde_json::from_str(&std::fs::read_to_string(base.join("vereditos.json")).unwrap()).unwrap();
    for (f, e) in &v {
        let mut c: Vec<String> = compile(&std::fs::read_to_string(base.join(f)).unwrap())
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|d| d.code)
            .collect();
        c.sort();
        c.dedup();
        assert_eq!(&c, vigente(e), "{f}");
    }
    let fugas: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(base.join("fugas_conhecidas.json")).unwrap()).unwrap();
    assert_eq!(fugas.len(), 25);
    for (f, reg) in &fugas {
        // Ciclo 1: todas aceitas
        assert!(v[f]["depois"].is_empty(), "{f}: o registro do Ciclo 1 mudou");
        // Ciclo 2, E3: o registro diz o que aconteceu com cada uma, e o veredito confere
        let e3 = reg["ciclo2_e3"].as_str().unwrap();
        if ath_check::flow::binary().is_some() {
            assert_eq!(v[f]["ciclo2_e3"].is_empty(), e3.starts_with("aceita"), "{f}: {e3}");
        }
    }
}

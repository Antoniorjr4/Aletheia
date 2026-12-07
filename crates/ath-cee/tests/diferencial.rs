//! E7.2b: o lado Rust do tripé diferencial. `bench/cee/casos.json` traz o veredito da referência
//! independente em Python; o modelo Lean confere os mesmos casos (`Aletheia/CeeCasos.lean`).

mod comum;

use ath_cee::canonico::ROTULO_MANIFESTO;
use ath_cee::catalogo::{Catalogo, TabelaPi};
use ath_cee::juizo::Papel;
use ath_cee::manifesto::{Manifesto, Origem};
use ath_cee::matcher::{decide, Corpo, Decisao, Emissor, Registro};
use ath_cee::modelo::*;
use comum::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn escopo(v: &Value) -> Escopo {
    v.as_object().unwrap().iter().map(|(c, x)| (Campo::le(c).unwrap(), x.as_str().unwrap().to_string())).collect()
}

fn atomo(v: &Value) -> Atomo {
    Atomo {
        modo: Modo::le(v["modo"].as_str().unwrap()).unwrap(),
        dominio: v["dominio"].as_str().unwrap().into(),
        recurso: Padrao::le(v["recurso"].as_str().unwrap()).unwrap(),
        escopo: escopo(&v["escopo"]),
    }
}

fn atomos(v: &Value) -> Vec<Atomo> {
    v.as_array().unwrap().iter().map(atomo).collect()
}

fn campos(v: &Value) -> BTreeMap<Campo, String> {
    escopo(v)
}

/// O decisor de verdade, com catálogo, Π e manifesto montados a partir do caso.
fn decide_caso(c: &Value) -> Option<String> {
    let ops: Vec<Value> = c["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            let altera = o["efeitos"].as_array().unwrap().iter().any(|a| a["modo"] == "alter");
            let cam: Vec<String> =
                o["caminho"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
            let efeitos: Vec<Value> = o["efeitos"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| json!({"modo": a["modo"], "recurso": a["recurso"], "escopo": a["escopo"]}))
                .collect();
            json!({"id": o["id"], "dominio": "d", "metodo": o["metodo"], "caminho": format!("/{}", cam.join("/")),
                   "efeitos": efeitos, "desfaz": if altera { "definitivo" } else { "sem-efeito" }})
        })
        .collect();
    let k = Catalogo::le(&bytes(&json!({"fmt": "aletheia/cee/K/v1", "operacoes": ops}))).unwrap();
    let pi = TabelaPi::le(&bytes(&json!({"fmt": "aletheia/cee/Pi/v1", "efeitos": {"E": c["pi"]}}))).unwrap();
    let sk = operador(7);
    let d = doc_manifesto(
        &k,
        &pi,
        &sk,
        1,
        json!({"b": {"dominio": "d"}}),
        json!({"d": "https://d.invalid:443"}),
        json!({}),
    );
    let m = Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d, &sk), &publica(&sk), &k, &pi, AGORA).unwrap();
    let mut consulta = vec![];
    let mut corpo = vec![];
    for (c, v) in c["req"].as_object().unwrap() {
        let v = v.as_str().unwrap().to_string();
        match c.split_once('.').unwrap() {
            ("consulta", n) => consulta.push((n.to_string(), v)),
            ("corpo", n) => corpo.push((n.to_string(), v)),
            _ => unreachable!(),
        }
    }
    let segs = c["caminho"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
    let r = Registro::novo(
        Origem::le("https://d.invalid:443").unwrap(),
        c["metodo"].as_str().unwrap(),
        segs,
        consulta,
        vec![],
        if corpo.is_empty() { Corpo::Vazio } else { Corpo::Form(corpo) },
    )
    .unwrap();
    let e = Emissor::Ferramenta { ligacao: "b".into(), efeitos: vec!["E".into()], papel: Papel::Principal };
    match decide(&r, &e, &k, &pi, &m) {
        Decisao::Permitida(d) => d.operacao().map(str::to_string),
        Decisao::Recusada(_) => None,
    }
}

#[test]
fn rust_concorda_com_a_referencia_independente() {
    let casos: Vec<Value> =
        serde_json::from_slice(&std::fs::read(format!("{RAIZ}/bench/cee/casos.json")).unwrap()).unwrap();
    assert!(casos.len() >= 500);
    let mut n = [0usize; 3];
    for (i, c) in casos.iter().enumerate() {
        match c["tipo"].as_str().unwrap() {
            "contido" => {
                let a = Padrao::le(c["a"].as_str().unwrap()).unwrap();
                let b = Padrao::le(c["b"].as_str().unwrap()).unwrap();
                assert_eq!(a.contido(&b), c["esperado"].as_bool().unwrap(), "caso {i}");
                n[0] += 1;
            }
            "julga" => {
                let r = contencao_residual(&atomos(&c["k"]), &atomos(&c["pi"]), &escopo(&c["gamma"]));
                let e = &c["esperado"];
                match r {
                    Err(_) => assert!(e.is_null(), "caso {i}: Rust recusa, a referência admite"),
                    Ok(obs) => {
                        assert!(!e.is_null(), "caso {i}: Rust admite, a referência recusa");
                        let rot: String =
                            obs.iter().map(|(_, o)| if *o == Obrigacao::Descarregada { 'D' } else { 'Q' }).collect();
                        assert_eq!(rot, e["rotulos"].as_str().unwrap(), "caso {i}");
                        for (req, conf) in c["reqs"].as_array().unwrap().iter().zip(e["confere"].as_array().unwrap()) {
                            let rq = campos(req);
                            let got: Vec<bool> = obs.iter().map(|(g, o)| confere_obrigacao(&rq, g, o)).collect();
                            let exp: Vec<bool> =
                                conf.as_array().unwrap().iter().map(|x| x.as_bool().unwrap()).collect();
                            assert_eq!(got, exp, "caso {i}");
                        }
                    }
                }
                n[1] += 1;
            }
            "decide" => {
                assert_eq!(decide_caso(c), c["esperado"].as_str().map(str::to_string), "caso {i}");
                n[2] += 1;
            }
            t => panic!("tipo {t}"),
        }
    }
    assert!(n.iter().all(|&x| x >= 100), "{n:?}");
}

//! **Sprint 1 — endurecimento do núcleo (14/12/2026).** O que é da linguagem e dos dois
//! runtimes: a cota de efeito (`quota n per s`, `R0660`) e o combustível das políticas (`C0003`).
//! O que é do executor (âncora selada, recibo, registro durável, caixa dos servidores MCP) está
//! nos testes de unidade do `arx` e, de ponta a ponta, em `scripts/sprint1-smoke.sh`.

use arx::host::SimWorld;
use arx::model::Scripted;
use arx::{Arx, Value};
use athc::compile;
use serde_json::json;

const COTA: &str = include_str!("../../../examples/sprint1/cota.ath");

fn codes(src: &str) -> Vec<String> {
    match compile(src) {
        Ok(_) => Vec::new(),
        Err(d) => d.into_iter().map(|x| x.code).collect(),
    }
}

fn world() -> serde_json::Value {
    json!({ "latency": { "escalar": 1.0 }, "sinks": ["escalar"] })
}

/// (código do erro, cabeça do journal, tipos das entradas)
type DoArx = (Option<String>, String, Vec<String>);
/// (cabeça do journal, tipos das entradas)
type DoPython = (String, Vec<String>);

/// O journal do ARX e o do Python para `Ops.<on>("api")`: (código do erro, cabeça, tipos).
fn run_both(src: &str, on: &str, tag: &str) -> (DoArx, DoPython) {
    let c = compile(src).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
    let (w, m) = (world(), json!({}));
    let mut arx =
        Arx::new(&c.module, Box::new(SimWorld::from_json(&w).unwrap()), Box::new(Scripted::from_json(&m).unwrap()));
    arx.contracts = athc::contract_hashes(&c);
    let r = arx.run("Ops", on, vec![Value::Text("api".into())]);
    let kinds = |es: &[serde_json::Value]| es.iter().map(|e| e["kind"].as_str().unwrap().to_string()).collect();
    let a = (r.err().map(|e| e.code.to_string()), arx.journal.head.clone(), kinds(&arx.journal.entries));

    let dir = std::env::temp_dir().join(format!("sprint1-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let py = ath_emit::python(&c.module, &c.check, &c.codex, "t.ath").expect("emissão");
    let (prog, wf, mf, j, rep) =
        (dir.join("t.py"), dir.join("w.json"), dir.join("m.json"), dir.join("j.jsonl"), dir.join("r.json"));
    std::fs::write(&prog, py).unwrap();
    std::fs::write(&wf, w.to_string()).unwrap();
    std::fs::write(&mf, m.to_string()).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let st = std::process::Command::new("python3")
        .env("PYTHONPATH", root.join("runtimes/python"))
        .args(["-m", "aletheia_runtime", "run"])
        .arg(&prog)
        .arg("--world")
        .arg(&wf)
        .arg("--models")
        .arg(&mf)
        .args(["--provider", "scripted", "--agent", "Ops", "--on", on, "--arg-json", "\"api\""])
        .arg("--journal")
        .arg(&j)
        .arg("--report")
        .arg(&rep)
        .output()
        .expect("python3");
    assert!(j.exists(), "{}", String::from_utf8_lossy(&st.stderr));
    let es: Vec<serde_json::Value> =
        std::fs::read_to_string(&j).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let head = es.last().map(|e| e["hash"].as_str().unwrap().to_string()).unwrap_or_default();
    (a, (head, kinds(&es)))
}

/// A quarta escala na janela não acontece, e os dois runtimes contam a mesma história: três
/// efeitos, a recusa registrada, o mesmo journal byte a byte.
#[test]
fn a_cota_barra_a_quarta_chamada_nos_dois_runtimes() {
    let ((code, head, kinds), (py_head, py_kinds)) = run_both(COTA, "rajada", "rajada");
    assert_eq!(code.as_deref(), Some("R0660"));
    assert_eq!(kinds.iter().filter(|k| *k == "tool").count(), 3, "{kinds:?}");
    assert_eq!(kinds.iter().filter(|k| *k == "quota_refused").count(), 1, "{kinds:?}");
    assert_eq!(kinds, py_kinds);
    assert_eq!(head, py_head, "ARX e Python divergem no journal da cota");
    // dentro da cota, nada muda
    let ((code, head, kinds), (py_head, _)) = run_both(COTA, "uma", "uma");
    assert_eq!((code, kinds.iter().filter(|k| *k == "quota_refused").count()), (None, 0));
    assert_eq!(head, py_head);
}

/// A janela é do relógio da execução: com chamadas de 1 s e janela de 2 s, a terceira já
/// encontra a primeira fora da janela.
#[test]
fn a_janela_da_cota_desliza_com_o_relogio() {
    let src = COTA.replace("quota 3 per 3600", "quota 2 per 2");
    let ((code, head, kinds), (py_head, _)) = run_both(&src, "rajada", "janela");
    assert_eq!(code, None, "{kinds:?}");
    assert_eq!(kinds.iter().filter(|k| *k == "tool").count(), 4);
    assert_eq!(head, py_head);
    // sem janela, o total vale para a execução inteira
    let src = COTA.replace("quota 3 per 3600", "quota 2");
    let ((code, _, kinds), (_, py_kinds)) = run_both(&src, "rajada", "total");
    assert_eq!(code.as_deref(), Some("R0660"));
    assert_eq!(kinds.iter().filter(|k| *k == "tool").count(), 2);
    assert_eq!(kinds, py_kinds);
}

/// A cota é identidade da ferramenta: entra no Codex quando declarada, e só então.
#[test]
fn a_cota_entra_no_codex_so_quando_declarada() {
    let root = |src: &str| compile(src).map(|c| c.codex.root).unwrap_or_else(|_| panic!("não compila"));
    let sem = COTA.replace(" quota 3 per 3600", "");
    assert_ne!(root(COTA), root(&sem));
    assert_ne!(root(COTA), root(&COTA.replace("quota 3 per 3600", "quota 4 per 3600")));
    assert_ne!(root(COTA), root(&COTA.replace("quota 3 per 3600", "quota 3")));
    // a forma sem cota é a de antes: a mesma raiz que o programa escrito sem a palavra
    assert_eq!(root(&sem), root(&sem.replace("latency 1.0", "latency 1.0 ")));
}

#[test]
fn cota_mal_formada_nao_compila() {
    for bad in ["quota 0 per 10", "quota 3 per 0", "quota 1.5", "quota -1"] {
        let src = COTA.replace("quota 3 per 3600", bad);
        assert!(!codes(&src).is_empty() || compile(&src).is_err(), "`{bad}` foi aceito");
    }
}

fn fib(levels: usize) -> String {
    let mut s = String::from(
        "module sprint1.fib\npolicy L0(a: Int[0..9]) -> Bool = a > 5\npolicy L1(a: Int[0..9]) -> Bool = a > 4\n",
    );
    for n in 2..levels {
        s.push_str(&format!("policy L{n}(a: Int[0..9]) -> Bool = L{}(a) && L{}(a)\n", n - 2, n - 1));
    }
    s.push_str(&format!(
        "agent A() budget [tok <= 100, usd <= 1.0, wall <= 100.0] {{\n  on go(x: Int[0..9] ^ Trusted) -> Bool ! {{ }} {{ L{}(x) }}\n}}\n",
        levels - 1
    ));
    s
}

/// O achado da E8: um grafo acíclico e raso de políticas que não termina na prática. O limite de
/// profundidade (64) não o vê; o combustível, sim, na compilação.
#[test]
fn o_grafo_exponencial_de_politicas_e_recusado() {
    assert_eq!(codes(&fib(60)), ["C0003"]);
    // o mesmo desenho, pequeno, continua aceito
    assert!(codes(&fib(20)).is_empty(), "{:?}", codes(&fib(20)));
    // e a mesma política citada duas vezes por nível também é exponencial (as citações contam)
    let mut dup = String::from("module sprint1.dup\npolicy P0(a: Int[0..9]) -> Bool = a > 5\n");
    for n in 1..40 {
        dup.push_str(&format!("policy P{n}(a: Int[0..9]) -> Bool = P{}(a) && P{}(a)\n", n - 1, n - 1));
    }
    dup.push_str("agent A() budget [tok <= 100, usd <= 1.0, wall <= 100.0] {\n  on go(x: Int[0..9] ^ Trusted) -> Bool ! { } { P39(x) }\n}\n");
    assert_eq!(codes(&dup), ["C0003"]);
}

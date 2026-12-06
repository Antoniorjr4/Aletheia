//! **E7.1: correspondência semântica das políticas de N argumentos (alternativa C).**
//!
//! O verificador aceita chamar diretamente uma política de qualquer aridade, desde que os
//! argumentos batam com os parâmetros (`E0007`), e F traduz a chamada para `prim "policy:N"` sobre
//! **todos** os argumentos. Antes da E7.1, os dois runtimes avaliavam a chamada direta pelo caminho
//! escrito para `refine` (1 argumento) e `keeping` (2): o ARX ligava só os dois primeiros
//! parâmetros (pânico com 0, `R0100` ao ler o 3º), e o Python chamava `fn(R, a)` ou
//! `fn(R, a, b)` (`TypeError`). Agora:
//!
//! * um avaliador único liga cada parâmetro ao argumento da mesma posição (`apply_policy`,
//!   `_apply_policy`); a forma dos argumentos vem do uso: chamada direta (os N), `refine` (o valor
//!   proposto), `keeping` (o elemento e, com dois parâmetros, a lista dos já aceitos);
//! * aridade diferente da declarada é erro de execução registrado (`R0110`), nunca pânico,
//!   `TypeError` nem argumento descartado;
//! * política sem parâmetros é recusada na compilação (`E0025`).
//!
//! O tripé (F em Lean × ARX × Python) com estas formas está em `ciclo2_e4.rs` (`e7_…`). Aqui: o
//! diferencial ARX × Python com tipos mistos e aridades até 8, contra um avaliador de referência
//! escrito no teste; a separação direta × `refine` × `keeping`; a defesa do runtime; o `E0025`.

use arx::host::SimWorld;
use arx::model::Scripted;
use arx::{Arx, Value};
use serde_json::{json, Value as J};
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("aletheia-e7-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// O desfecho de uma execução: o valor, ou o código do erro; e o journal inteiro.
#[derive(Debug, PartialEq)]
struct Run {
    out: Result<J, String>,
    journal: String,
}

fn run_arx(
    m: &ath_syntax::ast::Module,
    contracts: std::collections::HashMap<String, String>,
    ev: &str,
    args: &[Value],
    models: &J,
    world: &J,
) -> Run {
    let mut arx =
        Arx::new(m, Box::new(SimWorld::from_json(world).unwrap()), Box::new(Scripted::from_json(models).unwrap()));
    arx.contracts = contracts;
    let out = arx.run("A", ev, args.to_vec()).map(|v| v.to_json()).map_err(|e| e.code);
    Run { out, journal: arx.journal.to_jsonl() }
}

fn run_py(py: &str, tag: &str, ev: &str, args: &[Value], models: &J, world: &J) -> Run {
    let dir = scratch(tag);
    let (p, w, m, j, r) =
        (dir.join("p.py"), dir.join("w.json"), dir.join("m.json"), dir.join("j.jsonl"), dir.join("r.json"));
    std::fs::write(&p, py).unwrap();
    std::fs::write(&w, world.to_string()).unwrap();
    std::fs::write(&m, models.to_string()).unwrap();
    let _ = std::fs::remove_file(&r);
    let mut cmd = Command::new("python3");
    cmd.env("PYTHONPATH", root().join("runtimes/python"))
        .args(["-m", "aletheia_runtime", "run"])
        .arg(&p)
        .arg("--world")
        .arg(&w)
        .arg("--models")
        .arg(&m)
        .args(["--provider", "scripted", "--agent", "A", "--on", ev, "--journal"])
        .arg(&j)
        .arg("--report")
        .arg(&r);
    for a in args {
        cmd.arg("--arg-json").arg(a.to_json().to_string());
    }
    let o = cmd.output().unwrap();
    // nenhuma exceção fora do protocolo: o runtime termina com relatório (0 ou 1), nunca com
    // `TypeError` ou outra exceção não registrada
    assert!(
        o.status.code().is_some_and(|c| c <= 1) && r.exists(),
        "{tag}: o runtime Python caiu sem relatório\n{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let rep: J = serde_json::from_str(&std::fs::read_to_string(&r).unwrap()).unwrap();
    let out = match rep["error"]["code"].as_str() {
        Some(c) => Err(c.to_string()),
        None => Ok(rep["result"].clone()),
    };
    Run { out, journal: std::fs::read_to_string(&j).unwrap_or_default() }
}

fn compile(src: &str) -> athc::Compiled {
    athc::compile(src)
        .unwrap_or_else(|d| panic!("{:?}\n{src}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()))
}

/// ARX e Python, o mesmo programa compilado: o mesmo desfecho e o mesmo journal, byte a byte.
fn both(c: &athc::Compiled, tag: &str, ev: &str, args: &[Value], models: &J, world: &J) -> Result<J, String> {
    let a = run_arx(&c.module, athc::contract_hashes(c), ev, args, models, world);
    let py = ath_emit::python(&c.module, &c.check, &c.codex, "e7.ath").expect("emissão");
    let p = run_py(&py, tag, ev, args, models, world);
    assert_eq!(a.out, p.out, "{tag}: desfecho ARX × Python");
    assert_eq!(a.journal, p.journal, "{tag}: journal ARX × Python");
    a.out
}

// ------------------------------------------------------------------ tipos mistos, aridades 1–8

/// As políticas: tipos mistos (Int, Bool, Text, List) e somas ponderadas de aridade 6, 7 e 8 (pesos
/// distintos: trocar, descartar ou substituir um argumento muda a soma).
const MIXED: &str = r#"module e7.tipos
policy M1(n: Int[0..100]) -> Bool = n > 40
policy M2(n: Int[0..100], b: Bool) -> Bool = if b { n > 20 } else { n < 10 }
policy M3(n: Int[0..100], t: Text[..8], m: Int[0..100]) -> Bool = t == "k" && n < m
policy M4(xs: List[Int[0..9], 0..4], n: Int[0..100], b: Bool, t: Text[..8]) -> Bool = (len(xs) > 2 && b) || (t != "k" && n > 50)
policy M5(a: Int[0..100], b: Int[0..100], c: Int[0..100], d: Int[0..100], e: Int[0..100]) -> Bool = a < b && c < d && d < e
policy S6(a1: Int[0..9], a2: Int[0..9], a3: Int[0..9], a4: Int[0..9], a5: Int[0..9], a6: Int[0..9]) -> Bool = a1 * 1 + a2 * 2 + a3 * 4 + a4 * 8 + a5 * 16 + a6 * 32 > 200
policy S7(a1: Int[0..9], a2: Int[0..9], a3: Int[0..9], a4: Int[0..9], a5: Int[0..9], a6: Int[0..9], a7: Int[0..9]) -> Bool = a1 * 1 + a2 * 2 + a3 * 4 + a4 * 8 + a5 * 16 + a6 * 32 + a7 * 64 > 400
policy S8(a1: Int[0..9], a2: Int[0..9], a3: Int[0..9], a4: Int[0..9], a5: Int[0..9], a6: Int[0..9], a7: Int[0..9], a8: Int[0..9]) -> Bool = a1 * 1 + a2 * 2 + a3 * 4 + a4 * 8 + a5 * 16 + a6 * 32 + a7 * 64 + a8 * 128 > 800
policy V8(a1: Int[0..9], a2: Int[0..9], a3: Int[0..9], a4: Int[0..9], a5: Int[0..9], a6: Int[0..9], a7: Int[0..9], a8: Int[0..9]) -> Bool = S8(a8, a7, a6, a5, a4, a3, a2, a1)
agent A() budget [tok <= 1000, usd <= 1.0, wall <= 100.0] {
  on m1(n: Int[0..100]) -> Bool ! {} { M1(n) }
  on m2(n: Int[0..100], b: Bool) -> Bool ! {} { M2(n, b) }
  on m3(n: Int[0..100], t: Text[..8], m: Int[0..100]) -> Bool ! {} { M3(n, t, m) }
  on m4(xs: List[Int[0..9], 0..4], n: Int[0..100], b: Bool, t: Text[..8]) -> Bool ! {} { M4(xs, n, b, t) }
  on m5(a: Int[0..100], b: Int[0..100], c: Int[0..100], d: Int[0..100], e: Int[0..100]) -> Bool ! {} { M5(a, b, c, d, e) }
  on s6(a1: Int[0..9], a2: Int[0..9], a3: Int[0..9], a4: Int[0..9], a5: Int[0..9], a6: Int[0..9]) -> Bool ! {} { S6(a1, a2, a3, a4, a5, a6) }
  on s7(a1: Int[0..9], a2: Int[0..9], a3: Int[0..9], a4: Int[0..9], a5: Int[0..9], a6: Int[0..9], a7: Int[0..9]) -> Bool ! {} { S7(a1, a2, a3, a4, a5, a6, a7) }
  on s8(a1: Int[0..9], a2: Int[0..9], a3: Int[0..9], a4: Int[0..9], a5: Int[0..9], a6: Int[0..9], a7: Int[0..9], a8: Int[0..9]) -> Bool ! {} { S8(a1, a2, a3, a4, a5, a6, a7, a8) }
  on v8(a1: Int[0..9], a2: Int[0..9], a3: Int[0..9], a4: Int[0..9], a5: Int[0..9], a6: Int[0..9], a7: Int[0..9], a8: Int[0..9]) -> Bool ! {} { V8(a1, a2, a3, a4, a5, a6, a7, a8) }
}
"#;

fn int(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n,
        o => panic!("{o:?}"),
    }
}

/// O avaliador de referência, escrito à parte dos runtimes e dos corpos `.ath`.
fn reference(ev: &str, a: &[Value]) -> bool {
    let w = |xs: &[Value]| xs.iter().enumerate().map(|(i, v)| int(v) << i).sum::<i64>();
    match ev {
        "m1" => int(&a[0]) > 40,
        "m2" => match a[1] {
            Value::Bool(true) => int(&a[0]) > 20,
            _ => int(&a[0]) < 10,
        },
        "m3" => a[1] == Value::Text("k".into()) && int(&a[0]) < int(&a[2]),
        "m4" => {
            let Value::List(xs) = &a[0] else { panic!() };
            (xs.len() > 2 && a[2] == Value::Bool(true)) || (a[3] != Value::Text("k".into()) && int(&a[1]) > 50)
        }
        "m5" => int(&a[0]) < int(&a[1]) && int(&a[2]) < int(&a[3]) && int(&a[3]) < int(&a[4]),
        "s6" => w(a) > 200,
        "s7" => w(a) > 400,
        "s8" => w(a) > 800,
        "v8" => {
            let r: Vec<Value> = a.iter().rev().cloned().collect();
            w(&r) > 800
        }
        _ => unreachable!(),
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

fn gen_args(ev: &str, r: &mut Rng) -> Vec<Value> {
    let n100 = |r: &mut Rng| Value::Int(r.next(101) as i64);
    let n9 = |r: &mut Rng| Value::Int(r.next(10) as i64);
    let t = |r: &mut Rng| Value::Text(["k", "q", "", "kk"][r.next(4) as usize].into());
    let b = |r: &mut Rng| Value::Bool(r.next(2) == 1);
    match ev {
        "m1" => vec![n100(r)],
        "m2" => vec![n100(r), b(r)],
        "m3" => vec![n100(r), t(r), n100(r)],
        "m4" => {
            let k = r.next(5) as usize;
            vec![Value::List((0..k).map(|_| n9(r)).collect()), n100(r), b(r), t(r)]
        }
        "m5" => (0..5).map(|_| n100(r)).collect(),
        "s6" => (0..6).map(|_| n9(r)).collect(),
        "s7" => (0..7).map(|_| n9(r)).collect(),
        "s8" | "v8" => (0..8).map(|_| n9(r)).collect(),
        _ => unreachable!(),
    }
}

/// ARX × Python × referência, em casos sorteados e sistemáticos de cada política. Exige vereditos
/// verdadeiros e falsos em cada uma e, nas de aridade ≥ 5 (todas `Int`), que algum caso distinga a
/// mutação "argumentos na ordem inversa" e a "um extremo substituído pelo outro".
#[test]
fn e7_tipos_mistos_arx_python_e_referencia() {
    let c = compile(MIXED);
    let (models, world) = (json!({}), json!({}));
    let n: u64 = std::env::var("ATH_E7_N").ok().and_then(|v| v.parse().ok()).unwrap_or(24);
    let mut r = Rng(0xE71);
    for ev in ["m1", "m2", "m3", "m4", "m5", "s6", "s7", "s8", "v8"] {
        let (mut tr, mut fa, mut rev_hit, mut sub_hit) = (0, 0, false, false);
        let mut cases: Vec<Vec<Value>> = (0..n).map(|_| gen_args(ev, &mut r)).collect();
        // sistemáticos nas somas: tudo 9, tudo 0, um só 9 em cada posição
        if ev.starts_with('s') || ev == "v8" {
            let k = gen_args(ev, &mut r).len();
            cases.push(vec![Value::Int(9); k]);
            cases.push(vec![Value::Int(0); k]);
            for i in 0..k {
                let mut v = vec![Value::Int(5); k];
                v[i] = Value::Int(9);
                cases.push(v);
                let mut v = vec![Value::Int(9); k];
                v[i] = Value::Int(0);
                cases.push(v);
            }
        }
        for (i, a) in cases.iter().enumerate() {
            let want = reference(ev, a);
            let got = both(&c, &format!("{ev}-{i}"), ev, a, &models, &world);
            assert_eq!(got, Ok(json!(want)), "{ev}{a:?}: veredito");
            if want {
                tr += 1
            } else {
                fa += 1
            }
            // as mutações só são distinguidas se o tipo das posições trocadas for o mesmo
            let same_types = a.iter().all(|x| matches!(x, Value::Int(_))) && a.len() >= 2;
            if same_types {
                let rev: Vec<Value> = a.iter().rev().cloned().collect();
                rev_hit |= reference(ev, &rev) != want;
                let mut sub = a.clone();
                *sub.last_mut().unwrap() = a[0].clone();
                sub_hit |= reference(ev, &sub) != want;
                let mut sub = a.clone();
                sub[0] = a[a.len() - 1].clone();
                sub_hit |= reference(ev, &sub) != want;
            }
        }
        assert!(tr > 0 && fa > 0, "{ev}: {tr} verdadeiro(s), {fa} falso(s): os casos não distinguem");
        if ["m5", "s6", "s7", "s8", "v8"].contains(&ev) {
            assert!(rev_hit && sub_hit, "{ev}: nenhum caso distingue inverter ({rev_hit}) ou substituir ({sub_hit})");
        }
    }
}

// ------------------------------------------------------------------ direta × refine × keeping

/// A mesma política de dois parâmetros (`K(x, aceitos)`) usada no `keeping` (o segundo argumento é
/// a lista que ela mesma já aceitou neste plano) e chamada diretamente (o segundo argumento é o que
/// o programa passa); e a política do `refine` (um parâmetro) também chamada diretamente, de dentro
/// de outra política. A forma dos argumentos vem do uso: nenhum caminho decide pela aridade
/// observada na chamada.
const SEP: &str = r#"module e7.separacao
type Plan = | Plan { steps: List[Int[0..9], 0..6] }
model planner { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 0.0  per_tok = 0.0 }
policy K(x: Int[0..9], aceitos: List[Int[0..9], 0..6]) -> Bool = len(aceitos) < x
policy G(p: Plan) -> Bool = match p { Plan { steps } => len(steps) >= 1 }
policy GG(p: Plan, q: Plan) -> Bool = G(q) && G(p) == false
agent A() budget [tok <= 100000, usd <= 1.0, wall <= 100.0] {
  on keep(req: Text[..20] ^ Trusted) -> Text ! { Infer } {
    let d = infer planner -> Plan { request = req }
    let p = refine d by G keeping steps by K as fora else { return "sem plano" }
    match p { Plan { steps } => text(len(steps)) ++ "/" ++ text(len(fora)) }
  }
  on direct(x: Int[0..9]) -> Bool ! {} { K(x, [1, 2, 3]) }
  on nested(n: Int[0..6]) -> Bool ! {} { GG(Plan { steps: [] }, Plan { steps: [n] }) }
}
"#;

#[test]
fn e7_direta_refine_e_keeping_separadas() {
    let c = compile(SEP);
    let world = json!({});
    // `keeping`: K(x, aceitos) com aceitos = os já mantidos. [3, 1, 3, 0, 9, 2]:
    // 3 (0<3 sim) · 1 (1<1 não) · 3 (1<3 sim) · 0 (2<0 não) · 9 (2<9 sim) · 2 (3<2 não)
    let models = json!({ "planner": [{ "kind": "Plan", "steps": [3, 1, 3, 0, 9, 2] }] });
    let got = both(&c, "keep", "keep", &[Value::Text("r".into())], &models, &world);
    assert_eq!(got, Ok(json!("3/3")), "keeping com estado");
    // direta: o segundo argumento é a lista passada, [1, 2, 3]: K(x) = 3 < x
    for x in 0..=9 {
        let got = both(&c, &format!("direct-{x}"), "direct", &[Value::Int(x)], &json!({}), &world);
        assert_eq!(got, Ok(json!(3 < x)), "direta K({x}, [1, 2, 3])");
    }
    // a política do `refine` chamada de outra política, com os dois argumentos em ordem
    for n in 0..=6 {
        let got = both(&c, &format!("nested-{n}"), "nested", &[Value::Int(n)], &json!({}), &world);
        assert_eq!(got, Ok(json!(true)), "GG(vazio, [n]) = G([n]) && !G(vazio)");
    }
}

// ------------------------------------------------------------------ a defesa do runtime: R0110

/// Um programa que o verificador recusa (aridade), executado sem ele: o ARX e o Python param com
/// `R0110`, registrado no journal como `abort`, sem pânico e sem exceção fora do protocolo.
/// Cobre a chamada direta com argumento a mais, a política sem parâmetros, a política de dois
/// parâmetros no `refine` e a de três no `keeping`.
#[test]
fn e7_r0110_aridade_errada_e_erro_registrado() {
    let cases: [(&str, &str, &str); 4] = [
        ("a mais", "policy T(a: Int, b: Int) -> Bool = a < b", "T(1, 2, 3)"),
        ("zero", "policy T() -> Bool = true", "T()"),
        ("refine", "policy T(a: Plan, b: Plan) -> Bool = true", "refine d by T else { false }"),
        (
            "keeping",
            "policy T(x: Int[0..9], y: Int[0..9], z: Int[0..9]) -> Bool = true",
            "refine d by G keeping steps by T else { false }",
        ),
    ];
    for (name, pol, call) in cases {
        let body = if call.starts_with("refine") {
            format!("let d = infer planner -> Plan {{ r = \"x\" }}\n    let p = {call}\n    true")
        } else {
            call.to_string()
        };
        let src = format!(
            "module e7.r0110\ntype Plan = | Plan {{ steps: List[Int[0..9], 0..6] }}\nmodel planner {{ price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 0.0  per_tok = 0.0 }}\n{pol}\npolicy G(p: Plan) -> Bool = true\nagent A() budget [tok <= 100000, usd <= 1.0, wall <= 100.0] {{\n  on go() -> Bool ! {{ Infer }} {{\n    {body}\n  }}\n}}\n"
        );
        // o verificador recusa
        let codes: Vec<String> = athc::compile(&src).err().unwrap_or_default().into_iter().map(|d| d.code).collect();
        assert!(
            codes.iter().any(|c| ["E0007", "E0024", "E0025", "E0437"].contains(&c.as_str())),
            "{name}: o verificador deveria recusar a aridade: {codes:?}"
        );
        // sem ele, os runtimes
        let module = ath_syntax::parse_module_all(&src).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let check = ath_check::check_module_with(&module, ath_check::FlowMode::Legacy);
        let codex = ath_codex::address(&module).unwrap();
        let c = athc::Compiled { module, check, codex };
        let models = json!({ "planner": [{ "kind": "Plan", "steps": [1, 2] }] });
        let a = run_arx(&c.module, athc::contract_hashes(&c), "go", &[], &models, &json!({}));
        assert_eq!(a.out, Err("R0110".into()), "{name}: ARX");
        let last: J = serde_json::from_str(a.journal.lines().last().unwrap()).unwrap();
        assert_eq!(
            (last["kind"].as_str(), last["detail"]["code"].as_str()),
            (Some("abort"), Some("R0110")),
            "{name}: journal do ARX"
        );
        let py = ath_emit::python(&c.module, &c.check, &c.codex, "r0110.ath").expect("emissão");
        let p = run_py(&py, &format!("r0110-{}", name.replace(' ', "_")), "go", &[], &models, &json!({}));
        assert_eq!(p.out, Err("R0110".into()), "{name}: Python");
        assert_eq!(a.journal, p.journal, "{name}: journal ARX × Python");
    }
}

// ------------------------------------------------------------------ E0025

#[test]
fn e7_e0025_politica_sem_parametros_e_recusada() {
    let src = "module z\npolicy Z() -> Bool = true\nagent A() budget [tok <= 10, usd <= 1.0, wall <= 1.0] {\n  on go() -> Bool ! {} { true }\n}\n";
    let d = athc::compile(src).err().expect("recusado");
    assert!(d.iter().any(|x| x.code == "E0025"), "{:?}", d.iter().map(|x| &x.code).collect::<Vec<_>>());
    // mesmo sem uso, e mesmo lendo só a fotografia confiável
    let src = "module z\npolicy Z() -> Bool = s.member(\"people\", \"ana\")\nagent A() budget [tok <= 10, usd <= 1.0, wall <= 1.0] {\n  on go() -> Bool ! {} { true }\n}\n";
    assert!(athc::compile(src).err().expect("recusado").iter().any(|x| x.code == "E0025"));
    // nenhum programa do corpus declara política sem parâmetros: a restrição não recusa nada que
    // já compilava
    let mut found = Vec::new();
    let mut stack = vec![root()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if p.is_dir() && !name.starts_with('.') && name != "target" {
                stack.push(p);
            } else if name.ends_with(".ath") {
                let s = std::fs::read_to_string(&p).unwrap();
                let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
                if flat.split("policy ").skip(1).any(|rest| {
                    let after = rest.trim_start_matches(|ch: char| ch.is_alphanumeric() || ch == '_');
                    after.trim_start().starts_with("()")
                }) {
                    found.push(p.display().to_string());
                }
            }
        }
    }
    assert!(found.is_empty(), "programas do corpus com política sem parâmetros: {found:?}");
}

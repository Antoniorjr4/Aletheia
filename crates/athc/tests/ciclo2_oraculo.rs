//! **Ciclo 2, E3: um oráculo de execução para as recusas de fluxo.**
//!
//! A medição da E3 (`e3_precisao_do_ath_flow_nos_programas_gerados`) contou programas gerados que o
//! `ath-flow` recusa e o checker anterior aceita. Chamar cada recusa de falso positivo exige uma
//! conferência independente do verificador. Este arquivo tem duas.
//!
//! **O1, a propriedade do teorema.** As entradas protegidas são as do handler; os oráculos são os
//! mesmos nas duas execuções. Os geradores do núcleo não têm entrada: duas execuções com as mesmas
//! entradas e os mesmos oráculos são a mesma execução. O oráculo O1 confere isso executando duas
//! vezes no ARX e comparando o journal inteiro. Sob a propriedade do teorema, toda recusa desses
//! programas é falso positivo; O1 só confirma que o ARX é determinístico neles.
//!
//! **O2, uma propriedade mais forte: o modelo e o provedor são adversários.** Em duas leituras: a
//! do teorema, em que a falha do provedor num `refine` é o desfecho `err` da decisão de endosso
//! (desvio 3), e a estrita, em que ela não é decisão. A leitura do teorema não serve para justificar
//! uma mudança no rótulo dessa falha: seria circular (revisão do E3b, M2). Cada chamada ao modelo
//! responde com um valor que a política aceita, um valor que ela recusa, uma saída fora do tipo ou
//! uma falha do provedor, sorteados. O observador de integridade vê a sequência das chamadas a
//! ferramentas irrevogáveis ou com parâmetro `^ Endorsed`/`^ Trusted` (com os argumentos desses
//! parâmetros), as compensações (ferramenta e operação compensada; os argumentos da compensação não
//! estão no journal) e as decisões de endosso (`acc v`, `exh`, `err`). Duas execuções que terminam
//! normalmente precisam ter a mesma sequência, ou a mesma até uma decisão de endosso em que divergem
//! (a forma de `EDiv` em `lean/Aletheia/Flow/Lemmas.lean`). O2 é o que justificaria tratar a saída do
//! modelo como não confiável; uma violação de O2 num programa recusado tornaria a recusa justificada
//! por esse critério.
//!
//! **Controles.** O2 tem de achar violação nos controles positivos (a saída de `sample` decide um
//! efeito; a falha do provedor em `sample` decide uma compensação) e nenhuma nos negativos (as mesmas
//! formas com `refine`). Sem isso, a ausência de violação nos gerados não diria nada.
//!
//! Nada aqui chama rede ou modelo real. `ATH_ORACULO_OUT` grava a classificação por programa.

#[allow(dead_code)]
mod lambda_ath;

use arx::host::SimWorld;
use arx::model::{Completion, ModelProvider, Request, Scripted};
use arx::Arx;
use ath_syntax::ast::{EffClass, Item, Label, Module};
use serde_json::{json, Value as Json};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Uma resposta do modelo adversário.
#[derive(Clone, Copy, Debug)]
enum Resp {
    Val(i64),
    Junk,
    Fail,
}

struct Adv {
    script: Vec<Resp>,
    i: usize,
    fails: Rc<Cell<usize>>,
}

impl ModelProvider for Adv {
    fn name(&self) -> String {
        "adversario".into()
    }
    fn complete(&mut self, req: &Request) -> Result<Completion, String> {
        let r = self.script.get(self.i).copied().unwrap_or(Resp::Val(50));
        self.i += 1;
        match r {
            Resp::Val(v) => {
                Ok(Completion { text: ath_grammar::proposal_from_json(req.shape, &json!(v)), ..Completion::default() })
            }
            Resp::Junk => Ok(Completion { text: "nao e um valor".into(), ..Completion::default() }),
            Resp::Fail => {
                let n = self.fails.get() + 1;
                self.fails.set(n);
                Err(format!("ADV-FALHA#{n}#"))
            }
        }
    }
}

/// O que o observador de integridade vê de uma ferramenta: se a chamada é observável e as posições
/// dos parâmetros com exigência de integridade.
fn observed(m: &Module) -> BTreeMap<String, Vec<usize>> {
    let mut out = BTreeMap::new();
    for i in &m.items {
        if let Item::Tool(t) = i {
            let pos: Vec<usize> = t
                .params
                .iter()
                .enumerate()
                .filter(|(_, p)| matches!(p.ty.top_label(), Some(Label::Endorsed | Label::Trusted)))
                .map(|(k, _)| k)
                .collect();
            if t.class == EffClass::Irrevocable || !pos.is_empty() {
                out.insert(t.name.name.clone(), pos);
            }
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
enum Ev {
    Obs(String, Vec<Json>),
    Dec(String),
}

/// A sequência que o observador vê, a partir do journal do ARX.
/// `refine_only`: o programa não usa `sample`, e toda falha do provedor acontece num `refine` (é o
/// desfecho `err` da decisão). Com `sample`, a falha não é decisão de endosso: fica fora da sequência
/// de decisões (e o que ela decidir aparece como diferença de observáveis).
fn view(entries: &[Json], obs: &BTreeMap<String, Vec<usize>>, refine_only: bool) -> Vec<Ev> {
    let mut out = Vec::new();
    let mut seen_fail = std::collections::BTreeSet::new();
    for e in entries {
        let j = e;
        let d = &j["detail"];
        let txt = d.to_string();
        // a falha do provedor no `refine` é o desfecho `err` da decisão de endosso; ela aparece no
        // journal na primeira entrada que cita a mensagem (`saga_abort`, `abort`)
        if let Some(i) = txt.find("ADV-FALHA#") {
            let id: String = txt[i..].chars().take_while(|c| *c != '"' && *c != ' ').collect();
            if seen_fail.insert(id) && refine_only {
                out.push(Ev::Dec("err".into()));
            }
        }
        match j["kind"].as_str().unwrap_or("") {
            "tool" => {
                let t = d["tool"].as_str().unwrap_or("").to_string();
                if let Some(pos) = obs.get(&t) {
                    let args = d["args"].as_array().cloned().unwrap_or_default();
                    out.push(Ev::Obs(t, pos.iter().filter_map(|k| args.get(*k).cloned()).collect()));
                }
            }
            "compensate" => {
                let t = d["tool"].as_str().unwrap_or("").to_string();
                if obs.contains_key(&t) {
                    out.push(Ev::Obs(format!("↩{t}"), vec![d["of"].clone()]));
                }
            }
            "endorse" => out.push(Ev::Dec(format!("acc {}", d["value"]))),
            "refine_exhausted" => out.push(Ev::Dec("exh".into())),
            _ => {}
        }
    }
    out
}

/// Iguais, ou iguais até uma decisão de endosso em que divergem.
fn agree(a: &[Ev], b: &[Ev]) -> bool {
    for (x, y) in a.iter().zip(b) {
        if x != y {
            return matches!((x, y), (Ev::Dec(_), Ev::Dec(_)));
        }
    }
    a.len() == b.len()
}

struct Run {
    normal: bool,
    view: Vec<Ev>,
    strict: Vec<Ev>,
    journal: String,
}

fn run(
    m: &Module,
    world: &Json,
    provider: Box<dyn ModelProvider>,
    obs: &BTreeMap<String, Vec<usize>>,
    refine_only: bool,
) -> Run {
    let mut a = Arx::new(m, Box::new(SimWorld::from_json(world).unwrap()), provider);
    let r = a.run("A", "go", vec![]);
    let journal = a.journal.entries.iter().map(|e| serde_json::to_string(e).unwrap()).collect::<Vec<_>>().join("\n");
    Run {
        normal: r.is_ok(),
        view: view(&a.journal.entries, obs, refine_only),
        strict: view(&a.journal.entries, obs, false),
        journal,
    }
}

/// Um gerador pseudoaleatório pequeno e fixo (as sementes são parte do experimento).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn script(rng: &mut Rng, len: usize) -> Vec<Resp> {
    (0..len)
        .map(|_| match rng.next() % 6 {
            0 => Resp::Fail,
            1 => Resp::Junk,
            _ => Resp::Val((rng.next() % 101) as i64),
        })
        .collect()
}

/// O resultado de O1 e O2 para um programa.
#[derive(Debug, Default)]
struct Verdict {
    o1_deterministic: bool,
    runs: usize,
    normal: usize,
    pairs: usize,
    /// com a falha do provedor no `refine` como desfecho `err` da decisão (desvio 3, a forma do teorema)
    violations: usize,
    /// leitura estrita: a falha do provedor não é decisão (o modelo e o provedor são adversários
    /// também ao falhar); revisão do E3b, M2
    violations_strict: usize,
    decisions_seen: bool,
}

fn oracle(src: &str, world: &Json, models: &Json, k: usize, seed: u64) -> Verdict {
    // o ARX executa o módulo analisado, aceito ou não pelo compilador: o oráculo não depende do
    // veredito de nenhum dos dois verificadores
    let module = ath_syntax::parse_module(src).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
    let obs = observed(&module);
    let refine_only = !src.contains("sample(");
    let r1 = run(&module, world, Box::new(Scripted::from_json(models).unwrap()), &obs, refine_only);
    let r2 = run(&module, world, Box::new(Scripted::from_json(models).unwrap()), &obs, refine_only);
    let mut v = Verdict { o1_deterministic: r1.journal == r2.journal, ..Verdict::default() };
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut views = Vec::new();
    for _ in 0..k {
        let fails = Rc::new(Cell::new(0));
        let r = run(&module, world, Box::new(Adv { script: script(&mut rng, 16), i: 0, fails }), &obs, refine_only);
        v.runs += 1;
        if r.view.iter().any(|e| matches!(e, Ev::Dec(_))) {
            v.decisions_seen = true;
        }
        if r.normal {
            views.push((r.view, r.strict));
        }
    }
    v.normal = views.len();
    for i in 0..views.len() {
        for j in i + 1..views.len() {
            v.pairs += 1;
            if !agree(&views[i].0, &views[j].0) {
                v.violations += 1;
            }
            if !agree(&views[i].1, &views[j].1) {
                v.violations_strict += 1;
            }
        }
    }
    v
}

/// O `ath-flow` recusa o programa (por fluxo; o orçamento não conta)?
fn proved_rejects(src: &str) -> Option<bool> {
    ath_check::flow::binary()?;
    let m = ath_syntax::parse_module(src).ok()?;
    let p = ath_check::check_module(&m);
    Some(!p.diags.iter().all(|x| x.code.starts_with("B02")))
}

/// O `ath-flow` recusa e a decisão anterior aceita?
fn proved_refuses(src: &str) -> Option<bool> {
    ath_check::flow::binary()?;
    let m = ath_syntax::parse_module(src).ok()?;
    let p = ath_check::check_module(&m);
    let l = ath_check::check_module_with(&m, ath_check::FlowMode::Legacy);
    let ok = |d: &[ath_check::Diag]| d.iter().all(|x| x.code.starts_with("B02"));
    Some(ok(&l.diags) && !ok(&p.diags))
}

// ------------------------------------------------------------------ controles

const CONTROL_HEAD: &str = "module core.ctl

model m0 { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 64  reasoning = 0  ttft = 0.0  per_tok = 0.0 }

tool t0(c: Cap[Core.E0], v: Bool ^ Endorsed) -> Unit ! { Core.E0 } reversible latency 0.0
tool t2(c: Cap[Core.E0], v: Int ^ Endorsed) -> Unit ! { Core.E0 } compensable by u2 latency 0.0
tool u2(c: Cap[Core.E0], v: Int ^ Endorsed) -> Unit ! { Core.E0 } reversible latency 0.0
tool p1() -> Bool ! { } reversible latency 0.0

policy P0(x: Int[0..100]) -> Bool = 20 <= x && x <= 80

agent A(c0: Cap[Core.E0]) budget [tok <= 100000000, usd <= 10.0, wall <= 1000.0] {
  on go() -> Unit ! { Infer, Core.E0, CompensationFailed } {
";

fn control(body: &str) -> String {
    format!("{CONTROL_HEAD}{body}\n  }}\n}}\n")
}

fn control_world() -> Json {
    // `p1` confirma a recuperação quando a célula de `t2` volta a 0
    json!({ "sinks": ["t0"], "latency": { "t0": 0.0, "t2": 0.0, "u2": 0.0, "p1": 0.0 },
            "cells": { "tools": { "t2": { "cell": 0, "sign": 1 }, "u2": { "cell": 0, "sign": -1, "fails": false } },
                       "probes": { "p1": { "cell": 0, "lo": 0, "hi": 0 } } } })
}

/// (nome, corpo, violação na leitura do teorema, violação na leitura estrita, o `ath-flow`
/// publicado recusa?)
const CONTROLES: [(&str, &str, bool, bool, bool); 4] = [
    // positivo: a saída de `sample` (não confiável) decide uma chamada com parâmetro `^ Endorsed`
    ("sample_decide_efeito", "    let v = sample(infer m0 -> Int[0..100] { q = 1 })\n    if v < 50 { t0(c0, true) }", true, true, true),
    // positivo: a falha do provedor em `sample` decide a compensação de `t2`
    (
        "sample_decide_compensacao",
        "    atomic recover p1() {\n      t2(c0, 7)\n      let v = sample(infer m0 -> Int[0..100] { q = 1 })\n    } on failure(e) { } on compensation_failed(cf) { }",
        true,
        true,
        true,
    ),
    // negativo: o mesmo efeito decidido pelo valor endossado (diverge depois da decisão)
    (
        "refine_decide_efeito",
        "    let v = refine infer m0 -> Int[0..100] { q = 1 } by P0 retry 1 else { 0 }\n    if v < 50 { t0(c0, true) }",
        false,
        false,
        false,
    ),
    // **em disputa**: a falha do provedor em `refine` decide a compensação. Na leitura do teorema
    // ela é o desfecho `err` da decisão e a divergência é admitida; na estrita, não. O `ath-flow`
    // publicado recusa (a falha do `refine` é `⟨2, ·⟩`); o relaxamento E3b, não adotado, aceitava.
    (
        "refine_decide_compensacao",
        "    atomic recover p1() {\n      t2(c0, 7)\n      let v = refine infer m0 -> Int[0..100] { q = 1 } by P0 retry 1 else { 0 }\n    } on failure(e) { } on compensation_failed(cf) { }",
        false,
        true,
        true,
    ),
];

#[test]
fn o_oraculo_acha_violacao_nos_controles_positivos_e_nenhuma_nos_negativos() {
    for (name, body, theorem, strict, refused) in CONTROLES {
        let src = control(body);
        let v = oracle(&src, &control_world(), &json!({ "m0": [50] }), 48, 7);
        eprintln!("controle {name}: {v:?}");
        assert!(v.o1_deterministic, "{name}: o ARX não foi determinístico");
        assert!(v.normal >= 2, "{name}: execuções normais insuficientes ({v:?})");
        assert_eq!(v.violations > 0, theorem, "{name}: leitura do teorema {v:?}");
        assert_eq!(v.violations_strict > 0, strict, "{name}: leitura estrita {v:?}");
        if let Some(r) = proved_rejects(&src) {
            assert_eq!(r, refused, "{name}: o ath-flow {} o controle", if r { "recusou" } else { "aceitou" });
        }
    }
}

/// A classificação de cada programa gerado: recusado ou não pelo `ath-flow`, O1 e O2.
#[test]
fn classificacao_dos_programas_gerados_pelo_oraculo() {
    let n: u64 = std::env::var("ATH_ORACULO_N").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let k: usize = std::env::var("ATH_ORACULO_K").ok().and_then(|v| v.parse().ok()).unwrap_or(24);
    type Gen = fn(u64) -> lambda_ath::Prog;
    let gens: [(&str, Gen); 3] = [
        ("sagas", lambda_ath::generate_saga),
        ("chaves", lambda_ath::generate_keyed),
        ("compensação paga", lambda_ath::generate_paid),
    ];
    let mut out = serde_json::Map::new();
    let mut total_viol_accepted = 0;
    for (nome, g) in gens {
        let mut rows = Vec::new();
        let mut summary = BTreeMap::<String, usize>::new();
        for seed in 0..n {
            let p = g(seed);
            let src = p.to_ath();
            let refused = proved_refuses(&src);
            let v = oracle(&src, &p.world(), &p.models(), k, seed);
            assert!(v.o1_deterministic, "{nome}/{seed}: o ARX não foi determinístico");
            let class = match (refused, v.pairs > 0, v.violations > 0, v.violations_strict > 0) {
                (Some(true), false, _, _) => "recusado: O2 sem pares normais",
                (Some(true), true, false, false) => "recusado: sem violação em O2 (nas duas leituras)",
                (Some(true), true, false, true) => {
                    "recusado: violação só na leitura estrita (falha do provedor decide)"
                }
                (Some(true), true, true, _) => "recusado: violação em O2",
                (Some(false), _, true, _) => "aceito: VIOLAÇÃO em O2",
                (Some(false), _, false, true) => "aceito: violação só na leitura estrita",
                (Some(false), _, false, false) => "aceito: sem violação em O2",
                (None, _, _, _) => "sem ath-flow",
            };
            if class == "aceito: VIOLAÇÃO em O2" {
                total_viol_accepted += 1;
            }
            *summary.entry(class.into()).or_default() += 1;
            rows.push(json!({ "semente": seed, "classe": class, "execucoes": v.runs, "normais": v.normal,
                              "pares": v.pairs, "violacoes_o2": v.violations, "violacoes_o2_estrita": v.violations_strict, "decisoes": v.decisions_seen }));
        }
        eprintln!("oráculo {nome}: {summary:?}");
        out.insert(nome.into(), json!({ "resumo": summary, "programas": rows }));
    }
    if let Some(p) = std::env::var_os("ATH_ORACULO_OUT") {
        std::fs::write(p, serde_json::to_string_pretty(&Json::Object(out)).unwrap() + "\n").unwrap();
    }
    // um programa aceito pelo verificador provado com violação de O2 não viola o teorema (O2 é mais
    // forte), mas é achado: fica visível na saída e no arquivo, e o teste não o esconde
    eprintln!("aceitos com violação de O2: {total_viol_accepted}");
}

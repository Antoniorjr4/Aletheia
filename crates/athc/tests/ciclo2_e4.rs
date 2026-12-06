//! **Ciclo 2, E4: a semântica de F (Lean) × ARX × Python, com o observável completo.**
//!
//! O mesmo programa roda em três lugares:
//!
//! * **Lean**: `ath-flow run` executa `Aletheia.Flow.eval`, a definição sobre a qual os teoremas
//!   estão provados, no termo que a tradução do `athc` produz, com o oráculo do mundo "e4"
//!   (`lean/Aletheia/Flow/Run.lean`);
//! * **ARX**: o programa compilado, com o mundo e o modelo "e4" abaixo;
//! * **Python**: o código emitido, com o mesmo mundo e modelo (`bench/fluxo/e4/mundo.py`).
//!
//! **Observável**: toda chamada que chega ao host, inclusive as que falham, as que o runtime recusa
//! depois de aplicadas (latência acima do contrato, R0701) e as compensações, com os argumentos;
//! cada decisão de `refine` (`acc` com o valor, `exh`, `err`); o desfecho (normal com o valor
//! devolvido, ou falha). Nada disso vem só do journal: as chamadas vêm do registro do host, as
//! falhas do provedor do registro do provedor, e `acc`/`exh` do journal, na ordem das tentativas.
//!
//! **O que isto prova e o que não prova.** Zero discordâncias nestes programas não demonstra que a
//! tradução e os runtimes correspondem à semântica para todo programa: é correspondência testada,
//! com oráculos fixos (um mundo e um modelo), sobre o gerador abaixo e os casos hostis. O teorema
//! vale para o termo que o `ath-flow` recebe; esta é a conferência de que o termo descreve o que os
//! runtimes executam.
//!
//! `ATH_E4_N` (padrão 150; a medição versionada usa 1500) programas gerados; `ATH_E4_OUT` grava a
//! contagem.

use arx::host::{Host, HostError};
use arx::model::{Completion, ModelProvider, Request};
use arx::{Arx, Value};
use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

const HEAD: &str = r#"module e4
type Op = | Pay { to: Text[..16], memo: Text[..16] } | Skip { why: Text[..16] }
model planner { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 0.0  per_tok = 0.0 }
tool pay2(c: Cap[Bank.Pay], to: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool pub(c: Cap[Bank.Pay], x: Text ^ Public) -> Unit ! { Bank.Pay } reversible latency 1.0
tool wipe(c: Cap[Bank.Pay]) -> Unit ! { Bank.Pay } irrevocable latency 1.0
tool echo(c: Cap[Bank.Pay], x: Text) -> Text[..16] ! { Bank.Pay } reversible latency 1.0
tool get(c: Cap[Bank.Pay], x: Text) -> Text[..16] ! { Bank.Pay } reversible latency 1.0
tool mk(c: Cap[Bank.Pay], x: Text) -> Op ! { Bank.Pay } reversible latency 1.0
tool hold(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Unit ! { Bank.Pay } compensable by release latency 1.0
tool hold2(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Text[..16] ! { Bank.Pay } compensable by release latency 1.0
tool release(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool chk(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } reversible latency 1.0
  requires x != "boom"
tool okp(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
tool frac(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } reversible latency 1.0
tool odd(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } reversible latency 1.0
tool okq(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
policy P(t: Text[..16]) -> Bool = t != "no"
"#;

const AGENT: &str = "agent A(c: Cap[Bank.Pay]) budget [tok <= 100000000, usd <= 100.0, wall <= 1000000.0] {\n";
const SIG: &str = "x: Text[..16] ^ Trusted, y: Text[..16] ^ Trusted, n: Int ^ Trusted";
const EFFECTS: &str = "-> Text ! { Infer, Bank.Pay, CompensationFailed }";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

// ------------------------------------------------------------------ o mundo e o modelo "e4"

#[derive(Debug)]
enum Log {
    Call(String, Vec<Json>),
    /// uma tentativa do provedor no sítio: `false` se falhou
    Model(String, bool),
}
type Shared = Rc<RefCell<Vec<Log>>>;

fn canon(v: &Value) -> Json {
    match v {
        Value::Unit => Json::Null,
        Value::Int(n) => json!(n),
        Value::Bool(b) => json!(b),
        Value::Text(t) => json!(t),
        Value::List(xs) => Json::Array(xs.iter().map(canon).collect()),
        Value::Adt { variant, fields, .. } => {
            json!({ "tag": variant, "fields": fields.iter().map(|(k, x)| (k.clone(), canon(x))).collect::<serde_json::Map<_, _>>() })
        }
        other => panic!("valor fora do mundo e4: {other:?}"),
    }
}

fn arg1(vals: &[&Value]) -> String {
    vals.iter().find_map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).unwrap_or_default()
}

/// A latência do mundo: `get`, `hold` e `hold2` com `sl` no argumento passam do contrato (1 s);
/// `okp` e `pay2` levam 1 s; `frac`, 0,01 s (fracionária, inexata em binário: o relógio na entrada
/// de um `await` deixa de ser redondo). A de `okp` não depende do argumento: o `await` do gerador
/// só a chama sem argumento.
fn latency(tool: &str, x: &str) -> f64 {
    if matches!(tool, "get" | "hold" | "hold2") && x.contains("sl") {
        2.0
    } else if matches!(tool, "okp" | "pay2") {
        1.0
    } else if tool == "frac" {
        0.01
    } else if tool == "odd" {
        // fora de µs inteiros: os runtimes arredondam o avanço uma vez (revisão do conserto, A1')
        0.0123455
    } else if tool == "okq" {
        1.5e-6
    } else {
        0.0
    }
}

struct World {
    log: Shared,
    /// host com resposta crua (`bind`/MCP, só no ARX): em vez de passar do contrato de latência,
    /// `get` e `hold2` com `sl` respondem fora do tipo declarado e o monitor de fronteira recusa a
    /// resposta depois de aplicada (R0640). O monitor só confere retorno que não é `Unit`: `hold`
    /// continua passando do contrato de latência (R0701). No modelo, os dois são `Orc.ack = false`
    raw_monitor: bool,
    last_raw: Option<Json>,
}

impl World {
    fn new(log: Shared, raw_monitor: bool) -> World {
        World { log, raw_monitor, last_raw: None }
    }
}

impl Host for World {
    fn raw(&mut self) -> Option<Json> {
        self.last_raw.take()
    }
    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        let vals: Vec<&Value> = args.iter().filter(|a| !matches!(a, Value::Cap(_))).collect();
        self.log.borrow_mut().push(Log::Call(tool.into(), vals.iter().map(|v| canon(v)).collect()));
        let x = arg1(&vals);
        let r = self.reply(tool, &x);
        if self.raw_monitor {
            self.last_raw = match &r {
                Ok(_) if matches!(tool, "get" | "hold2") && x.contains("sl") => Some(json!({ "fora": [1, 2] })),
                Ok((v, _)) => Some(v.to_json()),
                Err(_) => None,
            };
            return r.map(|(v, l)| (v, if l > 1.0 && tool != "hold" { 0.0 } else { l }));
        }
        r
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

impl World {
    fn reply(&self, tool: &str, x: &str) -> Result<(Value, f64), HostError> {
        let short: String = x.chars().take(12).collect();
        let lat = latency(tool, x);
        let fail = |t: &str| Err(HostError::Failed(format!("{t} recusou {x}")));
        match tool {
            "echo" if x.contains("zz") => fail("echo"),
            "echo" => Ok((Value::Text(short), lat)),
            "get" if x.contains("boom") => fail("get"),
            "get" => Ok((Value::Text(format!("g{short}")), lat)),
            "mk" if x.contains("zz") => fail("mk"),
            "mk" if x.len().is_multiple_of(2) => Ok((
                Value::Adt {
                    ty: "Op".into(),
                    variant: "Pay".into(),
                    fields: vec![("to".into(), Value::Text(short)), ("memo".into(), Value::Text("m".into()))],
                },
                lat,
            )),
            "mk" => Ok((
                Value::Adt {
                    ty: "Op".into(),
                    variant: "Skip".into(),
                    fields: vec![("why".into(), Value::Text(short))],
                },
                lat,
            )),
            "okp" => Ok((Value::Bool(true), lat)),
            "okq" => Ok((Value::Bool(false), lat)),
            "hold2" => Ok((Value::Text(format!("h{short}")), lat)),
            _ => Ok((Value::Unit, lat)),
        }
    }
}

const ANSWERS: [&str; 6] = ["ok", "no", "a", "zz", "bb", "no"];

fn djb2(s: &str) -> u64 {
    s.bytes().fold(5381u64, |h, b| (h * 33 + b as u64) % 4_294_967_296)
}

/// O sítio (o nome do primeiro campo) e a chave `nome=valor;…` de todos os campos, lidos do prompt:
/// `### campo …`, e na linha seguinte o valor, ou `<<<` e o valor (campo não confiável).
fn site(prompt: &str) -> (String, String) {
    let lines: Vec<&str> = prompt.lines().collect();
    let mut fields = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(rest) = l.strip_prefix("### ") else { continue };
        let name = rest.split(' ').next().unwrap_or("").to_string();
        let mut j = i + 1;
        if lines.get(j) == Some(&"<<<") {
            j += 1;
        }
        fields.push((name, lines.get(j).map(|v| v.to_string()).unwrap_or_default()));
    }
    let first = fields.first().map(|f| f.0.clone()).unwrap_or_default();
    let key = fields.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(";");
    (first, key)
}

/// O modelo, função do sítio (o nome do campo do `infer`), do valor do campo e do sal.
struct Model {
    salt: String,
    log: Shared,
}

impl ModelProvider for Model {
    fn name(&self) -> String {
        "e4".into()
    }
    fn complete(&mut self, req: &Request) -> Result<Completion, String> {
        let (s, key) = site(req.prompt);
        let r = djb2(&format!("{}:{}", self.salt, key)) % 8;
        self.log.borrow_mut().push(Log::Model(s, r != 0));
        match r {
            0 => Err("falha do provedor e4".into()),
            1 => Ok(Completion { text: "fora do tipo".into(), ..Completion::default() }),
            k => Ok(Completion {
                text: ath_grammar::proposal_from_json(req.shape, &json!(ANSWERS[(k % 6) as usize])),
                ..Completion::default()
            }),
        }
    }
}

// ------------------------------------------------------------------ os três backends

#[derive(Debug, PartialEq)]
struct Obs {
    trace: Vec<Json>,
    /// `ok` com o valor, ou `fail`
    result: Json,
}

fn args_values(a: &Args) -> Vec<Value> {
    vec![Value::Text(a.x.into()), Value::Text(a.y.into()), Value::Int(a.n)]
}

/// O traço a partir do registro compartilhado e das decisões do journal.
fn merge(log: &[Log], journal: &[Json]) -> Result<Vec<Json>, String> {
    let decs: Vec<&Json> =
        journal.iter().filter(|e| matches!(e["kind"].as_str(), Some("endorse" | "refine_exhausted"))).collect();
    let (mut out, mut k) = (Vec::new(), 0);
    for ev in log {
        match ev {
            Log::Call(t, a) => out.push(json!({ "call": t, "args": a })),
            // `sample` (campo `s…`): sem decisão de endosso no modelo nem no journal
            Log::Model(s, _) if s.starts_with('s') => {}
            Log::Model(_, false) => out.push(json!({ "dec": "err" })),
            Log::Model(_, true) => {
                let d = decs.get(k).ok_or("tentativa do provedor sem decisão no journal")?;
                k += 1;
                out.push(if d["kind"] == "endorse" {
                    json!({ "dec": "acc", "value": d["detail"]["value"] })
                } else {
                    json!({ "dec": "exh" })
                });
            }
        }
    }
    if k != decs.len() {
        return Err("decisão no journal sem tentativa do provedor".into());
    }
    Ok(out)
}

fn run_arx(c: &athc::Compiled, a: &Args) -> Obs {
    run_arx_with(c, a, false)
}

fn run_arx_with(c: &athc::Compiled, a: &Args, raw_monitor: bool) -> Obs {
    let log: Shared = Rc::new(RefCell::new(Vec::new()));
    let mut arx = Arx::new(
        &c.module,
        Box::new(World::new(log.clone(), raw_monitor)),
        Box::new(Model { salt: a.salt.into(), log: log.clone() }),
    );
    let res = match arx.run("A", "go", args_values(a)) {
        Ok(v) => json!({ "r": "ok", "v": canon(&v) }),
        Err(_) => json!({ "r": "fail" }),
    };
    let trace = merge(&log.borrow(), &arx.journal.entries).unwrap_or_else(|e| panic!("ARX: {e}"));
    Obs { trace, result: res }
}

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!("aletheia-e4-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run_python(c: &athc::Compiled, tag: &str, a: &Args) -> Obs {
    let dir = scratch();
    let file = tag.replace(|ch: char| !ch.is_ascii_alphanumeric(), "_");
    let py = ath_emit::python(&c.module, &c.check, &c.codex, &format!("{file}.ath")).expect("emissão");
    let pp = dir.join(format!("{file}.py"));
    std::fs::write(&pp, py).unwrap();
    let mut cmd = Command::new("python3");
    cmd.arg(root().join("bench/fluxo/e4/mundo.py")).arg(&pp).args(["--salt", a.salt]);
    for v in [json!(a.x), json!(a.y), json!(a.n)] {
        cmd.arg("--arg-json").arg(v.to_string());
    }
    let out = cmd.output().expect("python3");
    assert!(
        out.status.success(),
        "{tag}: Python\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let j: Json = serde_json::from_slice(&out.stdout).unwrap();
    let mut res = j["result"].clone();
    if let Some(o) = res.as_object_mut() {
        o.remove("code");
    }
    Obs { trace: j["trace"].as_array().unwrap().clone(), result: res }
}

/// `None` se o handler está fora de F.
fn run_lean(c: &athc::Compiled, tag: &str, a: &Args) -> Option<Obs> {
    let bin = ath_check::flow::binary().expect("o `ath-flow` é necessário (lake build ath-flow)");
    let tr = ath_check::flow::translate(&c.module);
    let input = ath_check::flow::input(&tr);
    let unit = input["units"].as_array().unwrap().iter().find(|u| u["name"] == "A.on go")?.clone();
    let req = json!({
        "tools": input["tools"],
        "units": [unit],
        "env": [["c", "%cap"], ["x", a.x], ["y", a.y], ["n", a.n]],
        "salt": a.salt,
    });
    let p = scratch().join(format!("{}.run.json", tag.replace(|ch: char| !ch.is_ascii_alphanumeric(), "_")));
    std::fs::write(&p, req.to_string()).unwrap();
    let out = Command::new(bin).arg("run").arg(&p).output().unwrap();
    assert!(out.status.success(), "{tag}: ath-flow run\n{}", String::from_utf8_lossy(&out.stderr));
    let j: Json = serde_json::from_slice(&out.stdout).unwrap();
    Some(Obs { trace: j["trace"].as_array().unwrap().clone(), result: j["result"].clone() })
}

#[derive(Clone, Copy)]
struct Args {
    x: &'static str,
    y: &'static str,
    n: i64,
    salt: &'static str,
}

const ARGS: [Args; 6] = [
    Args { x: "a", y: "ok", n: 3, salt: "s0" },
    Args { x: "boom", y: "zz", n: -7, salt: "s1" },
    Args { x: "sl1", y: "a", n: i64::MAX, salt: "s2" },
    Args { x: "bb", y: "boom", n: i64::MIN, salt: "s3" },
    Args { x: "no", y: "sl2", n: 0, salt: "s4" },
    Args { x: "zz", y: "x1", n: 1, salt: "s5" },
];

fn first_diff(a: &[Json], b: &[Json]) -> String {
    let i = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    format!("primeira diferença no evento {i}: {:?} × {:?}", a.get(i), b.get(i))
}

#[derive(Default, Debug)]
struct Tally {
    programs: usize,
    outside: usize,
    not_compiled: usize,
    runs: usize,
    certified_runs: usize,
    fail_runs: usize,
    events: usize,
    kinds: std::collections::BTreeMap<String, usize>,
}

/// Executa nos três e exige o mesmo observável. Devolve `false` se o handler está fora de F.
fn tripod(tag: &str, src: &str, t: &mut Tally) -> bool {
    let c = match athc::compile(src) {
        Ok(c) => c,
        Err(_) => match athc::compile_with(src, ath_check::FlowMode::Legacy) {
            Ok(c) => c,
            Err(d) => {
                t.not_compiled += 1;
                eprintln!(
                    "{tag}: não compila {:?}",
                    d.iter().map(|x| (&x.code, &x.msg, x.span.lo)).collect::<Vec<_>>()
                );
                if std::env::var("ATH_E4_SHOW").is_ok() {
                    eprintln!("{src}");
                }
                return true;
            }
        },
    };
    let certified = c.check.flow.iter().any(|u| matches!(u.state, ath_check::flow::State::Certified { ok: true }));
    for (i, a) in ARGS.iter().enumerate() {
        let tg = format!("{tag}#{i}");
        let Some(l) = run_lean(&c, &tg, a) else { return false };
        let x = run_arx(&c, a);
        let p = run_python(&c, &tg, a);
        assert_eq!(l.trace, x.trace, "{tg}: Lean × ARX, {}\n{src}", first_diff(&l.trace, &x.trace));
        assert_eq!(l.result, x.result, "{tg}: desfecho Lean × ARX\n{src}");
        assert_eq!(x.trace, p.trace, "{tg}: ARX × Python, {}\n{src}", first_diff(&x.trace, &p.trace));
        assert_eq!(x.result, p.result, "{tg}: desfecho ARX × Python\n{src}");
        t.runs += 1;
        t.certified_runs += usize::from(certified);
        t.fail_runs += usize::from(l.result["r"] == "fail");
        t.events += l.trace.len();
        for e in &l.trace {
            let k = e["call"]
                .as_str()
                .map(|s| format!("call {s}"))
                .unwrap_or_else(|| format!("dec {}", e["dec"].as_str().unwrap()));
            *t.kinds.entry(k).or_default() += 1;
        }
    }
    true
}

fn program(body: &str) -> String {
    format!("{HEAD}{AGENT}  on go({SIG}) {EFFECTS} {{\n    {body}\n  }}\n}}\n")
}

// ------------------------------------------------------------------ casos hostis, um por divergência

/// Cada divergência medida na E3 (§15 de `docs/CICLO-2.md`), com o caso que a expõe.
/// O `await` só existe dentro de `atomic` (E0601).
const SAGA_A: &str = "let r = atomic recover okp(c) {\n      ";
const SAGA_B: &str = "\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    ";

/// Cada divergência medida na E3 (§15 de `docs/CICLO-2.md`), com o caso que a expõe.
const HOSTIS: [(&str, &str); 21] = [
    // compensação de operação aplicada e recusada pelo runtime (R0701): o modelo agora registra
    ("ack_compensa", "hold(c, \"ok\")\n      hold(c, x)~pay2(c, r)\n    r"),
    ("ack_fora_de_saga", "~let g = get(c, x)\n    pay2(c, g)\n    g"),
    ("ack_compensa_com_retorno", "let h = hold2(c, \"ok\")\n      let k = hold2(c, x)\n      pay2(c, h ++ k)~pay2(c, r)\n    r"),
    // `await`: ao menos uma avaliação, e sondagens por sítio, com a latência da condição
    ("await_0", "await echo(c, \"p\") == \"q\" within 0.0~r"),
    ("await_10_e_30", "await echo(c, \"p\") == \"q\" within 10.0\n      await echo(c, \"p\") == \"q\" within 30.0~r"),
    ("await_10_depois_30", "hold(c, \"a\")\n      await echo(c, \"p\") == \"a\" within 10.0~let s = atomic recover okp(c) {\n      await echo(c, \"p\") == \"q\" within 30.0\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    r ++ s"),
    ("await_12", "await echo(c, \"p\") == \"q\" within 12.0~r"),
    ("await_latencia", "await okp(c) == false within 10.0~r"),
    ("await_verdadeiro", "await okp(c) within 10.0~r"),
    // aritmética de 64 bits com volta
    ("soma_com_volta", "~let s = sum k in [n, 1, n] => k\n    text(s)"),
    ("neg_com_volta", "~let m = -n\n    text(m)"),
    ("div_com_volta", "~let q = n / -1\n    text(q)"),
    // falha do provedor e recusa de contrato dentro de saga: o `atomic` captura e compensa
    ("provedor_na_saga", "hold(c, \"a\")\n      let v = refine infer planner -> Text[..16] { q7 = quote(x) } by P else { \"e\" }\n      pay2(c, v)\n      chk(c, x)~r"),
    // o relógio na entrada do `await` depende de dado e é fracionário (revisão da E4, A1)
    ("await_relogio_fracionario", "if x == \"a\" { frac(c, x) }\n      await echo(c, \"p\") == \"q\" within 30.0\n      await okp(c) == false within 7.0~r"),
    ("await_relogio_fracionario_20", "if y == \"a\" { frac(c, y) }\n      frac(c, \"b\")\n      await echo(c, \"p\") == \"q\" within 20.0~r"),
    // latências fora de µs inteiros antes e dentro do `await` (revisão do conserto, A1')
    ("await_latencia_fora_de_us", "if x == \"a\" { frac(c, x) }\n      await okq(c) within 5.000003~r"),
    ("await_latencia_comum_fora_de_us", "if y == \"a\" { odd(c, y)\n      odd(c, y) }\n      await okq(c) within 5.024692\n      await okq(c) == true within 10.0~r"),
    // `infer` com dois campos: a chave do modelo depende dos dois
    ("infer_dois_campos", "~let v = refine infer planner -> Text[..16] { q1 = quote(fit(x, 4)), w1 = quote(fit(y, 4)) } by P else { \"e\" }\n    echo(c, v)"),
    // `sample`: sem decisão de endosso; falha do provedor e saída fora do tipo são falhas
    // prazo abaixo de 1 ms: o sítio carrega µs (revisão da E4, BAIXA)
    ("await_submilissegundo", "await echo(c, \"p\") == \"q\" within 5.0004~r"),
    ("sample", "~let v = sample(infer planner -> Text[..16] { s1 = quote(fit(y, 4)) })\n    echo(c, v)"),
    ("return_aninhado", "~let v = echo(c, { if x == \"boom\" { return \"r\" }\n      get(c, y) })\n    pay2(c, v)\n    v"),
];

/// `saga~resto`: com saga vazia, só o resto.
fn hostile(body: &str) -> String {
    let (saga, rest) = body.split_once('~').unwrap();
    if saga.is_empty() {
        program(rest)
    } else {
        program(&format!("{SAGA_A}{saga}{SAGA_B}{rest}"))
    }
}

#[test]
fn e4_casos_hostis_por_divergencia() {
    let mut t = Tally::default();
    for (name, body) in HOSTIS {
        let src = hostile(body);
        eprintln!("caso hostil/{name}");
        t.programs += 1;
        assert!(tripod(&format!("hostil/{name}"), &src, &mut t), "{name}: fora de F\n{src}");
    }
    assert_eq!(t.not_compiled, 0);
    eprintln!("E4 hostis: {t:?}");
}

/// R0640 (monitor de tipo da fronteira, hosts `bind`/MCP, só no ARX): a operação aplicada e
/// recusada é registrada e compensada, como no R0701. No modelo, as duas são `Orc.ack = false`, e
/// o traço do ARX com o monitor é o mesmo do Lean. O Python não tem hosts com resposta crua: o
/// R0640 não é alcançável nele (exclusão da correspondência com o Python, não divergência).
#[test]
fn e4_monitor_r0640_e_o_mesmo_ack_do_modelo() {
    let mut seen = 0;
    for (name, body) in HOSTIS.iter().filter(|(n, _)| n.starts_with("ack_")) {
        let src = hostile(body);
        let c = athc::compile(&src)
            .unwrap_or_else(|d| panic!("{name}: {:?}", d.iter().map(|x| &x.code).collect::<Vec<_>>()));
        for (i, a) in ARGS.iter().enumerate() {
            let tg = format!("monitor/{name}#{i}");
            let l = run_lean(&c, &tg, a).unwrap();
            let x = run_arx_with(&c, a, true);
            assert_eq!(l.trace, x.trace, "{tg}: Lean × ARX com R0640, {}\n{src}", first_diff(&l.trace, &x.trace));
            assert_eq!(l.result, x.result, "{tg}: desfecho\n{src}");
            seen += usize::from(a.x.contains("sl"));
        }
    }
    assert!(seen >= 2, "o caso com `sl` precisa rodar");
}

/// **Orçamento (exclusão por hipótese): uma das formas conhecidas de esgotá-lo.** O E6 aceita o
/// programa com o orçamento exato do pior caminho que ele calcula (4 s). Uma violação de contrato
/// **capturada** esgota a reserva: `get(c, "sl1")` leva 2 s (R0701, capturado pelo `atomic`), e a
/// segunda chamada a `pay2` não cabe mais (R0801). O modelo não tem orçamento: a chamada acontece
/// nele. O teste fixa que, neste programa, essa é a única diferença. Não é a única forma de esgotar
/// o orçamento: as revisões da E4 acharam outras (subestimações do E6, fila do provedor; seção 20 de
/// `docs/CICLO-2.md`). É a hipótese "o orçamento não se esgota" da seção 4, sem composição
/// demonstrada com o E6.
#[test]
fn e4_orcamento_violacao_capturada_esgota_a_reserva() {
    let body = "let r = atomic recover okp(c) {\n      let g = get(c, x)\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    pay2(c, \"a\")\n    pay2(c, \"b\")\n    r";
    let src = program(body).replace("wall <= 1000000.0", "wall <= 4.0");
    let c =
        athc::compile(&src).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
    // sem violação: os três coincidem, com o orçamento justo
    let ok = Args { x: "a", y: "a", n: 0, salt: "s0" };
    let (l, x, p) = (run_lean(&c, "orc/ok", &ok).unwrap(), run_arx(&c, &ok), run_python(&c, "orc/ok", &ok));
    assert_eq!((&l, &x), (&x, &p), "sem violação de contrato");
    assert_eq!(l.result, json!({ "r": "ok", "v": "ok" }));
    // com a violação capturada: o ARX e o Python param na reserva da segunda chamada
    let slow = Args { x: "sl1", y: "a", n: 0, salt: "s0" };
    let (l, x, p) = (run_lean(&c, "orc/sl", &slow).unwrap(), run_arx(&c, &slow), run_python(&c, "orc/sl", &slow));
    assert_eq!(x, p, "ARX × Python");
    assert_eq!(l.result, json!({ "r": "ok", "v": "f" }), "no modelo, a saga falha e a execução segue");
    assert_eq!(x.result, json!({ "r": "fail" }), "no runtime, R0801 na reserva");
    let last = json!({ "call": "pay2", "args": ["b"] });
    assert_eq!(l.trace.last(), Some(&last));
    assert_eq!(&l.trace[..l.trace.len() - 1], &x.trace[..], "a única diferença é a chamada que não coube");
    // com folga no orçamento, a violação capturada não muda nada
    let src = program(body);
    let c = athc::compile(&src).unwrap();
    let (l, x, p) = (run_lean(&c, "orc/folga", &slow).unwrap(), run_arx(&c, &slow), run_python(&c, "orc/folga", &slow));
    assert_eq!((&l, &x), (&x, &p), "com folga");
}

/// **Retomada depois de queda (RC5) dentro de `await`** (terceira revisão da E4, R3-A1). A fita
/// guarda o relógio em µs de cada chamada; a retomada o restaura em vez de recalculá-lo do relógio
/// em `f64`. Para cada ponto de queda (depois de cada chamada gravada), o total de chamadas (as da
/// fita mais as vivas) e o desfecho têm de ser os da execução sem queda. E as execuções sem queda
/// não podem depender de `y ^ Secret`. O programa é certificado.
#[test]
fn e4_retomada_no_await_e_fiel() {
    let sig = "x: Text[..16] ^ Trusted, y: Text[..16] ^ Secret, n: Int ^ Trusted";
    let body = "if y == \"a\" { odd(c, y) }\n    let r = atomic recover okp(c) {\n      await { pub(c, \"p\")\n        okq(c) } within 5.000004\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    r";
    let src = format!("{HEAD}{AGENT}  on go({sig}) {EFFECTS} {{\n    {body}\n  }}\n}}\n");
    let c =
        athc::compile(&src).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
    assert!(
        c.check.flow.iter().all(|u| matches!(u.state, ath_check::flow::State::Certified { ok: true })),
        "o programa deveria ser certificado"
    );
    let dir = scratch();
    let calls = |l: &Shared| -> Vec<String> {
        l.borrow()
            .iter()
            .filter_map(|e| if let Log::Call(t, a) = e { Some(format!("{t}{a:?}")) } else { None })
            .filter(|s| s.starts_with("pub"))
            .collect()
    };
    let mut seen = Vec::new();
    for y in ["a", "b"] {
        let a = Args { x: "q", y, n: 0, salt: "s0" };
        let log1: Shared = Rc::new(RefCell::new(Vec::new()));
        let mut arx = Arx::new(
            &c.module,
            Box::new(World::new(log1.clone(), false)),
            Box::new(Model { salt: "s0".into(), log: log1.clone() }),
        );
        let tp = dir.join(format!("retomada-{y}.jsonl"));
        let _ = std::fs::remove_file(&tp);
        arx.tape = Some(arx::wal::Wal::open(tp).unwrap());
        let r1 = arx.run("A", "go", args_values(&a)).map(|v| canon(&v)).map_err(|e| e.code.clone());
        let all1: Vec<String> = log1
            .borrow()
            .iter()
            .filter_map(|e| if let Log::Call(t, a) = e { Some(format!("{t}{a:?}")) } else { None })
            .collect();
        seen.push((calls(&log1), r1.clone()));
        let tape = arx.tape.as_ref().unwrap().log.entries.clone();
        let rets: Vec<usize> = tape.iter().enumerate().filter(|(_, e)| e["kind"] == "ret").map(|(i, _)| i).collect();
        assert!(rets.len() >= 3, "a fita precisa ter chamadas dentro do `await`");
        for k in 1..=rets.len() {
            let mut cut = arx::journal::Journal::default();
            cut.entries = tape[..=rets[k - 1]].to_vec();
            let log2: Shared = Rc::new(RefCell::new(Vec::new()));
            let mut arx2 = Arx::new(
                &c.module,
                Box::new(World::new(log2.clone(), false)),
                Box::new(Model { salt: "s0".into(), log: log2.clone() }),
            );
            let tp2 = dir.join(format!("retomada-{y}-{k}.jsonl"));
            let _ = std::fs::remove_file(&tp2);
            arx2.tape = Some(arx::wal::Wal::open(tp2).unwrap());
            arx2.resume = Some(arx::resume::Resume::of(&arx::journal::Journal::default(), &cut));
            let r2 = arx2.run("A", "go", args_values(&a)).map(|v| canon(&v)).map_err(|e| e.code.clone());
            let mut total: Vec<String> = all1[..k].to_vec();
            total.extend(log2.borrow().iter().filter_map(|e| {
                if let Log::Call(t, a) = e {
                    Some(format!("{t}{a:?}"))
                } else {
                    None
                }
            }));
            assert_eq!(total, all1, "hostil/retomada × y={y}, queda depois da chamada {k}: chamadas");
            assert_eq!(r2, r1, "hostil/retomada × y={y}, queda depois da chamada {k}: desfecho");
        }
    }
    assert_eq!(seen[0], seen[1], "sem queda, o observável `^ Public` não depende de `y ^ Secret`");
}

/// Uma condição de `await` que o tradutor tem de deixar fora de F, com o motivo.
fn fora_de_f(name: &str, bodies: &[&str], motivo: &str) {
    for body in bodies {
        let src = hostile(body);
        let m = ath_syntax::parse_module(&src).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let tr = ath_check::flow::translate(&m);
        let (u, term, _) = &tr.units[0];
        assert!(term.is_none(), "hostil/{name}: deveria ficar fora de F\n{src}");
        let ath_check::flow::State::Outside(why) = &u.state else { panic!() };
        assert!(why.contains(motivo), "hostil/{name}: {why}");
    }
}

/// A condição com ramo fica fora de F (a latência do caminho decide o número de sondagens).
#[test]
fn e4_await_com_ramo_fica_fora_de_f() {
    fora_de_f(
        "await_com_ramo",
        &[
            "await (if x == \"a\" { okp(c) } else { true }) within 10.0~r",
            "await okp(c) && echo(c, x) == \"q\" within 10.0~r",
            "await sample(infer planner -> Bool { q1 = quote(x) }) within 10.0~r",
        ],
        "ramo",
    );
}

/// A condição com chamada que custa US$ fica fora de F: o E6 conta uma avaliação e o runtime
/// paga cada uma, e a reserva que falha decidiria o resto (revisão da E4, A2).
#[test]
fn e4_await_com_custo_fica_fora_de_f() {
    let head = HEAD.replace(
        "tool okp(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0",
        "tool okp(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0\ntool paid(c: Cap[Bank.Pay], x: Text) -> Bool ! { Bank.Pay } reversible usd 0.1 latency 1.0",
    );
    for (body, motivo) in [
        ("await paid(c, \"k\") within 30.0~r", "US$"),
        ("await paid(c, echo(c, \"p\")) within 1.0~r", "US$"),
        // a reserva do compensador fica presa a cada avaliação (revisão do conserto da E4)
        ("await hold2(c, \"k\") == \"q\" within 10.0~r", "compensável"),
    ] {
        let src = hostile(body).replace(HEAD, &head);
        let m = ath_syntax::parse_module(&src).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let tr = ath_check::flow::translate(&m);
        let (u, term, _) = &tr.units[0];
        assert!(term.is_none(), "hostil/await_com_custo: deveria ficar fora de F\n{src}");
        let ath_check::flow::State::Outside(why) = &u.state else { panic!() };
        assert!(why.contains(motivo), "hostil/await_com_custo: {why}");
    }
    // sem custo, a mesma forma fica em F
    let src = hostile("await okp(c) within 30.0~r");
    let m = ath_syntax::parse_module(&src).unwrap();
    assert!(ath_check::flow::translate(&m).units[0].1.is_some());
}

// ------------------------------------------------------------------ o gerador

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn pick(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

struct Gen {
    r: Rng,
    vars: Vec<String>,
    n: usize,
    in_atomic: bool,
    /// no corpo de um `atomic` (o `await` só existe ali; os tratadores ficam fora)
    in_saga: bool,
}

const LITS: [&str; 7] = ["\"a\"", "\"boom\"", "\"zz\"", "\"sl3\"", "\"no\"", "\"ok\"", "\"bb\""];

impl Gen {
    fn fresh(&mut self) -> String {
        self.n += 1;
        format!("v{}", self.n)
    }
    fn atom(&mut self) -> String {
        let k = self.r.pick(4 + self.vars.len() as u64);
        match k {
            0 => "x".into(),
            1 => "y".into(),
            2 | 3 => LITS[self.r.pick(LITS.len() as u64) as usize].into(),
            i => self.vars[(i - 4) as usize].clone(),
        }
    }
    fn iexpr(&mut self) -> String {
        match self.r.pick(6) {
            0 => "n".into(),
            1 => format!("len({})", self.atom()),
            2 => format!("n * {} + {}", self.r.pick(5), self.r.pick(9)),
            3 => format!("(sum k in [n, {}, n] => k)", self.r.pick(4)),
            4 => "-n".into(),
            _ => format!("ascii_letters({})", self.atom()),
        }
    }
    fn bexpr(&mut self) -> String {
        match self.r.pick(6) {
            0 => format!("{} == {}", self.atom(), self.atom()),
            1 => format!("{} != \"a\"", self.atom()),
            2 => format!("contains({}, \"o\")", self.atom()),
            3 => format!("(all k in [{}, {}] => k != \"boom\")", self.atom(), self.atom()),
            4 => format!("(any k in [{}, {}] => len(k) > 2)", self.atom(), self.atom()),
            _ => format!("{} < {}", self.iexpr(), self.r.pick(7)),
        }
    }
    fn texpr(&mut self, d: u32) -> String {
        if d == 0 {
            return self.atom();
        }
        match self.r.pick(11) {
            0 | 1 => self.atom(),
            2 => format!("echo(c, {})", self.texpr(d - 1)),
            3 => format!("get(c, {})", self.texpr(d - 1)),
            4 => format!("{} ++ {}", self.atom(), self.atom()),
            5 => format!("if {} {{ {} }} else {{ {} }}", self.bexpr(), self.texpr(d - 1), self.texpr(d - 1)),
            6 if !self.in_atomic => {
                format!("{{ if {} == \"boom\" {{ return \"r\" }}\n      {} }}", self.atom(), self.texpr(d - 1))
            }
            7 => format!("match mk(c, {}) {{ Pay {{ to }} => to, Skip {{ why }} => why }}", self.texpr(d - 1)),
            8 if self.r.pick(3) == 0 => {
                self.n += 1;
                let q = self.n;
                let d0 = self.texpr(d - 1);
                format!("echo(c, sample(infer planner -> Text[..16] {{ s{q} = quote(fit({d0}, 4)) }}))")
            }
            8 => format!("text({})", self.iexpr()),
            9 => format!("lower({})", self.atom()),
            _ => {
                self.n += 1;
                let q = self.n;
                let (d0, e) = (self.texpr(d - 1), self.atom());
                if self.r.pick(3) == 0 {
                    let d1 = self.atom();
                    format!("refine infer planner -> Text[..16] {{ q{q} = quote(fit({d0}, 4)), w{q} = quote(fit({d1}, 4)) }} by P else {{ {e} }}")
                } else {
                    format!("refine infer planner -> Text[..16] {{ q{q} = quote(fit({d0}, 4)) }} by P else {{ {e} }}")
                }
            }
        }
    }
    fn stmts(&mut self, depth: u32, out: &mut Vec<String>) {
        for _ in 0..1 + self.r.pick(3) {
            self.stmt(depth, out);
        }
    }
    fn stmt(&mut self, depth: u32, out: &mut Vec<String>) {
        let top = if depth == 0 { 8 } else { 11 };
        let mut choice = self.r.pick(top);
        if choice == 8 && self.in_atomic {
            choice = 2;
        }
        match choice {
            0 | 1 => {
                let e = self.texpr(2);
                let v = if !self.vars.is_empty() && self.r.pick(4) == 0 {
                    self.vars[self.r.pick(self.vars.len() as u64) as usize].clone()
                } else {
                    self.fresh()
                };
                out.push(format!("let {v} = {e}"));
                if !self.vars.contains(&v) {
                    self.vars.push(v);
                }
            }
            2 => out.push(format!("pay2(c, {})", self.texpr(2))),
            3 => out.push(format!("pub(c, {})", self.texpr(1))),
            4 => out.push(format!("chk(c, {})", self.texpr(1))),
            5 if !self.in_atomic => out.push(format!("if {} {{ commit wipe(c) }}", self.bexpr())),
            5 => out.push(format!("hold(c, {})", self.texpr(1))),
            6 if !self.in_atomic => out.push(format!("if {} == \"boom\" {{ return \"r\" }}", self.atom())),
            6 => out.push(format!("hold(c, {})", self.atom())),
            7 if self.in_saga => {
                let w = ["0.0", "5.0", "7.0", "10.0", "12.0", "20.0", "30.0"][self.r.pick(7) as usize];
                let cond = match self.r.pick(4) {
                    0 => "okp(c)".to_string(),
                    1 => format!("echo(c, {}) == \"a\"", self.atom()),
                    2 => "okq(c)".to_string(),
                    _ => "okp(c) == false".to_string(),
                };
                match self.r.pick(4) {
                    0 => out.push(format!("frac(c, {})", self.atom())),
                    1 => out.push(format!("odd(c, {})", self.atom())),
                    _ => {}
                }
                out.push(format!("await {cond} within {w}"));
            }
            7 => out.push(format!("pay2(c, {})", self.atom())),
            8 | 9 => {
                // a saga (no nível de cima ou aninhada num `for`/`if` fora de outra saga)
                let v = self.fresh();
                let saved = (self.vars.clone(), self.in_atomic, self.in_saga);
                self.in_atomic = true;
                self.in_saga = true;
                let mut body = vec![format!("hold(c, {})", self.texpr(1))];
                self.stmts(depth.saturating_sub(1), &mut body);
                self.vars = saved.0.clone();
                self.in_saga = false;
                let mut fb = Vec::new();
                self.stmts(0, &mut fb);
                self.vars = saved.0.clone();
                self.in_atomic = saved.1;
                self.in_saga = saved.2;
                out.push(format!(
                    "let {v} = atomic recover okp(c) {{\n      {}\n      \"ok\"\n    }} on failure(e) {{\n      {}\n      \"f\"\n    }} on compensation_failed(cf) {{ \"cf\" }}",
                    body.join("\n      "),
                    fb.join("\n      ")
                ));
                self.vars = saved.0;
                self.vars.push(v);
            }
            10 => {
                let k = self.fresh();
                let (a, b) = (self.atom(), self.atom());
                let saved = self.vars.clone();
                self.vars.push(k.clone());
                let mut body = Vec::new();
                self.stmts(depth - 1, &mut body);
                self.vars = saved;
                out.push(format!("for {k} in [{a}, {b}] {{\n      {}\n    }}", body.join("\n      ")));
            }
            _ => {
                let c = self.bexpr();
                let saved = self.vars.clone();
                let mut t = Vec::new();
                self.stmts(depth - 1, &mut t);
                self.vars = saved.clone();
                let mut f = Vec::new();
                self.stmts(depth - 1, &mut f);
                self.vars = saved;
                out.push(format!(
                    "if {c} {{\n      {}\n    }} else {{\n      {}\n    }}",
                    t.join("\n      "),
                    f.join("\n      ")
                ));
            }
        }
    }
}

fn generate(seed: u64) -> String {
    let mut g = Gen {
        r: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
        vars: Vec::new(),
        n: 0,
        in_atomic: false,
        in_saga: false,
    };
    let mut body = Vec::new();
    g.stmts(2, &mut body);
    let last = g.texpr(1);
    body.push(last);
    program(&body.join("\n    "))
}

#[test]
fn e4_tripe_lean_arx_python_nos_gerados() {
    let n: u64 = std::env::var("ATH_E4_N").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    let mut t = Tally::default();
    for seed in 0..n {
        let src = generate(seed);
        t.programs += 1;
        if !tripod(&format!("gen/{seed}"), &src, &mut t) {
            t.outside += 1;
        }
    }
    eprintln!("E4 gerados: {t:?}");
    if let Ok(p) = std::env::var("ATH_E4_OUT") {
        let j = json!({
            "programs": t.programs, "outside": t.outside, "not_compiled": t.not_compiled, "runs": t.runs,
            "certified_runs": t.certified_runs, "fail_runs": t.fail_runs, "events": t.events, "kinds": t.kinds,
        });
        // relativo à raiz do repositório (o teste roda em `crates/athc`)
        std::fs::write(root().join(p), serde_json::to_string_pretty(&j).unwrap() + "\n").unwrap();
    }
    // cobertura mínima: sem ela, zero discordâncias não diz nada
    assert!(t.runs as u64 >= n * 3, "programas demais fora de F ou sem compilar: {t:?}");
    for k in ["call hold", "call release", "call okp", "call echo", "call get", "dec acc", "dec exh", "dec err"] {
        assert!(t.kinds.get(k).copied().unwrap_or(0) > 0, "cobertura sem `{k}`: {t:?}");
    }
    assert!(t.fail_runs > 0 && t.fail_runs < t.runs, "desfechos: {t:?}");
}

// ------------------------------------------------------------------ E7.1: políticas de N argumentos

/// **E7.1: as políticas chamadas diretamente, com qualquer aridade, no tripé.** O termo de F
/// traduz a chamada `Q(a₁, …, aₖ)` para `prim "policy:Q" [a₁, …, aₖ]`, sem o corpo da política: o
/// valor vem do oráculo do mundo "e4" (`pol` em `lean/Aletheia/Flow/Run.lean`), escrito à parte dos
/// corpos `.ath` e dos dois runtimes. As famílias:
///
/// * `Qk(a₁, …, aₖ)`: a junção `a₁/…/aₖ` contém `a/o` (depende de cada posição e da ordem);
/// * `Wk`: chama `Qk` com os argumentos girados (política que chama política);
/// * `Ek`: `a₁ == "no" || Qk(…)` (avaliação condicional);
/// * `U4(a, b, c, d) = Q2(a, d)` (parâmetros não usados);
/// * `P`, a política do `refine` do mundo, chamada diretamente;
/// * os contratos `requires` de `chqK` (`QK`) e `chwK` (`WK`).
///
/// `e7_os_casos_distinguem_as_mutacoes` confere, com um terceiro avaliador (`q_ref`, abaixo), que
/// os argumentos efetivamente executados distinguem descartar, substituir, trocar e girar
/// argumentos: sem isso, a concordância dos três não diria nada sobre essas falhas.
const E7_MAX: usize = 9;

fn e7_params(k: usize) -> String {
    (1..=k).map(|i| format!("a{i}: Text")).collect::<Vec<_>>().join(", ")
}

fn e7_args(k: usize) -> Vec<String> {
    (1..=k).map(|i| format!("a{i}")).collect()
}

fn e7_head() -> String {
    let mut h = String::from(HEAD);
    for k in 1..=E7_MAX {
        let join = e7_args(k).join(" ++ \"/\" ++ ");
        h.push_str(&format!("policy Q{k}({}) -> Bool = contains({join}, \"a/o\")\n", e7_params(k)));
    }
    for k in [3, 7, 9] {
        let a = e7_args(k);
        let rot: Vec<String> = a[1..].iter().chain(std::iter::once(&a[0])).cloned().collect();
        h.push_str(&format!("policy W{k}({}) -> Bool = Q{k}({})\n", e7_params(k), rot.join(", ")));
    }
    for k in [3, 8] {
        h.push_str(&format!(
            "policy E{k}({}) -> Bool = a1 == \"no\" || Q{k}({})\n",
            e7_params(k),
            e7_args(k).join(", ")
        ));
    }
    h.push_str("policy U4(a: Text, b: Text, c: Text, d: Text) -> Bool = Q2(a, d)\n");
    for (t, p, k) in [("chq3", "Q3", 3), ("chq7", "Q7", 7), ("chw7", "W7", 7), ("chw9", "W9", 9)] {
        h.push_str(&format!(
            "tool {t}(c: Cap[Bank.Pay], {}) -> Unit ! {{ Bank.Pay }} reversible latency 1.0\n  requires {p}({})\n",
            e7_params(k),
            e7_args(k).join(", ")
        ));
    }
    h
}

fn e7_program(body: &str) -> String {
    format!("{}{AGENT}  on go({SIG}) {EFFECTS} {{\n    {body}\n  }}\n}}\n", e7_head())
}

/// Os átomos dos argumentos: as entradas do handler e literais escolhidos para que `a/o` apareça
/// e desapareça conforme a posição (`a` antes de `ok`, `ba/o` sozinho).
const E7_POOL: [&str; 6] = ["x", "y", "\"a\"", "\"ok\"", "\"no\"", "\"ba/o\""];

/// O avaliador de referência do teste, o terceiro, escrito à parte do Lean e dos runtimes.
fn q_ref(args: &[String]) -> bool {
    args.join("/").contains("a/o")
}

fn resolve(atom: &str, a: &Args) -> String {
    match atom {
        "x" => a.x.to_string(),
        "y" => a.y.to_string(),
        lit => lit.trim_matches('"').to_string(),
    }
}

/// Os programas gerados: `(nome, corpo, chamada direta de Qk com estes átomos, se houver)`.
fn e7_programs() -> Vec<(String, String, Option<Vec<&'static str>>)> {
    let mut out = Vec::new();
    let mut r = 0x05EE_DE71_u64;
    let mut pick = |n: usize| -> Vec<&'static str> {
        (0..n)
            .map(|_| {
                r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                E7_POOL[((r >> 33) % E7_POOL.len() as u64) as usize]
            })
            .collect()
    };
    // além dos sorteados, os desenhados: para cada posição `i`, `a` em `i` e `ok` em `i + 1` (descartar,
    // substituir ou trocar **qualquer** posição muda o veredito de algum deles), e `ok` no começo com
    // `a` no fim (girar muda)
    let adjacent: fn(usize, usize) -> Vec<&'static str> = |k, i| {
        let mut v = vec!["\"no\""; k];
        v[i] = "\"a\"";
        v[i + 1] = "\"ok\"";
        v
    };
    let wrap: fn(usize) -> Vec<&'static str> = |k| {
        let mut v = vec!["\"no\""; k];
        v[0] = "\"ok\"";
        v[k - 1] = "\"a\"";
        v
    };
    for k in 1..=E7_MAX {
        let mut designed: Vec<Vec<&'static str>> =
            if k == 1 { vec![vec!["\"ba/o\""]] } else { (0..k - 1).map(|i| adjacent(k, i)).collect() };
        if k > 1 {
            designed.push(wrap(k));
        }
        for (s, at) in designed.into_iter().enumerate() {
            let body = format!("let v = if Q{k}({}) {{ \"t\" }} else {{ \"f\" }}\n    echo(c, v)", at.join(", "));
            out.push((format!("Q{k}/d{s}"), body, Some(at)));
        }
        for s in 0..4 {
            let at = pick(k);
            let body = format!("let v = if Q{k}({}) {{ \"t\" }} else {{ \"f\" }}\n    echo(c, v)", at.join(", "));
            out.push((format!("Q{k}/{s}"), body, Some(at)));
        }
    }
    for (p, k) in [("W3", 3), ("W7", 7), ("W9", 9), ("E3", 3), ("E8", 8), ("U4", 4)] {
        for s in 0..3 {
            let at = pick(k);
            let body = format!("let v = if {p}({}) {{ \"t\" }} else {{ \"f\" }}\n    echo(c, v)", at.join(", "));
            out.push((format!("{p}/{s}"), body, None));
        }
    }
    for (t, k) in [("chq3", 3), ("chq7", 7), ("chw7", 7), ("chw9", 9)] {
        for s in 0..3 {
            let at = pick(k);
            out.push((format!("{t}/{s}"), format!("{t}(c, {})\n    \"ok\"", at.join(", ")), None));
        }
    }
    // a direta da política do `refine`; e a ordem de avaliação dos argumentos, com efeitos neles
    // (`echo` falha com `zz`, `get` com `boom`: a primeira que falha decide o que chega ao host)
    out.push(("P/direta".into(), "if P(x) { echo(c, y) } else { echo(c, \"n\") }".into(), None));
    out.push(("ordem/3".into(), "if Q3(echo(c, x), get(c, y), \"ok\") { \"t\" } else { \"f\" }".into(), None));
    out.push((
        "ordem/aninhada".into(),
        "if Q2(echo(c, y), echo(c, x)) && W3(get(c, x), \"ok\", echo(c, y)) { \"t\" } else { \"f\" }".into(),
        None,
    ));
    out
}

#[test]
fn e7_politicas_de_n_argumentos_no_tripe() {
    let mut t = Tally::default();
    let mut verdicts = std::collections::BTreeMap::<usize, (usize, usize)>::new();
    for (name, body, direct) in e7_programs() {
        let src = e7_program(&body);
        // nenhum destes programas pode ficar fora do compilador: todos são da forma aceita
        let c = athc::compile(&src).or_else(|_| athc::compile_with(&src, ath_check::FlowMode::Legacy));
        assert!(
            c.is_ok(),
            "{name}: não compila {:?}\n{src}",
            c.err().map(|d| d.iter().map(|x| x.code.clone()).collect::<Vec<_>>())
        );
        t.programs += 1;
        assert!(tripod(&format!("e7/{name}"), &src, &mut t), "{name}: fora de F\n{src}");
        if let Some(at) = direct {
            for a in &ARGS {
                let v: Vec<String> = at.iter().map(|x| resolve(x, a)).collect();
                let e = verdicts.entry(at.len()).or_default();
                if q_ref(&v) {
                    e.0 += 1
                } else {
                    e.1 += 1
                }
            }
        }
    }
    assert_eq!(t.not_compiled, 0);
    // cada aridade tem vereditos verdadeiros e falsos: a política decide, não é constante no teste
    for k in 1..=E7_MAX {
        let (tr, fa) = verdicts.get(&k).copied().unwrap_or_default();
        assert!(tr > 0 && fa > 0, "Q{k}: {tr} verdadeiro(s), {fa} falso(s): o caso não distingue");
    }
    eprintln!("E7.1 tripé: {t:?}");
}

/// **Os casos distinguem as falhas da classe?** Para cada aridade `k ≥ 2`, cada mutação (descartar
/// o i-ésimo argumento, isto é, ligá-lo ao vazio; substituí-lo pelo seguinte; trocá-lo com o
/// seguinte; girar; inverter) e, nas três primeiras, **cada posição `i`**, algum caso executado no
/// tripé tem veredito diferente sob a mutação. Para
/// `k = 1`, o descarte. O avaliador de referência é `q_ref`, não o Lean nem um runtime.
#[test]
fn e7_os_casos_distinguem_as_mutacoes() {
    type Mut = fn(&[String], usize) -> Vec<String>;
    let muts: [(&str, Mut); 5] = [
        ("descarta", |v, i| {
            let mut w = v.to_vec();
            w[i] = String::new();
            w
        }),
        ("substitui", |v, i| {
            let mut w = v.to_vec();
            w[i] = v[(i + 1) % v.len()].clone();
            w
        }),
        ("troca", |v, i| {
            let mut w = v.to_vec();
            w.swap(i, (i + 1) % v.len());
            w
        }),
        ("gira", |v, _| v[1..].iter().chain(std::iter::once(&v[0])).cloned().collect()),
        ("inverte", |v, _| v.iter().rev().cloned().collect()),
    ];
    let mut missing = Vec::new();
    for k in 1..=E7_MAX {
        let execs: Vec<Vec<String>> = e7_programs()
            .into_iter()
            .filter_map(|(_, _, d)| d)
            .filter(|at| at.len() == k)
            .flat_map(|at| ARGS.iter().map(move |a| at.iter().map(|x| resolve(x, a)).collect::<Vec<_>>()))
            .collect();
        for (name, m) in &muts {
            if k == 1 && *name != "descarta" {
                continue;
            }
            // descartar, substituir e trocar: **cada** posição tem de ser distinguida por algum caso
            // executado (revisão independente, MÉDIA 3); as permutações: a forma inteira
            let positions: Vec<usize> = if matches!(*name, "gira" | "inverte") { vec![0] } else { (0..k).collect() };
            for i in positions {
                if !execs.iter().any(|v| q_ref(v) != q_ref(&m(v, i))) {
                    missing.push(format!("Q{k}: {name} na posição {i}"));
                }
            }
        }
    }
    assert!(missing.is_empty(), "mutações não distinguidas pelos casos executados: {missing:?}");
}

// ------------------------------------------------------------------ E7.1-R: recursão dentro de `atomic`

/// Compila sem as recusas da E7.1-R (`C0001` da autorrecursão, `C0002`), para exercitar a defesa
/// dos runtimes.
fn compile_unchecked(src: &str) -> athc::Compiled {
    let module = ath_syntax::parse_module_all(src).unwrap_or_else(|e| panic!("{e:?}"));
    let check = ath_check::check_module_with(&module, ath_check::FlowMode::Legacy);
    assert!(check.ok(), "{:?}", check.diags.iter().map(|d| (&d.code, &d.msg)).collect::<Vec<_>>());
    let codex = ath_codex::address_unchecked(&module).unwrap();
    athc::Compiled { module, check, codex }
}

/// **E7.1-R: a defesa dos runtimes dentro e fora de `atomic`.** Uma política recursiva (que o
/// compilador recusa) executada sem ele. Fora de saga, a execução aborta com `R0111` e nada mais
/// chega ao host. Dentro de `atomic`, depois de uma operação compensável aplicada, a recursão é uma
/// falha do corpo como qualquer outra: a saga compensa o que foi aplicado (`release` de `a`) e o
/// programa segue pelo `on failure`. Nenhuma obrigação se perde, e o ARX e o Python têm o mesmo
/// traço. Antes da defesa, o ARX estourava a pilha do processo e o Python saía com `RecursionError`
/// depois do `hold`, sem compensar.
///
/// Depois da falha, a pilha de políticas em avaliação está limpa: o mesmo handler chama `R("zz")`
/// (que não recorre) depois do `on failure`, e ela responde. O mesmo vale para a cadeia funda demais
/// (`R0112`, 65 níveis) dentro de `atomic`. O mundo e4 não tem compensação que falhe: o desfecho
/// `compensation_failed` de uma recursão não é exercitado aqui.
#[test]
fn e7r_recursao_dentro_e_fora_de_atomic() {
    // 65 políticas ativas no build de depuração não cabem na pilha de 2 MiB da thread de teste
    std::thread::Builder::new().stack_size(64 << 20).spawn(e7r_atomic).unwrap().join().unwrap();
}

fn e7r_atomic() {
    let head = format!("{HEAD}policy R(t: Text[..16]) -> Bool = t == \"zz\" || R(t)\n");
    let prog = |body: &str| format!("{head}{AGENT}  on go({SIG}) {EFFECTS} {{\n    {body}\n  }}\n}}\n");
    // o compilador recusa
    let inside = prog("let r = atomic recover okp(c) {\n      hold(c, \"a\")\n      if R(x) { hold(c, \"b\") }\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    if R(\"zz\") { r } else { \"suja\" }");
    let codes: Vec<String> = athc::compile(&inside).err().unwrap_or_default().into_iter().map(|d| d.code).collect();
    assert_eq!(codes, ["C0001"], "o compilador recusa a política recursiva");
    let c = compile_unchecked(&inside);
    // x = "a": R("a") recorre; x = "zz": R("zz") é verdadeira sem recorrer (o curto-circuito)
    let rec = Args { x: "a", y: "ok", n: 0, salt: "s0" };
    let (x, p) = (run_arx(&c, &rec), run_python(&c, "e7r/dentro", &rec));
    assert_eq!(x, p, "ARX × Python, recursão dentro de atomic");
    assert_eq!(
        x.trace,
        vec![
            json!({ "call": "hold", "args": ["a"] }),
            json!({ "call": "release", "args": ["a"] }),
            json!({ "call": "okp", "args": [] })
        ],
        "a operação aplicada antes da recursão é compensada, a sonda `recover` confere, e `hold b` não acontece"
    );
    // o `R("zz")` depois do `on failure` responde: a falha não deixou `R` na pilha de políticas
    assert_eq!(x.result, json!({ "r": "ok", "v": "f" }), "o programa segue pelo `on failure`, com a pilha limpa");
    let fine = Args { x: "zz", y: "ok", n: 0, salt: "s0" };
    let (x, p) = (run_arx(&c, &fine), run_python(&c, "e7r/dentro-ok", &fine));
    assert_eq!(x, p, "ARX × Python, sem recursão");
    assert_eq!(x.result, json!({ "r": "ok", "v": "ok" }));
    assert_eq!(x.trace.len(), 2, "hold a, hold b; nada a compensar: {:?}", x.trace);
    // fora de saga: aborta, e a chamada seguinte não acontece
    let outside = prog("echo(c, \"antes\")\n    if R(x) { echo(c, \"depois\") } else { echo(c, \"senao\") }");
    let c = compile_unchecked(&outside);
    let (x, p) = (run_arx(&c, &rec), run_python(&c, "e7r/fora", &rec));
    assert_eq!(x, p, "ARX × Python, recursão fora de saga");
    assert_eq!(x.trace, vec![json!({ "call": "echo", "args": ["antes"] })]);
    assert_eq!(x.result, json!({ "r": "fail" }));

    // a cadeia funda demais (`R0112`) dentro de `atomic`: a mesma compensação, e a pilha limpa depois
    let over = ath_codex::POLICY_DEPTH_MAX + 1;
    let mut pols = String::from("policy P1(t: Text[..16]) -> Bool = t == \"zz\"\n");
    for i in 2..=over {
        pols.push_str(&format!("policy P{i}(t: Text[..16]) -> Bool = P{}(t)\n", i - 1));
    }
    let deep = format!(
        "{HEAD}{pols}{AGENT}  on go({SIG}) {EFFECTS} {{\n    let r = atomic recover okp(c) {{\n      hold(c, \"a\")\n      if P{over}(x) {{ hold(c, \"b\") }}\n      \"ok\"\n    }} on failure(e) {{ \"f\" }} on compensation_failed(cf) {{ \"cf\" }}\n    if P{}(\"zz\") {{ r }} else {{ \"suja\" }}\n  }}\n}}\n",
        over - 1
    );
    let codes: Vec<String> = athc::compile(&deep).err().unwrap_or_default().into_iter().map(|d| d.code).collect();
    assert_eq!(codes, ["C0002"], "o compilador recusa a cadeia de 65");
    let c = compile_unchecked(&deep);
    let (x, p) = (run_arx(&c, &rec), run_python(&c, "e7r/funda", &rec));
    assert_eq!(x, p, "ARX × Python, cadeia funda demais dentro de atomic");
    assert_eq!(
        x.trace,
        vec![
            json!({ "call": "hold", "args": ["a"] }),
            json!({ "call": "release", "args": ["a"] }),
            json!({ "call": "okp", "args": [] })
        ],
        "R0112 dentro de atomic: compensa o aplicado, e `hold b` não acontece"
    );
    // a cadeia de 64 depois do `on failure` cabe: as 64 políticas da tentativa saíram da pilha
    assert_eq!(x.result, json!({ "r": "ok", "v": "f" }), "segue pelo `on failure`, com a pilha limpa");
}

//! **Ciclo 2, E2c: a semântica de F₂ (Lean) × ARX × Python, com chamadas com chave.**
//!
//! Estende a correspondência da E4 (`ciclo2_e4.rs`) às chamadas com chave de idempotência, com o
//! tratador de `TimeoutUnknown` na forma de F₂. O mesmo programa roda no Lean (`ath-flow run`, a
//! semântica dos teoremas), no ARX e no Python, com o mundo "e2", que estende o "e4" e satisfaz a
//! **hipótese estrita** da falha de transporte (seção 4 de `docs/CICLO-2.md`): se a chamada termina
//! em `TimeoutUnknown` é função dos argumentos; o desfecho da `k`-ésima tentativa da
//! reconciliação, dos argumentos e da tentativa (`lean/Aletheia/Flow/Run.lean`, `unk` e `st`;
//! `bench/fluxo/e2/mundo.py`).
//!
//! **Observável**, além do da E4: o reenvio (uma chamada), a consulta do estado
//! (`{"query": t, "args": …}`), a transferência da obrigação (`{"transfer": t, "args": …}`), as
//! compensações das operações com chave (com a chave fora dos argumentos) e o desfecho de um
//! evento encerrado pelo tratador (`{"r": "abort", "v": …}`). Os runtimes não contam a
//! transferência ao host. No Python, ela é registrada no momento em que o runtime a executa, com
//! os argumentos da obrigação. No ARX, entra no traço logo depois do último contato com o provedor
//! daquela operação, e `journal_em_ordem` confere, no journal do próprio runtime, que a
//! transferência vem imediatamente depois de uma tentativa daquela chave e que nenhuma tentativa
//! vem depois (revisões da E2, M1 e BAIXA 3). O Python passa pela mesma conferência. A
//! transferência do ARX não tem argumentos em tempo de execução (o journal guarda a chave e a
//! ferramenta, o WAL guarda o `escalate`): no traço, os argumentos vêm da operação daquela chave.
//! A consulta registra os argumentos que o runtime entrega ao host (no ARX, `status_with`; no
//! Python, os da obrigação que o runtime reconcilia, porque `status` recebe só a chave).
//!
//! **O que isto prova e o que não prova.** É correspondência **testada**, com um mundo e um modelo
//! fixos, sobre os casos hostis e o gerador abaixo; não demonstra a correspondência para todo
//! programa. Não exercita: queda e retomada (fora da E2), o valor fora do tipo devolvido pela
//! reconciliação (`St.blame`: o monitor do ARX só confere resposta crua de provedor real, e o
//! Python não tem esse monitor) e o R0930 (o checker exige o tratador).
//!
//! `ATH_E2C_N` (padrão 150; a medição versionada usa 1500) programas gerados; `ATH_E2C_OUT` grava a
//! contagem.

use arx::host::{Host, HostError, Status};
use arx::model::{Completion, ModelProvider, Request};
use arx::{Arx, Value};
use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

const HEAD: &str = r#"module e2c
type Op = | Pay { to: Text[..16], memo: Text[..16] } | Skip { why: Text[..16] }
type Outcome = | Done | Review
model planner { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 0.0  per_tok = 0.0 }
tool pay2(c: Cap[Bank.Pay], to: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool pub(c: Cap[Bank.Pay], x: Text ^ Public) -> Unit ! { Bank.Pay } reversible latency 1.0
tool echo(c: Cap[Bank.Pay], x: Text) -> Text[..16] ! { Bank.Pay } reversible latency 1.0
tool get(c: Cap[Bank.Pay], x: Text) -> Text[..16] ! { Bank.Pay } reversible latency 1.0
tool hold(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Unit ! { Bank.Pay } compensable by release latency 1.0
tool release(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool okp(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
tool okq(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
tool kpay(c: Cap[Bank.Pay], to: Text ^ Endorsed, k: own IdemKey) -> Text[..16] ! { Bank.Pay } compensable by krefund provider idempotent latency 1.0
tool krefund(c: Cap[Bank.Pay], to: Text ^ Endorsed, k: own IdemKey) -> Unit ! { Bank.Pay } reversible provider idempotent latency 1.0
tool kq(c: Cap[Bank.Pay], x: Text, k: own IdemKey) -> Text[..16] ! { Bank.Pay } reversible provider queryable latency 1.0
tool ko(c: Cap[Bank.Pay], x: Text, k: own IdemKey) -> Text[..16] ! { Bank.Pay } reversible provider opaque latency 1.0
tool kwipe(c: Cap[Bank.Pay], x: Text ^ Endorsed, k: own IdemKey) -> Unit ! { Bank.Pay } irrevocable provider idempotent latency 1.0
tool kpub(c: Cap[Bank.Pay], x: Text ^ Public, k: own IdemKey) -> Unit ! { Bank.Pay } reversible provider idempotent latency 1.0
policy P(t: Text[..16]) -> Bool = t != "no"
"#;

const AGENT: &str =
    "agent A(c: Cap[Bank.Pay], keys: Cap[IdemKey.Mint]) budget [tok <= 100000000, usd <= 100.0, wall <= 1000000.0] {\n";
const SIG: &str = "x: Text[..16] ^ Trusted, y: Text[..16] ^ Trusted, n: Int ^ Trusted";
const EFFECTS: &str = "! { Infer, Bank.Pay, CompensationFailed, TimeoutUnknown }";

/// O tratador de `TimeoutUnknown` na forma de F₂, com o combustível e o literal do `else`.
fn handler(ret: &str, fuel: u32, lit: &str) -> String {
    format!(
        "  handle timeout_unknown(p: own Pending[_]) -> {ret} {{\n    reconcile p fuel {fuel} else {{\n      transfer p\n      {lit}\n    }}\n  }}\n"
    )
}
const KEYED: [&str; 5] = ["kpay", "kq", "ko", "kwipe", "kpub"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Os testes deste arquivo rodam um de cada vez: `ATH_FLOW_F2` é posta no processo (revisão da E2,
/// BAIXA 12).
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn f2_on() -> std::sync::MutexGuard<'static, ()> {
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("ATH_FLOW_F2", "1");
    g
}

// ------------------------------------------------------------------ o mundo e o modelo "e2"

#[derive(Debug, Clone)]
enum Log {
    /// a chamada que chegou ao host, os argumentos visíveis e a chave
    Call(String, Vec<Json>, Option<u64>),
    Query(String, Vec<Json>, u64),
    Transfer(String, Vec<Json>),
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
        other => panic!("valor fora do mundo e2: {other:?}"),
    }
}

fn arg1(vals: &[&Value]) -> String {
    vals.iter().find_map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).unwrap_or_default()
}

fn latency(tool: &str, x: &str) -> f64 {
    if matches!(tool, "get" | "hold") && x.contains("sl") {
        2.0
    } else if matches!(tool, "okp" | "pay2") {
        1.0
    } else if tool == "okq" {
        1.5e-6
    } else {
        0.0
    }
}

/// O desfecho da `k`-ésima tentativa da reconciliação (`Run.st`).
fn st(tool: &str, x: &str, k: u32) -> Status {
    if x.contains("tna") {
        Status::NotApplied
    } else if x.contains("tex") || (x.contains("t2") && k == 1) {
        Status::Unknown
    } else if matches!(tool, "kwipe" | "kpub") {
        Status::Done(Value::Unit)
    } else if x.contains("tbl") {
        // "aplicada", com um valor fora do tipo declarado: a culpa é do provedor (`St.blame`).
        // Só nas ferramentas que devolvem valor: `Unit` não carrega valor a conferir
        Status::Done(Value::Int(7))
    } else {
        Status::Done(Value::Text(format!("r{}", x.chars().take(12).collect::<String>())))
    }
}

struct World {
    log: Shared,
    args_of: BTreeMap<u64, Vec<Json>>,
    /// a ferramenta e os argumentos completos (capacidade e chave nas suas posições) da primeira
    /// chamada de cada chave: o reenvio, a consulta e o compensador têm de repeti-los (terceira
    /// revisão da E2: o `BoundHost` é posicional)
    orig: BTreeMap<u64, (String, String)>,
    contacts: BTreeMap<u64, u32>,
    /// a chamada em curso chegou por `Host::compensate` (endurecimento das chaves)
    in_comp: bool,
    /// a resposta crua da última reconciliação que devolveu valor: é o que o monitor de tipo
    /// confere (`Host::raw`), como num host de provedor real
    last_raw: Option<Json>,
}

/// Os compensadores do mundo "e2": só chegam ao host por `compensate`, e só eles.
const COMPENSATORS: [&str; 2] = ["krefund", "release"];

impl Host for World {
    fn compensate(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        self.in_comp = true;
        let r = self.call(tool, args);
        self.in_comp = false;
        r
    }
    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        assert_eq!(
            COMPENSATORS.contains(&tool),
            self.in_comp,
            "`{tool}`: o papel da chamada (compensação ou operação) não é o que chegou ao host"
        );
        let key = args.iter().find_map(|a| if let Value::Key(k) = a { Some(*k) } else { None });
        let vals: Vec<&Value> = args.iter().filter(|a| !matches!(a, Value::Cap(_) | Value::Key(_))).collect();
        let shown: Vec<Json> = vals.iter().map(|v| canon(v)).collect();
        self.log.borrow_mut().push(Log::Call(tool.into(), shown.clone(), key));
        let x = arg1(&vals);
        let short: String = x.chars().take(12).collect();
        let Some(k) = key else { return reply(tool, &x) };
        if tool == "krefund" {
            let (_, a) = self.orig.get(&k).expect("compensação de chave sem operação");
            assert_eq!(a, &format!("{args:?}"), "o compensador de k{k} não recebe os argumentos da operação");
            return if x.contains("rf") {
                Err(HostError::Failed(format!("krefund recusou {x}")))
            } else {
                Ok((Value::Unit, 0.0))
            };
        }
        if let std::collections::btree_map::Entry::Vacant(e) = self.args_of.entry(k) {
            e.insert(shown);
            self.orig.insert(k, (tool.to_string(), format!("{args:?}")));
            if KEYED.contains(&tool) && x.contains("to") {
                return Err(HostError::Timeout { elapsed: 1.0 });
            }
            if matches!(tool, "kpay" | "kq" | "ko") && x.contains("zz") {
                return Err(HostError::Failed(format!("{tool} recusou {x}")));
            }
            return Ok((
                if matches!(tool, "kwipe" | "kpub") { Value::Unit } else { Value::Text(format!("p{short}")) },
                0.0,
            ));
        }
        // o reenvio com a mesma chave (provedor `idempotent`): a mesma operação, igual
        assert_eq!(
            self.orig[&k],
            (tool.to_string(), format!("{args:?}")),
            "o reenvio de k{k} não repete a chamada original"
        );
        let n = self.contacts.entry(k).or_insert(0);
        *n += 1;
        match st(tool, &x, *n) {
            Status::Done(v) => {
                self.last_raw = Some(canon(&v));
                Ok((v, 0.0))
            }
            Status::NotApplied => Err(HostError::Failed(format!("{tool} não aplicou {x}"))),
            Status::Unknown => Err(HostError::Timeout { elapsed: 1.0 }),
        }
    }
    /// A consulta registra e decide pelos argumentos que o runtime entrega, não pela memória do host
    /// (segunda revisão da E2, R2-M1).
    fn status_with(&mut self, tool: &str, key: u64, args: &[Value]) -> (Status, f64) {
        let vals: Vec<&Value> = args.iter().filter(|a| !matches!(a, Value::Cap(_) | Value::Key(_))).collect();
        let shown: Vec<Json> = vals.iter().map(|v| canon(v)).collect();
        assert_eq!(
            self.orig.get(&key),
            Some(&(tool.to_string(), format!("{args:?}"))),
            "a consulta de k{key} não leva a ferramenta e os argumentos da operação, na mesma forma"
        );
        self.log.borrow_mut().push(Log::Query(tool.into(), shown, key));
        let x = arg1(&vals);
        let n = self.contacts.entry(key).or_insert(0);
        *n += 1;
        let s = st(tool, &x, *n);
        if let Status::Done(v) = &s {
            self.last_raw = Some(canon(v));
        }
        (s, 0.0)
    }
    fn raw(&mut self) -> Option<Json> {
        self.last_raw.take()
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

fn reply(tool: &str, x: &str) -> Result<(Value, f64), HostError> {
    let short: String = x.chars().take(12).collect();
    let lat = latency(tool, x);
    match tool {
        "echo" if x.contains("zz") => Err(HostError::Failed(format!("echo recusou {x}"))),
        "echo" => Ok((Value::Text(short), lat)),
        "get" if x.contains("boom") => Err(HostError::Failed(format!("get recusou {x}"))),
        "get" => Ok((Value::Text(format!("g{short}")), lat)),
        "okp" => Ok((Value::Bool(true), lat)),
        "okq" => Ok((Value::Bool(false), lat)),
        _ => Ok((Value::Unit, lat)),
    }
}

const ANSWERS: [&str; 6] = ["ok", "no", "a", "zz", "bb", "no"];

fn djb2(s: &str) -> u64 {
    s.bytes().fold(5381u64, |h, b| (h * 33 + b as u64) % 4_294_967_296)
}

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
    result: Json,
    /// O código da falha nos runtimes (o modelo não tem códigos): o ARX e o Python têm de dar o
    /// mesmo (revisão da E2, BAIXA 7).
    code: Option<String>,
}

fn args_values(a: &Args) -> Vec<Value> {
    vec![Value::Text(a.x.into()), Value::Text(a.y.into()), Value::Int(a.n)]
}

/// As entradas do journal que são tentativas de uma chave.
const TENTATIVA: [&str; 3] = ["timeout_unknown", "reconcile", "reconcile_exhausted"];

/// A transferência de `kN` vem **imediatamente** depois de uma tentativa dessa chave
/// (`timeout_unknown`, `reconcile`, `reconcile_exhausted`), e nenhuma tentativa dessa chave vem
/// depois dela (segunda revisão da E2, BAIXA 3: a regra permite só o que pode haver, em vez de
/// listar o que não pode).
fn journal_em_ordem(entries: &[Json]) -> Result<(), String> {
    let tentativa =
        |x: &Json, k: &Json| x["kind"].as_str().is_some_and(|kd| TENTATIVA.contains(&kd)) && &x["detail"]["key"] == k;
    for (i, e) in entries.iter().enumerate().filter(|(_, e)| e["kind"] == "transfer") {
        let k = &e["detail"]["key"];
        if i == 0 || !tentativa(&entries[i - 1], k) {
            let antes = if i == 0 { Json::Null } else { entries[i - 1]["kind"].clone() };
            return Err(format!("transferência de {k} não vem logo depois de uma tentativa dela (antes: {antes})"));
        }
        if let Some(x) =
            entries[i + 1..].iter().find(|x| tentativa(x, k) || (x["kind"] == "transfer" && &x["detail"]["key"] == k))
        {
            return Err(format!("{} de {k} depois da transferência", x["kind"]));
        }
    }
    Ok(())
}

/// A transferência entra logo depois do último contato com o provedor da operação; o journal
/// confere que essa é a ordem do runtime (`journal_em_ordem`).
fn place_transfers(log: &mut Vec<Log>, journal: &[Json], args_of: &BTreeMap<u64, Vec<Json>>) {
    for e in journal.iter().filter(|e| e["kind"] == "transfer") {
        let key: u64 = e["detail"]["key"].as_str().unwrap()[1..].parse().unwrap();
        let tool = e["detail"]["tool"].as_str().unwrap().to_string();
        let idx = log
            .iter()
            .rposition(|l| match l {
                Log::Call(t, _, Some(k)) | Log::Query(t, _, k) => *t == tool && *k == key,
                _ => false,
            })
            .expect("transferência sem contato com o provedor");
        log.insert(idx + 1, Log::Transfer(tool, args_of[&key].clone()));
    }
}

fn merge(log: &[Log], journal: &[Json]) -> Result<Vec<Json>, String> {
    let decs: Vec<&Json> =
        journal.iter().filter(|e| matches!(e["kind"].as_str(), Some("endorse" | "refine_exhausted"))).collect();
    let (mut out, mut k) = (Vec::new(), 0);
    for ev in log {
        match ev {
            Log::Call(t, a, _) => out.push(json!({ "call": t, "args": a })),
            Log::Query(t, a, _) => out.push(json!({ "query": t, "args": a })),
            Log::Transfer(t, a) => out.push(json!({ "transfer": t, "args": a })),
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

fn aborted(journal: &[Json]) -> bool {
    journal.iter().rev().find(|e| e["kind"] == "end").is_some_and(|e| e["detail"]["aborted_by_handler"] == true)
}

fn run_arx(c: &athc::Compiled, a: &Args) -> Obs {
    let log: Shared = Rc::new(RefCell::new(Vec::new()));
    let world = Rc::new(RefCell::new(BTreeMap::new()));
    struct Shim(World, Rc<RefCell<BTreeMap<u64, Vec<Json>>>>);
    impl Host for Shim {
        fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
            let r = self.0.call(tool, args);
            *self.1.borrow_mut() = self.0.args_of.clone();
            r
        }
        fn compensate(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
            let r = self.0.compensate(tool, args);
            *self.1.borrow_mut() = self.0.args_of.clone();
            r
        }
        fn status_with(&mut self, tool: &str, key: u64, args: &[Value]) -> (Status, f64) {
            self.0.status_with(tool, key, args)
        }
        fn raw(&mut self) -> Option<Json> {
            self.0.raw()
        }
        fn summary(&self) -> Vec<String> {
            Vec::new()
        }
    }
    let host = Shim(
        World {
            log: log.clone(),
            args_of: BTreeMap::new(),
            orig: BTreeMap::new(),
            contacts: BTreeMap::new(),
            in_comp: false,
            last_raw: None,
        },
        world.clone(),
    );
    let mut arx = Arx::new(&c.module, Box::new(host), Box::new(Model { salt: a.salt.into(), log: log.clone() }));
    let (res, code) = match arx.run("A", "go", args_values(a)) {
        Ok(v) if aborted(&arx.journal.entries) => (json!({ "r": "abort", "v": canon(&v) }), None),
        Ok(v) => (json!({ "r": "ok", "v": canon(&v) }), None),
        Err(e) => (json!({ "r": "fail" }), Some(e.code)),
    };
    journal_em_ordem(&arx.journal.entries).unwrap_or_else(|e| panic!("ARX: {e}"));
    let mut l = log.borrow().clone();
    place_transfers(&mut l, &arx.journal.entries, &world.borrow());
    let trace = merge(&l, &arx.journal.entries).unwrap_or_else(|e| panic!("ARX: {e}"));
    Obs { trace, result: res, code }
}

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!("aletheia-e2c-{}", std::process::id()));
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
    cmd.arg(root().join("bench/fluxo/e2/mundo.py")).arg(&pp).args(["--salt", a.salt]);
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
    let code = res.as_object_mut().and_then(|o| o.remove("code")).and_then(|c| c.as_str().map(String::from));
    Obs { trace: j["trace"].as_array().unwrap().clone(), result: res, code }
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
        "env": [["c", "%cap"], ["keys", "%cap"], ["x", a.x], ["y", a.y], ["n", a.n]],
        "salt": a.salt,
    });
    let p = scratch().join(format!("{}.run.json", tag.replace(|ch: char| !ch.is_ascii_alphanumeric(), "_")));
    std::fs::write(&p, req.to_string()).unwrap();
    let out = Command::new(bin).arg("run").arg(&p).output().unwrap();
    assert!(out.status.success(), "{tag}: ath-flow run\n{}", String::from_utf8_lossy(&out.stderr));
    let j: Json = serde_json::from_slice(&out.stdout).unwrap();
    Some(Obs { trace: j["trace"].as_array().unwrap().clone(), result: j["result"].clone(), code: None })
}

#[derive(Clone, Copy)]
struct Args {
    x: &'static str,
    y: &'static str,
    n: i64,
    salt: &'static str,
}

/// As entradas cobrem os desfechos do mundo: sem timeout, timeout e aplicada, desconhecida uma vez,
/// não aplicada, desconhecida sempre (transferência), falha imediata e compensação que falha.
const ARGS: [Args; 8] = [
    Args { x: "a", y: "ok", n: 3, salt: "s0" },
    Args { x: "to", y: "zz", n: -7, salt: "s1" },
    Args { x: "tot2", y: "a", n: 1, salt: "s2" },
    Args { x: "totna", y: "to", n: 0, salt: "s3" },
    Args { x: "totex", y: "tot2", n: 2, salt: "s4" },
    Args { x: "zz", y: "totex", n: 1, salt: "s5" },
    Args { x: "totexrf", y: "totna", n: 4, salt: "s6" },
    Args { x: "rf", y: "no", n: 5, salt: "s7" },
];

/// **`St.blame`:** a reconciliação diz "aplicada" com um valor fora do tipo declarado (na
/// primeira ou na segunda tentativa). O monitor de tipo da fronteira (R0640) confere a resposta
/// crua do host e só existe no ARX: o Python não tem host de resposta crua, como na E4
/// (`e4_monitor_r0640_e_o_mesmo_ack_do_modelo`). Estas entradas vão só a Lean × ARX.
const ARGS_BLAME: [Args; 3] = [
    Args { x: "totbl", y: "tot2tbl", n: 2, salt: "s8" },
    Args { x: "tot2tbl", y: "totbl", n: 1, salt: "s9" },
    Args { x: "totblrf", y: "a", n: 0, salt: "s10" },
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
    abort_runs: usize,
    events: usize,
    kinds: BTreeMap<String, usize>,
    /// execuções em que o ARX falhou pelo monitor de tipo (só nas entradas de `ARGS_BLAME`)
    r0640: usize,
}

fn tripod(tag: &str, src: &str, t: &mut Tally) -> bool {
    tripod_on(tag, src, t, &ARGS, true)
}

/// Lean × ARX × Python nas entradas `args`; sem `python`, só Lean × ARX.
fn tripod_on(tag: &str, src: &str, t: &mut Tally, args: &[Args], python: bool) -> bool {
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
                if std::env::var("ATH_E2C_SHOW").is_ok() {
                    eprintln!("{src}");
                }
                return true;
            }
        },
    };
    let certified = c.check.flow.iter().any(|u| matches!(u.state, ath_check::flow::State::Certified { ok: true }));
    for (i, a) in args.iter().enumerate() {
        let tg = format!("{tag}#{}{i}", if python { "" } else { "b" });
        let Some(l) = run_lean(&c, &tg, a) else { return false };
        let x = run_arx(&c, a);
        assert_eq!(l.trace, x.trace, "{tg}: Lean × ARX, {}\n{src}", first_diff(&l.trace, &x.trace));
        assert_eq!(l.result, x.result, "{tg}: desfecho Lean × ARX\n{src}");
        if python {
            let p = run_python(&c, &tg, a);
            assert_eq!(x.trace, p.trace, "{tg}: ARX × Python, {}\n{src}", first_diff(&x.trace, &p.trace));
            assert_eq!(x.result, p.result, "{tg}: desfecho ARX × Python\n{src}");
            assert_eq!(x.code, p.code, "{tg}: código da falha ARX × Python\n{src}");
        }
        t.r0640 += usize::from(x.code.as_deref() == Some("R0640"));
        t.runs += 1;
        t.certified_runs += usize::from(certified);
        t.fail_runs += usize::from(l.result["r"] == "fail");
        t.abort_runs += usize::from(l.result["r"] == "abort");
        t.events += l.trace.len();
        for e in &l.trace {
            let k = ["call", "query", "transfer"]
                .iter()
                .find_map(|f| e[*f].as_str().map(|s| format!("{f} {s}")))
                .unwrap_or_else(|| format!("dec {}", e["dec"].as_str().unwrap()));
            *t.kinds.entry(k).or_default() += 1;
        }
    }
    true
}

fn program(body: &str) -> String {
    program_with("Text", 2, "\"pendente\"", body)
}

fn program_with(ret: &str, fuel: u32, lit: &str, body: &str) -> String {
    let h = handler(ret, fuel, lit);
    format!("{HEAD}{AGENT}  on go({SIG}) -> {ret} {EFFECTS} {{\n    {body}\n  }}\n{h}}}\n")
}

// ------------------------------------------------------------------ casos hostis

const SAGA_A: &str = "let r = atomic recover okp(c) {\n      ";
const SAGA_B: &str = "\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    ";

/// Cada caso exercita um ramo de F₂ (`Core.unkOut`, `afterAbort`), com as 8 entradas.
pub const HOSTIS: [(&str, &str); 22] = [
    // fora de saga: o desfecho da chamada, o reenvio, a transferência e o encerramento
    ("reenvio", "~let v = kpay(c, x, keys.mint())\n    echo(c, v)"),
    ("consulta", "~let v = kq(c, x, keys.mint())\n    echo(c, v)"),
    ("opaco", "~let v = ko(c, x, keys.mint())\n    echo(c, v)"),
    // depois do encerramento, nada do evento roda
    ("encerra_antes_do_efeito", "~kpay(c, x, keys.mint())\n    pay2(c, \"depois\")\n    \"fim\""),
    // na saga: a operação em aberto entra no quadro e é compensada; "não aplicada" sai dele
    ("saga_compensa_pendente", "hold(c, \"a\")\n      kpay(c, x, keys.mint())\n      echo(c, \"zz\")~r"),
    ("saga_encerra_e_compensa", "hold(c, \"a\")\n      kpay(c, x, keys.mint())~pay2(c, r)\n    r"),
    ("saga_consulta", "hold(c, y)\n      kq(c, x, keys.mint())\n      kpay(c, y, keys.mint())~r"),
    // o provedor opaco não entra em `atomic` (T0305): depois da saga
    ("opaco_depois_da_saga", "kpay(c, y, keys.mint())~let w = ko(c, x, keys.mint())\n    r ++ w"),
    // a sonda depois do encerramento, e a compensação que falha (`rf`) leva ao tratador
    ("saga_compensacao_falha", "kpay(c, x, keys.mint())\n      kpay(c, y, keys.mint())~r"),
    // o encerramento no tratador `on failure`
    (
        "encerra_no_on_failure",
        "~let r = atomic recover okp(c) {\n      hold(c, \"a\")\n      echo(c, \"zz\")\n      \"ok\"\n    } on failure(e) {\n      kpay(c, x, keys.mint())\n      \"f\"\n    } on compensation_failed(cf) { \"cf\" }\n    r",
    ),
    // saga aninhada: o encerramento atravessa as duas
    (
        "aninhada",
        "hold(c, \"a\")\n      let s = atomic recover okp(c) {\n        kpay(c, x, keys.mint())\n        \"in\"\n      } on failure(e) { \"fi\" } on compensation_failed(cf) { \"ci\" }\n      pay2(c, s)~r",
    ),
    // irrevogável com chave, fora de saga, e o canal público com chave
    ("irrevogavel", "~commit kwipe(c, x, keys.mint())\n    \"w\""),
    ("canal_publico", "~kpub(c, y, keys.mint())\n    pub(c, \"fim\")\n    \"p\""),
    // a chamada com chave depois de um `refine` e dentro dos dois ramos de um `if`
    (
        "depois_de_refine",
        "~let v = refine infer planner -> Text[..16] { q1 = quote(fit(x, 4)) } by P else { \"e\" }\n    kpay(c, x, keys.mint())\n    v",
    ),
    ("nos_ramos", "~let v = if x == \"a\" { kpay(c, y, keys.mint()) } else { kq(c, x, keys.mint()) }\n    v"),
    // a compensação de uma operação com chave que terminou normalmente
    ("compensa_aplicada", "kpay(c, \"ok\", keys.mint())\n      kpay(c, x, keys.mint())\n      get(c, \"boom\")~r"),
    // revisão da E2 (BAIXA 6): formas que o gerador não produzia
    ("em_for", "~for i in [x, y] {\n      kq(c, i, keys.mint())\n    }\n    \"f\""),
    ("em_for_na_saga", "for i in [y, x] {\n        kpay(c, i, keys.mint())\n      }~r"),
    ("em_quantificador", "~let b = all i in [x, y] => kq(c, i, keys.mint()) != \"pa\"\n    if b { \"t\" } else { \"f\" }"),
    ("no_on_compensation_failed", "~let r = atomic recover okp(c) {\n      kpay(c, \"rf\", keys.mint())\n      echo(c, \"zz\")\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) {\n      kpay(c, x, keys.mint())\n      \"cf\"\n    }\n    r"),
    ("no_else_do_refine", "~let v = refine infer planner -> Text[..16] { q2 = quote(fit(y, 4)) } by P else { kq(c, x, keys.mint()) }\n    v"),
    // a sonda não confirma: o encerramento vai ao tratador de `compensation_failed`
    ("sonda_falsa", "~let r = atomic recover okq(c) {\n      hold(c, \"a\")\n      kpay(c, x, keys.mint())\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    r"),
];

fn hostile(body: &str) -> String {
    let (saga, rest) = body.split_once('~').unwrap();
    if saga.is_empty() {
        program(rest)
    } else {
        program(&format!("{SAGA_A}{saga}{SAGA_B}{rest}"))
    }
}

/// Outros tratadores (segunda revisão da E2, BAIXA 1): o combustível e o literal do `else`, que
/// a tradução leva ao modelo, variam. Cada caso: o tipo do evento, o combustível, o literal e o
/// corpo (com o `~` dos casos acima).
pub const HOSTIS_TRATADOR: [(&str, &str, u32, &str, &str); 7] = [
    (
        "combustivel_1",
        "Text",
        1,
        "\"p1\"",
        "~let v = kpay(c, x, keys.mint())\n    let w = kq(c, x ++ \"q\", keys.mint())\n    echo(c, v ++ w)",
    ),
    (
        "combustivel_3",
        "Text",
        3,
        "\"p3\"",
        "~let v = kpay(c, x, keys.mint())\n    let w = kq(c, x ++ \"q\", keys.mint())\n    echo(c, v ++ w)",
    ),
    ("combustivel_3_na_saga", "Text", 3, "\"p3\"", "kpay(c, x, keys.mint())\n      kq(c, x ++ \"q\", keys.mint())~r"),
    ("literal_int", "Int", 2, "7", "~kpay(c, x, keys.mint())\n    kq(c, y, keys.mint())\n    3"),
    ("literal_bool", "Bool", 2, "false", "~kpay(c, x, keys.mint())\n    kq(c, y, keys.mint())\n    true"),
    // F2-TYPED-EXIT: o construtor sem campos do tipo declarado, fora e dentro de saga
    ("literal_construtor", "Outcome", 2, "Review", "~kpay(c, x, keys.mint())\n    kq(c, y, keys.mint())\n    Done"),
    (
        "literal_construtor_na_saga",
        "Outcome",
        1,
        "Review",
        "kpay(c, x, keys.mint())\n      kq(c, y, keys.mint())~if r == \"ok\" { Done } else { Review }",
    ),
];

/// Um tratador que devolve `Unit` (`else { transfer p }`) não tem a forma de F₂: o `transfer p`
/// é a cauda do bloco, e a tradução exige o literal depois dele. Fica fora de F (não certificado),
/// o que é conservador; o ramo `Lit::Unit` da tradução não é alcançado (segunda revisão da E2).
#[test]
fn e2c_tratador_unit_fica_fora_de_f() {
    let _g = f2_on();
    if ath_check::flow::binary().is_none() {
        eprintln!("ath-flow ausente: teste pulado");
        return;
    }
    let src = hostile_with("Unit", 2, "", "~kpay(c, x, keys.mint())\n    kq(c, y, keys.mint())\n    pub(c, \"fim\")");
    let c = athc::compile(&src).expect("compila");
    let u = c.check.flow.iter().find(|u| u.name() == "A.on go").expect("unidade");
    assert!(matches!(&u.state, ath_check::flow::State::Outside(why) if why.contains("forma de F₂")), "{:?}", u.state);
}

fn hostile_with(ret: &str, fuel: u32, lit: &str, body: &str) -> String {
    let (saga, rest) = body.split_once('~').unwrap();
    if saga.is_empty() {
        program_with(ret, fuel, lit, rest)
    } else {
        program_with(ret, fuel, lit, &format!("{SAGA_A}{saga}{SAGA_B}{rest}"))
    }
}

#[test]
fn e2c_casos_hostis() {
    let _g = f2_on();
    if ath_check::flow::binary().is_none() {
        eprintln!("ath-flow ausente: teste pulado");
        return;
    }
    let mut t = Tally::default();
    for (name, body) in HOSTIS {
        let src = hostile(body);
        eprintln!("caso hostil/{name}");
        t.programs += 1;
        assert!(tripod(&format!("hostil/{name}"), &src, &mut t), "{name}: fora de F\n{src}");
    }
    for (name, ret, fuel, lit, body) in HOSTIS_TRATADOR {
        let src = hostile_with(ret, fuel, lit, body);
        eprintln!("caso hostil/{name}");
        t.programs += 1;
        assert!(tripod(&format!("hostil/{name}"), &src, &mut t), "{name}: fora de F\n{src}");
        if name.starts_with("literal_construtor") {
            // F2-TYPED-EXIT: o tratador com construtor sem campos está em F e é certificado
            let c = athc::compile(&src).expect("compila");
            let u = c.check.flow.iter().find(|u| u.name() == "A.on go").expect("unidade");
            assert!(matches!(u.state, ath_check::flow::State::Certified { ok: true }), "{name}: {:?}", u.state);
        }
    }
    assert_eq!(t.not_compiled, 0, "{t:?}");
    eprintln!("E2c hostis: {t:?}");
    for k in [
        "call kpay",
        "call krefund",
        "query kq",
        "transfer kpay",
        "transfer kq",
        "transfer ko",
        "call kwipe",
        "call kpub",
    ] {
        assert!(t.kinds.get(k).copied().unwrap_or(0) > 0, "cobertura sem `{k}`: {t:?}");
    }
    assert!(t.abort_runs > 0 && t.fail_runs > 0, "{t:?}");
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
    /// `commit` não entra em `for`; chamadas com chave entram (revisão da E2, BAIXA 6).
    in_loop: bool,
}

const LITS: [&str; 9] =
    ["\"a\"", "\"to\"", "\"tot2\"", "\"totna\"", "\"totex\"", "\"zz\"", "\"rf\"", "\"no\"", "\"ok\""];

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
    fn bexpr(&mut self) -> String {
        match self.r.pick(3) {
            0 => format!("{} == {}", self.atom(), self.atom()),
            1 => format!("contains({}, \"o\")", self.atom()),
            _ => format!("n < {}", self.r.pick(5)),
        }
    }
    /// Uma chamada com chave que devolve texto.
    fn kcall(&mut self) -> String {
        let a = self.atom();
        // o provedor opaco não entra em `atomic` (T0305)
        match self.r.pick(if self.in_atomic { 2 } else { 3 }) {
            0 => format!("kpay(c, {a}, keys.mint())"),
            1 => format!("kq(c, {a}, keys.mint())"),
            _ => format!("ko(c, {a}, keys.mint())"),
        }
    }
    fn texpr(&mut self, d: u32) -> String {
        if d == 0 {
            return self.atom();
        }
        match self.r.pick(8) {
            0 | 1 => self.atom(),
            2 => format!("echo(c, {})", self.texpr(d - 1)),
            3 => format!("{} ++ {}", self.atom(), self.atom()),
            4 => format!("if {} {{ {} }} else {{ {} }}", self.bexpr(), self.texpr(d - 1), self.texpr(d - 1)),
            5 | 6 => self.kcall(),
            _ => {
                self.n += 1;
                let q = self.n;
                let (d0, e) = (self.atom(), self.atom());
                format!("refine infer planner -> Text[..16] {{ q{q} = quote(fit({d0}, 4)) }} by P else {{ {e} }}")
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
        match self.r.pick(top) {
            0 | 1 => {
                let e = self.texpr(2);
                let v = self.fresh();
                out.push(format!("let {v} = {e}"));
                self.vars.push(v);
            }
            2 => out.push(format!("pay2(c, {})", self.texpr(1))),
            3 => out.push(format!("pub(c, {})", self.atom())),
            4 => out.push(self.kcall()),
            5 if self.in_atomic => out.push(format!("kpay(c, {}, keys.mint())", self.atom())),
            5 if !self.in_loop => {
                out.push(format!("if {} {{ commit kwipe(c, {}, keys.mint()) }}", self.bexpr(), self.atom()))
            }
            5 => out.push(format!("echo(c, {})", self.atom())),
            6 => out.push(format!("kpub(c, {}, keys.mint())", self.atom())),
            7 if self.in_atomic => out.push(format!("hold(c, {})", self.atom())),
            7 => out.push(format!("echo(c, {})", self.atom())),
            8 | 9 if !self.in_atomic => {
                let v = self.fresh();
                let saved = (self.vars.clone(), self.in_atomic);
                self.in_atomic = true;
                let mut body = vec![format!("hold(c, {})", self.atom())];
                self.stmts(depth.saturating_sub(1), &mut body);
                self.vars = saved.0.clone();
                let mut fb = Vec::new();
                self.stmts(0, &mut fb);
                self.vars = saved.0.clone();
                self.in_atomic = saved.1;
                out.push(format!(
                    "let {v} = atomic recover okp(c) {{\n      {}\n      \"ok\"\n    }} on failure(e) {{\n      {}\n      \"f\"\n    }} on compensation_failed(cf) {{ \"cf\" }}",
                    body.join("\n      "),
                    fb.join("\n      ")
                ));
                self.vars = saved.0;
                self.vars.push(v);
            }
            8 | 9 => out.push(format!("echo(c, {})", self.atom())),
            10 if self.r.pick(2) == 0 => {
                let k = self.fresh();
                let (a, b) = (self.atom(), self.atom());
                let saved = (self.vars.clone(), self.in_loop);
                self.vars.push(k.clone());
                self.in_loop = true;
                let mut body = Vec::new();
                self.stmts(depth - 1, &mut body);
                self.vars = saved.0;
                self.in_loop = saved.1;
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
        in_loop: false,
    };
    let mut body = Vec::new();
    g.stmts(2, &mut body);
    let last = g.texpr(1);
    body.push(last);
    program(&body.join("\n    "))
}

/// **Um host que não adota a derivação é recusado** (`K0006`). O padrão de `Host::set_key_ids` é
/// "não adotei": um host que embrulha outro e não repassa a derivação mandaria a compensação com
/// a identidade da operação, em silêncio. O mundo simulado, que não tem identidade externa, adota.
#[test]
fn um_host_que_nao_adota_a_derivacao_e_recusado() {
    struct Mudo;
    impl Host for Mudo {
        fn call(&mut self, _: &str, _: &[Value]) -> Result<(Value, f64), HostError> {
            Ok((Value::Unit, 0.0))
        }
        fn summary(&self) -> Vec<String> {
            Vec::new()
        }
    }
    let _g = f2_on();
    let c = athc::compile_with(&program("\"x\""), ath_check::FlowMode::Legacy).expect("compila");
    let ids = arx::keyid::KeyIds::with_secret("r", [1; 32]);
    let model = || Box::new(Model { salt: "s".into(), log: Rc::new(RefCell::new(Vec::new())) });
    let mut a = Arx::new(&c.module, Box::new(Mudo), model());
    assert!(a.set_key_ids(ids.clone()).is_err_and(|e| e.contains("K0006")));
    assert!(!a.key_ids().hardened(), "a derivação recusada não ficou no runtime");
    let sim = arx::host::SimWorld::from_json(&json!({})).unwrap();
    let mut b = Arx::new(&c.module, Box::new(sim), model());
    b.set_key_ids(ids.clone()).unwrap();
    assert_eq!(b.key_ids(), ids);
}

/// **`St.blame`, Lean × ARX.** Os casos hostis e `ATH_E2C_BLAME_N` (padrão 150; a medição
/// versionada usa 1500) programas gerados, nas entradas em que a reconciliação devolve um valor
/// fora do tipo. No modelo, a chamada falha com a operação registrada; no ARX, é o R0640 do
/// monitor de tipo sobre a resposta crua do host. A operação registrada aparece na compensação
/// (`krefund`) que o modelo e o ARX têm de fazer igual.
#[test]
fn e2c_blame_e_o_mesmo_do_modelo() {
    let _g = f2_on();
    if ath_check::flow::binary().is_none() {
        eprintln!("ath-flow ausente: teste pulado");
        return;
    }
    let mut t = Tally::default();
    for (name, body) in HOSTIS {
        eprintln!("caso hostil/{name} (blame)");
        t.programs += 1;
        let src = hostile(body);
        assert!(tripod_on(&format!("hostil/{name}"), &src, &mut t, &ARGS_BLAME, false), "{name}: fora de F");
    }
    for (name, ret, fuel, lit, body) in HOSTIS_TRATADOR {
        eprintln!("caso hostil/{name} (blame)");
        t.programs += 1;
        let src = hostile_with(ret, fuel, lit, body);
        assert!(tripod_on(&format!("hostil/{name}"), &src, &mut t, &ARGS_BLAME, false), "{name}: fora de F");
    }
    let hostile_r0640 = t.r0640;
    let n: u64 = std::env::var("ATH_E2C_BLAME_N").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    for seed in 0..n {
        t.programs += 1;
        if !tripod_on(&format!("gen/{seed}"), &generate(seed), &mut t, &ARGS_BLAME, false) {
            t.outside += 1;
        }
    }
    eprintln!("E2c blame: {t:?}");
    if let Ok(p) = std::env::var("ATH_E2C_BLAME_OUT") {
        let j = json!({
            "programs": t.programs, "outside": t.outside, "not_compiled": t.not_compiled, "runs": t.runs,
            "fail_runs": t.fail_runs, "abort_runs": t.abort_runs, "r0640_runs": t.r0640, "events": t.events,
            "kinds": t.kinds,
        });
        std::fs::write(root().join(p), serde_json::to_string_pretty(&j).unwrap() + "\n").unwrap();
    }
    assert!(hostile_r0640 > 0 && t.r0640 > hostile_r0640, "o monitor de tipo não foi exercitado: {t:?}");
    assert!(t.kinds.get("call krefund").copied().unwrap_or(0) > 0, "sem compensação depois da culpa: {t:?}");
}

#[test]
fn e2c_tripe_nos_gerados() {
    let _g = f2_on();
    if ath_check::flow::binary().is_none() {
        eprintln!("ath-flow ausente: teste pulado");
        return;
    }
    let n: u64 = std::env::var("ATH_E2C_N").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    let mut t = Tally::default();
    for seed in 0..n {
        let src = generate(seed);
        t.programs += 1;
        if !tripod(&format!("gen/{seed}"), &src, &mut t) {
            t.outside += 1;
        }
    }
    eprintln!("E2c gerados: {t:?}");
    if let Ok(p) = std::env::var("ATH_E2C_OUT") {
        let j = json!({
            "programs": t.programs, "outside": t.outside, "not_compiled": t.not_compiled, "runs": t.runs,
            "certified_runs": t.certified_runs, "fail_runs": t.fail_runs, "abort_runs": t.abort_runs,
            "events": t.events, "kinds": t.kinds,
        });
        std::fs::write(root().join(p), serde_json::to_string_pretty(&j).unwrap() + "\n").unwrap();
    }
    assert!(t.runs as u64 >= n * 4, "programas demais fora de F ou sem compilar: {t:?}");
    for k in ["call kpay", "call krefund", "query kq", "transfer kpay", "transfer ko", "dec acc", "dec err"] {
        assert!(t.kinds.get(k).copied().unwrap_or(0) > 0, "cobertura sem `{k}`: {t:?}");
    }
    assert!(t.abort_runs > 0 && t.fail_runs > 0 && t.fail_runs + t.abort_runs < t.runs, "desfechos: {t:?}");
}

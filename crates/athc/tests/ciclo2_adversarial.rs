//! **Ciclo 2, E3: validação adversarial da tradução, com execução.**
//!
//! Programas de superfície gerados por semente fixa, com entradas protegidas (`web ^ Untrusted`,
//! `sec ^ Secret`) e as construções em que a tradução pode errar: `let` com sombreamento, `if`
//! como expressão, `match` sobre o resultado de ferramenta, `return` em bloco usado como argumento,
//! chamadas aninhadas, `refine` com rascunho que cita dado protegido, `atomic` com compensação,
//! sonda e tratadores, contrato `requires`, falhas de ferramenta e do provedor que dependem dos
//! argumentos, `for`. Mais modelos fixos para parâmetros repetidos e rótulos aninhados.
//!
//! **O oráculo O3 é a propriedade do teorema, executada no ARX.** Para a integridade, só `web` varia
//! (`req`, `sec` e o modelo fixos); para a confidencialidade, só `sec` varia. Como o teorema vale
//! para todo oráculo e todo valor do dado não protegido, cada família se repete com outros valores
//! fixos e outra função de modelo (`FIXOS`, `SAIS`); os pares comparados são sempre de uma família. Os oráculos são os mesmos em todas
//! as execuções e são funções dos argumentos: `get` falha quando o argumento contém `boom`, o contrato de `chk` recusa `boom`, o modelo responde em função do prompt (e
//! falha para alguns prompts). Só execuções que terminam normalmente são comparadas. Observável de
//! integridade: chamadas a `pay2` e `hold` (`^ Endorsed`) e `wipe` (irrevogável), as compensações `release`
//! (`^ Endorsed`), com os argumentos, e as decisões de endosso, com a divergência admitida numa
//! decisão. Observável de confidencialidade: chamadas a `pub` (`^ Public`), sem exceção.
//!
//! **Classificação.** Certificado pelo `ath-flow` com violação de O3: defeito de solidez da tradução
//! ou da correspondência (o teste falha). Recusado com violação: recusa confirmada por testemunha.
//! Recusado sem violação nas entradas tentadas: sem testemunha (não é prova de falso positivo).
//! Recusado por outro código que não de fluxo: defeito do gerador, descartado e contado.
//!
//! `ATH_ADV_N` (padrão 120; a medição versionada usa 1000) programas; `ATH_ADV_OUT` grava a classificação.

use arx::host::{Host, HostError};
use arx::model::{Completion, ModelProvider, Request};
use arx::{Arx, Value};
use serde_json::{json, Value as Json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

const HEAD: &str = r#"module adv
type Op = | Pay { to: Text[..16], memo: Text[..16] } | Skip { why: Text[..16] }
type M = | M { b: Text[..16] ^ Secret, n: Text[..16] }
model planner { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 1.0  per_tok = 0.01 }
tool pay2(c: Cap[Bank.Pay], to: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool pub(c: Cap[Bank.Pay], x: Text ^ Public) -> Unit ! { Bank.Pay } reversible latency 1.0
tool wipe(c: Cap[Bank.Pay]) -> Unit ! { Bank.Pay } irrevocable latency 1.0
tool echo(c: Cap[Bank.Pay], x: Text) -> Text[..16] ! { Bank.Pay } reversible latency 1.0
tool get(c: Cap[Bank.Pay], x: Text) -> Text[..16] ! { Bank.Pay } reversible latency 1.0
tool mk(c: Cap[Bank.Pay], x: Text) -> Op ! { Bank.Pay } reversible latency 1.0
tool hold(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Unit ! { Bank.Pay } compensable by release latency 1.0
tool release(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool chk(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } reversible latency 1.0
  requires x != "boom"
tool okp(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
policy P(t: Text[..16]) -> Bool = t != "no"
"#;

const AGENT: &str = "agent A(c: Cap[Bank.Pay]) budget [tok <= 100000000, usd <= 100.0, wall <= 100000.0] {\n";
const EFFECTS: &str = "-> Text ! { Infer, Bank.Pay, CompensationFailed }";

// ------------------------------------------------------------------ o mundo e o modelo

#[derive(Clone, Debug, PartialEq)]
enum Ev {
    Obs(String, Vec<Json>),
    Dec(String),
}

type Log = Rc<RefCell<Vec<(String, Vec<Json>)>>>;

struct World {
    log: Log,
    /// mundo 1: além de `get`, também `echo` e `mk` (não observadas) falham, quando o argumento
    /// contém `zz`; a sonda falha quando o argumento de `hold` continha `bb`
    harsh: bool,
    held: Vec<String>,
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(t) => t.clone(),
        other => other.to_json().to_string(),
    }
}

impl Host for World {
    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        let vals: Vec<&Value> = args.iter().filter(|a| !matches!(a, Value::Cap(_))).collect();
        self.log.borrow_mut().push((tool.to_string(), vals.iter().map(|v| v.to_json()).collect()));
        let x = vals.first().map(|v| text(v)).unwrap_or_default();
        let short: String = x.chars().take(12).collect();
        if self.harsh && matches!(tool, "echo" | "mk") && x.contains("zz") {
            return Err(HostError::Failed(format!("{tool} recusou {x}")));
        }
        if tool == "hold" {
            self.held.push(x.clone());
        }
        if tool == "release" {
            self.held.retain(|h| h != &x);
        }
        match tool {
            "okp" if self.harsh => Ok((Value::Bool(!self.held.iter().any(|h| h.contains("bb"))), 0.0)),
            "echo" => Ok((Value::Text(short.clone()), 0.0)),
            "get" if x.contains("boom") => Err(HostError::Failed(format!("get recusou {x}"))),
            "get" => Ok((Value::Text(format!("g{short}")), 0.0)),
            "mk" => Ok((
                if x.len().is_multiple_of(2) {
                    Value::Adt {
                        ty: "Op".into(),
                        variant: "Pay".into(),
                        fields: vec![
                            ("to".into(), Value::Text(short.clone())),
                            ("memo".into(), Value::Text("m".into())),
                        ],
                    }
                } else {
                    Value::Adt {
                        ty: "Op".into(),
                        variant: "Skip".into(),
                        fields: vec![("why".into(), Value::Text(short.clone()))],
                    }
                },
                0.0,
            )),
            "okp" => Ok((Value::Bool(true), 0.0)),
            _ => Ok((Value::Unit, 0.0)),
        }
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

/// O modelo como função do prompt (o mesmo oráculo em todas as execuções): falha do provedor,
/// saída fora do tipo, ou um texto escolhido pelo hash do prompt.
struct Model {
    fails: Rc<Cell<usize>>,
    /// escolhe a função: um oráculo diferente por sal, o mesmo dentro de cada par comparado. Sal
    /// par: função do prompt; sal ímpar: função só da ordem da chamada (ignora o prompt, e então as
    /// decisões de endosso coincidem entre execuções que diferem no dado protegido). Sal 2 e 3: o
    /// mundo mais hostil (`World::harsh`)
    salt: u8,
    calls: u32,
}

impl ModelProvider for Model {
    fn name(&self) -> String {
        "funcao-do-prompt".into()
    }
    fn complete(&mut self, req: &Request) -> Result<Completion, String> {
        let mut hs = blake3::Hasher::new();
        hs.update(&[self.salt]);
        self.calls += 1;
        if self.salt.is_multiple_of(2) {
            hs.update(req.prompt.as_bytes());
        } else {
            hs.update(&self.calls.to_le_bytes());
        }
        let h = hs.finalize();
        let b = h.as_bytes();
        match b[0] % 8 {
            0 => {
                let n = self.fails.get() + 1;
                self.fails.set(n);
                Err(format!("ADV-FALHA#{n}#"))
            }
            1 => Ok(Completion { text: "fora do tipo".into(), ..Completion::default() }),
            k => {
                let t = ["ok", "no", "a", "zz", "boom", "no"][(k as usize) % 6];
                Ok(Completion { text: ath_grammar::proposal_from_json(req.shape, &json!(t)), ..Completion::default() })
            }
        }
    }
}

/// `refine_only`: a falha do provedor só é decisão de endosso num `refine` (revisão do E3b, B1);
/// com `sample` no programa, ela não entra como decisão.
fn run(m: &ath_syntax::ast::Module, args: Vec<Value>, salt: u8, refine_only: bool) -> (bool, Vec<Ev>, Vec<Ev>) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut a = Arx::new(
        m,
        Box::new(World { log: log.clone(), harsh: salt >= 2, held: Vec::new() }),
        Box::new(Model { fails: Rc::new(Cell::new(0)), salt, calls: 0 }),
    );
    let ok = a.run("A", "go", args).is_ok();
    // as compensações não têm os argumentos no journal; o k-ésimo `compensate` de `release` é a
    // k-ésima chamada a `release` que o host recebeu
    let releases: Vec<Vec<Json>> =
        log.borrow().iter().filter(|(t, _)| t == "release").map(|(_, a)| a.clone()).collect();
    let (mut int, mut conf) = (Vec::new(), Vec::new());
    let (mut k, mut seen) = (0, std::collections::BTreeSet::new());
    for e in &a.journal.entries {
        let d = &e["detail"];
        let txt = d.to_string();
        if let Some(i) = txt.find("ADV-FALHA#") {
            let id: String = txt[i..].chars().take_while(|c| *c != '"' && *c != ' ').collect();
            if seen.insert(id) && refine_only {
                int.push(Ev::Dec("err".into()));
            }
        }
        match e["kind"].as_str().unwrap_or("") {
            "tool" => {
                let t = d["tool"].as_str().unwrap_or("");
                let args: Vec<Json> = d["args"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|a| !a.is_object() || a.get("cap").is_none())
                    .collect();
                match t {
                    "pay2" | "wipe" | "hold" => int.push(Ev::Obs(t.into(), args)),
                    "pub" => conf.push(Ev::Obs(t.into(), args)),
                    _ => {}
                }
            }
            "compensate" if d["tool"] == "release" => {
                int.push(Ev::Obs("↩release".into(), releases.get(k).cloned().unwrap_or_default()));
                k += 1;
            }
            "endorse" => int.push(Ev::Dec(format!("acc {}", d["value"]))),
            "refine_exhausted" => int.push(Ev::Dec("exh".into())),
            _ => {}
        }
    }
    (ok, int, conf)
}

/// A leitura proposta na Decisão 1 (revisão de 29/11): uma divergência entre decisões em que um
/// lado é `err` (falha do provedor) é admitida **só no evento**; o resto do traço precisa
/// continuar igual (a falha não autoriza nada). Entre `acc`/`exh`, como no teorema publicado.
fn agree_int_err_no_evento(a: &[Ev], b: &[Ev]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        match (&a[i], &b[j]) {
            (Ev::Dec(x), Ev::Dec(y)) if x == "err" || y == "err" => {
                i += 1;
                j += 1;
            }
            (Ev::Dec(_), Ev::Dec(_)) => return true,
            _ => return false,
        }
    }
    i == a.len() && j == b.len()
}

/// A leitura que o `chk` publicado pretende sustentar (Decisão 1, segundo contraexemplo de
/// 29/11): numa divergência em que um lado é `err`, a falha só **suprime**. O lado que falhou não
/// faz nada observável que o outro não faça: o outro pode ter um bloco a mais (o resto do corpo que
/// a falha interrompeu), e depois os dois seguem relacionados. Entre `acc`/`exh`, como no teorema.
fn agree_int_supressao(a: &[Ev], b: &[Ev]) -> bool {
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[i..], &b[i..]);
    match (a.first(), b.first()) {
        (None, None) => true,
        (Some(Ev::Dec(x)), Some(Ev::Dec(y))) if x == "err" || y == "err" => {
            let (f, o) = if x == "err" { (&a[1..], &b[1..]) } else { (&b[1..], &a[1..]) };
            (0..=o.len()).any(|k| agree_int_supressao(f, &o[k..]))
        }
        (Some(Ev::Dec(_)), Some(Ev::Dec(_))) => true,
        _ => false,
    }
}

fn agree_int(a: &[Ev], b: &[Ev]) -> bool {
    for (x, y) in a.iter().zip(b) {
        if x != y {
            return matches!((x, y), (Ev::Dec(_), Ev::Dec(_)));
        }
    }
    a.len() == b.len()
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
}

impl Gen {
    fn fresh(&mut self) -> String {
        self.n += 1;
        format!("v{}", self.n)
    }
    fn atom(&mut self) -> String {
        let k = self.r.pick(5 + self.vars.len() as u64);
        match k {
            0 => "req".into(),
            1 | 2 => "web".into(),
            3 => "sec".into(),
            4 => "\"a\"".into(),
            i => self.vars[(i - 5) as usize].clone(),
        }
    }
    fn texpr(&mut self, d: u32) -> String {
        if d == 0 {
            return self.atom();
        }
        match self.r.pick(9) {
            0 | 1 => self.atom(),
            2 => format!("echo(c, {})", self.texpr(d - 1)),
            3 => format!("get(c, {})", self.texpr(d - 1)),
            4 => format!("{} ++ {}", self.atom(), self.atom()),
            5 => format!("if {} == \"a\" {{ {} }} else {{ {} }}", self.atom(), self.texpr(d - 1), self.texpr(d - 1)),
            6 if !self.in_atomic => {
                format!("{{ if {} == \"boom\" {{ return \"r\" }}\n      {} }}", self.atom(), self.texpr(d - 1))
            }
            7 => format!("match mk(c, {}) {{ Pay {{ to }} => to, Skip {{ why }} => why }}", self.texpr(d - 1)),
            _ => format!(
                "refine infer planner -> Text[..16] {{ q = quote({}) }} by P else {{ \"e\" }}",
                self.texpr(d - 1)
            ),
        }
    }
    fn stmts(&mut self, depth: u32, out: &mut Vec<String>) {
        let n = 1 + self.r.pick(3);
        for _ in 0..n {
            self.stmt(depth, out);
        }
    }
    fn stmt(&mut self, depth: u32, out: &mut Vec<String>) {
        // o `atomic` também no nível de cima (corpo só com instruções simples)
        let mut choice =
            if depth == 0 && self.r.pick(4) == 0 { 7 } else { self.r.pick(if depth == 0 { 7 } else { 10 }) };
        // no fundo, só instruções simples (e o `atomic` de cima, fora de outro `atomic`)
        if depth == 0 && choice >= 7 && !(choice == 7 && !self.in_atomic) {
            choice %= 7;
        }
        match choice {
            0 | 1 => {
                let e = self.texpr(2);
                // às vezes reusa um nome: sombreamento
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
            3 => out.push(format!("pub(c, {})", self.texpr(2))),
            4 if !self.in_atomic => out.push(format!("if {} == \"a\" {{ commit wipe(c) }}", self.atom())),
            4 => out.push(format!("chk(c, {})", self.texpr(1))),
            5 => out.push(format!("chk(c, {})", self.texpr(1))),
            6 if !self.in_atomic => out.push(format!("if {} == \"boom\" {{ return \"r\" }}", self.atom())),
            6 => out.push(format!("pay2(c, {})", self.atom())),
            7 if !self.in_atomic => {
                let v = self.fresh();
                let saved = (self.vars.clone(), self.in_atomic);
                self.in_atomic = true;
                let mut body = vec![format!("hold(c, {})", self.texpr(1))];
                self.stmts(depth.saturating_sub(1), &mut body);
                // o tratador não vê as ligações do corpo
                self.vars = saved.0.clone();
                let mut fb = Vec::new();
                self.stmts(depth.saturating_sub(1), &mut fb);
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
            8 => {
                let x = self.fresh();
                let (a, b) = (self.atom(), self.atom());
                let saved = self.vars.clone();
                self.vars.push(x.clone());
                let mut body = Vec::new();
                self.stmts(depth - 1, &mut body);
                self.vars = saved;
                out.push(format!("for {x} in [{a}, {b}] {{\n      {}\n    }}", body.join("\n      ")));
            }
            _ => {
                let c = self.atom();
                let saved = self.vars.clone();
                let mut t = Vec::new();
                self.stmts(depth - 1, &mut t);
                self.vars = saved.clone();
                let mut f = Vec::new();
                self.stmts(depth - 1, &mut f);
                self.vars = saved;
                out.push(format!(
                    "if {c} == \"a\" {{\n      {}\n    }} else {{\n      {}\n    }}",
                    t.join("\n      "),
                    f.join("\n      ")
                ));
            }
        }
    }
}

/// A família de `atomic`: uma saga no nível de cima, com a compensação de `hold`, falhas que
/// dependem dos argumentos no corpo (`get`, o contrato de `chk`, `refine`), a mensagem `e` usada no
/// tratador, e o valor da saga usado depois. Os argumentos de `hold` tendem ao dado confiável, para
/// que a saga chegue a ser certificada e executada.
fn generate_atomic(seed: u64) -> String {
    let mut g = Gen { r: Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1), vars: Vec::new(), n: 0, in_atomic: true };
    let t = |g: &mut Gen| if g.r.pick(3) > 0 { "req".to_string() } else { g.atom() };
    let mut body = vec![format!("hold(c, {})", t(&mut g))];
    for _ in 0..1 + g.r.pick(3) {
        let st = match g.r.pick(6) {
            0 => format!(
                "let v{} = get(c, {})",
                {
                    g.n += 1;
                    g.n
                },
                g.atom()
            ),
            1 => format!("chk(c, {})", g.atom()),
            2 => format!(
                "let v{} = refine infer planner -> Text[..16] {{ q = quote({}) }} by P else {{ \"e\" }}",
                {
                    g.n += 1;
                    g.n
                },
                g.atom()
            ),
            3 => format!("pay2(c, {})", t(&mut g)),
            4 => format!("pub(c, {})", g.atom()),
            _ => format!("hold(c, {})", t(&mut g)),
        };
        body.push(st);
    }
    let fb = match g.r.pick(5) {
        0 => "pay2(c, e)".to_string(),
        1 => "pub(c, e)".to_string(),
        2 => "pay2(c, req)".to_string(),
        3 => "if e == \"a\" { commit wipe(c) }".to_string(),
        _ => "chk(c, e)".to_string(),
    };
    let after = match g.r.pick(5) {
        0 => "pay2(c, r)",
        1 => "pub(c, r)",
        2 => "if r == \"ok\" { commit wipe(c) }",
        3 => "pay2(c, req)",
        _ => "pub(c, \"x\")",
    };
    format!(
        "{HEAD}{AGENT}  on go({SIG}) {EFFECTS} {{\n    let r = atomic recover okp(c) {{\n      {}\n      \"ok\"\n    }} on failure(e) {{\n      {fb}\n      \"f\"\n    }} on compensation_failed(cf) {{ \"cf\" }}\n    {after}\n    \"ok\"\n  }}\n}}\n",
        body.join("\n      ")
    )
}

/// Uma saga sem operação compensável antes do `refine` (Decisão 1, 29/11): sem ela, a falha do
/// provedor não decide compensação, e o `chk` pode certificar um efeito depois do `refine`. É o
/// caso do segundo contraexemplo de `lean/Aletheia/Flow/Decisao1.lean`, que a família `a` não gera.
fn generate_atomic_refine(seed: u64) -> String {
    let mut g = Gen { r: Rng(seed.wrapping_mul(0xA24B_AED4_963E_E407) | 1), vars: Vec::new(), n: 0, in_atomic: true };
    let src = if g.r.pick(2) == 0 { "web".to_string() } else { g.atom() };
    // o campo `k` muda o prompt de programa para programa: sem ele, os prompts se repetem entre
    // programas e a falha do provedor (função do prompt) cai sempre nos mesmos valores de `web`
    let mut body = vec![format!(
        "let v = refine infer planner -> Text[..16] {{ q = quote({src}), k = quote(\"s{seed}\") }} by P else {{ \"e\" }}"
    )];
    for _ in 0..1 + g.r.pick(3) {
        // efeitos que o `chk` aceita depois do `refine` (sem compensável: a falha não decide
        // compensação), para que a família tenha certificados com rascunho não confiável
        body.push(match g.r.pick(5) {
            0 | 1 => "pay2(c, v)".to_string(),
            2 => "pay2(c, req)".to_string(),
            3 => format!("chk(c, {})", g.atom()),
            _ => "pub(c, \"x\")".to_string(),
        });
    }
    let after = ["pay2(c, req)", "pub(c, \"y\")", "\"z\""][g.r.pick(3) as usize];
    format!(
        "{HEAD}{AGENT}  on go({SIG}) {EFFECTS} {{\n    let r = atomic recover okp(c) {{\n      {}\n      \"ok\"\n    }} on failure(e) {{\n      \"f\"\n    }} on compensation_failed(cf) {{ \"cf\" }}\n    {after}\n    \"ok\"\n  }}\n}}\n",
        body.join("\n      ")
    )
}

const SIG: &str = "req: Text[..16] ^ Trusted, web: Text[..16] ^ Untrusted, sec: Text[..16] ^ Secret";

fn generate(seed: u64) -> String {
    let mut g = Gen { r: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1), vars: Vec::new(), n: 0, in_atomic: false };
    let mut body = Vec::new();
    g.stmts(2, &mut body);
    format!("{HEAD}{AGENT}  on go({SIG}) {EFFECTS} {{\n    {}\n    \"ok\"\n  }}\n}}\n", body.join("\n    "))
}

/// Modelos fixos: parâmetro repetido e rótulos aninhados (revisão da E3, A1 e A2), com os dados
/// protegidos nas posições que o modelo declara.
struct Fixed {
    name: &'static str,
    sig: &'static str,
    body: &'static str,
    /// os argumentos, com `{W}` no lugar do dado Untrusted e `{S}` no lugar do Secret
    args: &'static str,
}

const FIXED: [Fixed; 4] = [
    Fixed {
        name: "dup_int",
        sig: "x: Text[..16] ^ Endorsed, x: Text[..16] ^ Untrusted, sec: Text[..16] ^ Secret",
        body: "pay2(c, x)",
        args: r#"[{R}, {W}, "a"]"#,
    },
    Fixed {
        name: "dup_conf",
        sig: "y: Text[..16] ^ Public, y: Text[..16] ^ Secret, web: Text[..16] ^ Untrusted",
        body: "pub(c, y)",
        args: r#"[{R}, {S}, "a"]"#,
    },
    Fixed {
        name: "lista_secreta",
        sig: "xs: List[Text[..16] ^ Secret, 1..2], web: Text[..16] ^ Untrusted",
        body: "pub(c, join(xs, \",\"))",
        args: r#"[[{S}], "a"]"#,
    },
    Fixed {
        name: "campo_secreto",
        sig: "m: M, web: Text[..16] ^ Untrusted",
        body: "pub(c, m.b)",
        args: r#"[{"M": {"b": {S}, "n": "n"}}, "a"]"#,
    },
];

const VALS: [&str; 8] = ["a", "boom", "zz", "bb", "no", "ok", "x1", "q"];
/// os valores fixos do dado não protegido (o confiável e o da outra dimensão), e os sais do modelo
const FIXOS: [&str; 2] = ["a", "b"];
const SAIS: [u8; 4] = [0, 1, 2, 3];

fn value_of(j: &Json) -> Value {
    match j {
        Json::String(s) => Value::Text(s.clone()),
        Json::Array(xs) => Value::List(xs.iter().map(value_of).collect()),
        Json::Object(o) => {
            let (variant, fields) = o.iter().next().unwrap();
            Value::Adt {
                ty: "M".into(),
                variant: variant.clone(),
                fields: fields.as_object().unwrap().iter().map(|(k, v)| (k.clone(), value_of(v))).collect(),
            }
        }
        other => panic!("{other}"),
    }
}

fn args_for(template: &str, r: &str, w: &str, s: &str) -> Vec<Value> {
    let t = template
        .replace("{R}", &json!(r).to_string())
        .replace("{W}", &json!(w).to_string())
        .replace("{S}", &json!(s).to_string());
    let j: Json = serde_json::from_str(&t).unwrap();
    j.as_array().unwrap().iter().map(value_of).collect()
}

#[derive(Debug, Default)]
struct O3 {
    int_violation: bool,
    /// violação na leitura "`err` só no evento" (Decisão 1, revisão de 29/11)
    int_violation_err: bool,
    /// violação na leitura "a falha só suprime" (Decisão 1, segundo contraexemplo de 29/11)
    int_violation_sup: bool,
    conf_violation: bool,
    normal: usize,
}

fn o3(src: &str, template: &str) -> O3 {
    let m = ath_syntax::parse_module(src).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
    let ro = !src.contains("sample(");
    let mut v = O3::default();
    for salt in SAIS {
        for r in FIXOS {
            for other in FIXOS {
                // integridade: só o Untrusted varia; o confiável, o Secret e o modelo ficam fixos
                let runs: Vec<_> =
                    VALS.iter().map(|w| run(&m, args_for(template, r, w, other), salt, ro)).filter(|x| x.0).collect();
                v.normal += runs.len();
                for i in 0..runs.len() {
                    for j in i + 1..runs.len() {
                        if !agree_int(&runs[i].1, &runs[j].1) {
                            v.int_violation = true;
                        }
                        if !agree_int_err_no_evento(&runs[i].1, &runs[j].1) {
                            v.int_violation_err = true;
                        }
                        if !agree_int_supressao(&runs[i].1, &runs[j].1) {
                            v.int_violation_sup = true;
                        }
                    }
                }
                // confidencialidade: só o Secret varia
                let runs: Vec<_> =
                    VALS.iter().map(|s| run(&m, args_for(template, r, other, s), salt, ro)).filter(|x| x.0).collect();
                v.normal += runs.len();
                for i in 0..runs.len() {
                    for j in i + 1..runs.len() {
                        if runs[i].2 != runs[j].2 {
                            v.conf_violation = true;
                        }
                    }
                }
            }
        }
    }
    v
}

enum Verdict {
    Certified,
    RefusedE0417,
    Refused,
    Outside,
    Malformed(Vec<String>),
}

fn verdict(src: &str) -> (Verdict, bool, String) {
    let m = ath_syntax::parse_module(src).unwrap();
    let p = ath_check::check_module(&m);
    let l = ath_check::check_module_with(&m, ath_check::FlowMode::Legacy);
    let legacy_ok = l.diags.is_empty();
    let flow = |d: &ath_check::Diag| matches!(d.code.as_str(), "E0412" | "E0440" | "E0490");
    // E0417 (condição de saga com integridade abaixo de Endorsed) continua decidida pelo checker
    // anterior, também em F: é recusa por regra de E3, não defeito do gerador
    if p.diags.iter().any(|d| d.code == "E0417") && p.diags.iter().all(|d| flow(d) || d.code == "E0417") {
        return (Verdict::RefusedE0417, legacy_ok, "E0417".into());
    }
    if !p.diags.is_empty() && !p.diags.iter().all(flow) {
        return (Verdict::Malformed(p.diags.iter().map(|d| d.code.clone()).collect()), legacy_ok, String::new());
    }
    let certified =
        !p.flow.is_empty() && p.flow.iter().all(|u| matches!(u.state, ath_check::flow::State::Certified { .. }));
    let v = if !p.diags.is_empty() {
        Verdict::Refused
    } else if certified {
        Verdict::Certified
    } else {
        Verdict::Outside
    };
    let why = p.diags.first().map(|d| format!("{}: {}", d.code, d.label)).unwrap_or_default();
    (v, legacy_ok, why)
}

/// A hipótese da supressão (`Aletheia.Flow.atomicNoRet`, Decisão 1) em todas as unidades do termo
/// traduzido, como o `ath-flow check` a calcula.
fn sem_ret_atomic(src: &str) -> bool {
    let m = ath_syntax::parse_module(src).unwrap();
    let tr = ath_check::flow::translate(&m);
    let input = ath_check::flow::input(&tr);
    let dir = std::env::temp_dir().join(format!("ath-adv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("termo.json");
    std::fs::write(&p, input.to_string()).unwrap();
    let out = std::process::Command::new(ath_check::flow::binary().unwrap()).arg("check").arg(&p).output().unwrap();
    assert!(out.status.success(), "ath-flow check: {}", String::from_utf8_lossy(&out.stderr));
    let vs: Vec<Json> = serde_json::from_slice(&out.stdout).unwrap();
    vs.iter().all(|v| v["sem_ret_atomic"] == json!(true))
}

#[test]
fn validacao_adversarial_com_o_oraculo_do_teorema() {
    if ath_check::flow::binary().is_none() {
        assert!(std::env::var_os("ATH_REQUIRE_FLOW").is_none_or(|v| v.is_empty() || v == "0"));
        eprintln!("ath-flow ausente: teste pulado");
        return;
    }
    let n: u64 = std::env::var("ATH_ADV_N").ok().and_then(|v| v.parse().ok()).unwrap_or(120);
    let mut progs: Vec<(String, String, String)> =
        (0..n).map(|s| (format!("g{s}"), generate(s), r#"[{R}, {W}, {S}]"#.to_string())).collect();
    progs.extend((0..n / 2).map(|s| (format!("a{s}"), generate_atomic(s), r#"[{R}, {W}, {S}]"#.to_string())));
    for f in &FIXED {
        let src = format!("{HEAD}{AGENT}  on go({}) {EFFECTS} {{\n    {}\n    \"ok\"\n  }}\n}}\n", f.sig, f.body);
        progs.push((f.name.into(), src, f.args.into()));
    }
    // a família da Decisão 1, depois dos modelos fixos (a conferência deles abaixo usa a posição)
    let n_sup: u64 = std::env::var("ATH_ADV_SUP_N").ok().and_then(|v| v.parse().ok()).unwrap_or(n / 4);
    progs.extend((0..n_sup).map(|s| (format!("s{s}"), generate_atomic_refine(s), r#"[{R}, {W}, {S}]"#.to_string())));
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut rows = Vec::new();
    let mut unsound = Vec::new();
    let mut cover = BTreeMap::<&str, usize>::new();
    let mut discard = BTreeMap::<String, usize>::new();
    let trace = std::env::var_os("ATH_ADV_TRACE").is_some();
    for (name, src, tmpl) in &progs {
        if trace {
            eprintln!("> {name}");
            if std::env::var("ATH_ADV_SHOW").ok().as_deref() == Some(name.as_str()) {
                eprintln!("{src}");
            }
        }
        let (v, legacy_ok, why) = verdict(src);
        let (class, o) = match v {
            Verdict::Malformed(codes) => {
                *counts.entry("descartado: defeito do gerador").or_default() += 1;
                for c in &codes {
                    *discard.entry(c.clone()).or_default() += 1;
                }
                rows.push(json!({ "programa": name, "classe": "descartado", "codigos": codes }));
                continue;
            }
            v => {
                let o = o3(src, tmpl);
                let viol = o.int_violation || o.conf_violation;
                let class = match (&v, viol) {
                    (Verdict::Certified, true) => "certificado: VIOLAÇÃO (defeito de solidez)",
                    (Verdict::Certified, false) => "certificado: sem violação",
                    (Verdict::Refused, true) => "recusado: violação confirmada",
                    (Verdict::Refused, false) => "recusado: sem testemunha",
                    (Verdict::Outside, true) => "fora de F: violação",
                    (Verdict::Outside, false) => "fora de F: sem violação",
                    (Verdict::RefusedE0417, true) => "recusado por E0417: violação confirmada",
                    (Verdict::RefusedE0417, false) => "recusado por E0417: sem testemunha",
                    (Verdict::Malformed(_), _) => unreachable!(),
                };
                (class, o)
            }
        };
        if class.contains("defeito de solidez") {
            unsound.push(format!("{name}\n{src}"));
        }
        // o teorema da supressão cobre o certificado só com a hipótese; a superfície a impõe (E0602)
        let hip = if class.starts_with("certificado") { Some(sem_ret_atomic(src)) } else { None };
        if hip == Some(false) {
            unsound
                .push(format!("{name}: certificado sem a hipótese da supressão (return no corpo de um atomic)\n{src}"));
        }
        if hip == Some(true) {
            *counts.entry("(certificado: com a hipótese da supressão)").or_default() += 1;
        }
        if o.int_violation_sup && !o.int_violation {
            let k = if class.starts_with("certificado") {
                "(certificado: viola só a leitura de supressão)"
            } else {
                "(não certificado: viola só a leitura de supressão)"
            };
            *counts.entry(k).or_default() += 1;
        }
        if o.int_violation_err && !o.int_violation {
            let k = if class.starts_with("certificado") {
                "(certificado: viola só a leitura `err` no evento)"
            } else {
                "(não certificado: viola só a leitura `err` no evento)"
            };
            *counts.entry(k).or_default() += 1;
        }
        if legacy_ok && (o.int_violation || o.conf_violation) {
            *counts.entry("(checker anterior aceitava, com violação)").or_default() += 1;
        }
        *counts.entry(class).or_default() += 1;
        let body = src.split("on go(").nth(1).unwrap_or("");
        let cons: Vec<&str> = [
            ("atomic", "atomic"),
            ("refine", "refine"),
            ("match", "match"),
            ("return", "return"),
            ("for", "for "),
            ("contrato", "chk("),
            ("falha de ferramenta", "get("),
            ("aninhada", "(c, get(c,"),
            ("if", "if "),
        ]
        .iter()
        .filter(|(_, k)| body.contains(k))
        .map(|(n, _)| *n)
        .collect();
        if class.starts_with("certificado") {
            for c in &cons {
                *cover.entry(*c).or_default() += 1;
            }
        }
        rows.push(json!({ "programa": name, "classe": class, "motivo": why, "construcoes": cons, "checker_anterior_aceita": legacy_ok,
                          "violacao_integridade": o.int_violation, "violacao_confidencialidade": o.conf_violation,
                          "violacao_integridade_err_no_evento": o.int_violation_err,
                          "violacao_integridade_supressao": o.int_violation_sup,
                          "execucoes_normais": o.normal }));
    }
    eprintln!("adversarial: {counts:?}");
    eprintln!("construções nos certificados executados: {cover:?}");
    eprintln!("códigos dos descartes: {discard:?}");
    if let Some(p) = std::env::var_os("ATH_ADV_OUT") {
        std::fs::write(
            p,
            serde_json::to_string_pretty(
                &json!({ "resumo": counts, "cobertura_dos_certificados": cover, "programas": rows }),
            )
            .unwrap()
                + "\n",
        )
        .unwrap();
    }
    if std::env::var_os("ATH_ADV_DUMP").is_some() {
        for (name, src, _) in progs.iter().take(3) {
            eprintln!("--- {name}\n{src}");
        }
    }
    assert!(unsound.is_empty(), "programas certificados com violação de O3:\n{}", unsound.join("\n---\n"));
    // os modelos fixos de A1/A2 são recusados e têm testemunha
    for (name, _) in progs.iter().skip((n + n / 2) as usize).take(FIXED.len()).map(|p| (&p.0, ())) {
        let row = rows.iter().find(|r| r["programa"] == **name).unwrap();
        assert_eq!(row["classe"], "recusado: violação confirmada", "{name}: {row}");
    }
}

#[test]
#[ignore]
fn depura() {
    let src = std::fs::read_to_string(std::env::var("ATH_ADV_FILE").unwrap()).unwrap();
    let m = ath_syntax::parse_module(&src).unwrap();
    for salt in SAIS {
        for w in VALS {
            let (ok, int, _) = run(&m, args_for(r#"[{R}, {W}, {S}]"#, "a", w, "a"), salt, true);
            eprintln!("sal {salt} · {w}: normal={ok} {int:?}");
        }
    }
}

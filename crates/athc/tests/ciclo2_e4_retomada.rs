//! **Ciclo 2, E4: retomada depois de queda (RC5), com WAL e fita, e latência inválida do host.**
//! Os contraexemplos da quarta revisão independente da E4 (focada em tempo; `docs/CICLO-2.md`,
//! seção 22), como regressões:
//!
//! * R4-A1: uma compensação que a retomada pula (o WAL diz que já foi feita) não avança o relógio;
//!   saltar até o relógio absoluto da fita no `ret` seguinte punha a latência dela dentro do tempo
//!   decorrido do `await`. Agora o relógio em µs avança pelo `dt_us` de cada chamada da fita;
//! * compensações sem chave tinham uma só identidade na retomada: agora, a posição na saga;
//! * latência negativa ou não finita do host: recusada depois de aplicada (R0701).

use arx::host::{Host, HostError};
use arx::model::{Completion, ModelProvider, Request};
use arx::{Arx, Value};
use std::cell::RefCell;
use std::rc::Rc;

type Shared = Rc<RefCell<Vec<String>>>;

pub const HEAD: &str = r#"module r4
model planner { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 0.0  per_tok = 0.0 }
tool sh(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } compensable by unsh latency 10.0
tool unsh(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } reversible latency 10.0
tool boom(c: Cap[Bank.Pay]) -> Unit ! { Bank.Pay } reversible latency 1.0
tool pub(c: Cap[Bank.Pay], x: Text ^ Public) -> Unit ! { Bank.Pay } reversible latency 1.0
tool okp(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
tool okq(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
tool odd(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } reversible latency 1.0
"#;

pub const AGENT: &str = "agent A(c: Cap[Bank.Pay]) budget [tok <= 100000000, usd <= 100.0, wall <= 1000000.0] {\n";

pub struct W {
    pub log: Shared,
}

impl Host for W {
    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        let x =
            args.iter().find_map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).unwrap_or_default();
        self.log.borrow_mut().push(format!("{tool}({x})"));
        match tool {
            "boom" => Err(HostError::Failed("boom".into())),
            // latência do compensador: função da ferramenta e do argumento (hipótese da seção 4)
            "unsh" => Ok((Value::Unit, if x == "a" { 6.0 } else { 0.0 })),
            // latência fora de µs inteiros, função só do argumento (secreto)
            "odd" => Ok((Value::Unit, if x == "a" { 0.0123455 } else { 0.0 })),
            "pub" => Ok((Value::Unit, 1.0)),
            "okp" => Ok((Value::Bool(true), 0.0)),
            "okq" => Ok((Value::Bool(false), 0.0)),
            _ => Ok((Value::Unit, 0.0)),
        }
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

pub struct M;
impl ModelProvider for M {
    fn name(&self) -> String {
        "r4".into()
    }
    fn complete(&mut self, _req: &Request) -> Result<Completion, String> {
        Err("sem modelo".into())
    }
}

fn certified(src: &str) -> athc::Compiled {
    let c =
        athc::compile(src).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
    for u in &c.check.flow {
        eprintln!("fluxo: {:?}", u.state);
    }
    assert!(
        c.check.flow.iter().all(|u| matches!(u.state, ath_check::flow::State::Certified { ok: true })),
        "o programa deveria ser certificado"
    );
    c
}

fn args(y: &str) -> Vec<Value> {
    vec![Value::Text("q".into()), Value::Text(y.into()), Value::Int(0)]
}

/// R4-A1: a retomada reproduz a compensação do WAL sem restaurar o relógio em µs; o primeiro `ret`
/// lido da fita dentro do `await` seguinte faz o relógio saltar, e o salto (a latência do
/// compensador, função do argumento secreto) entra no tempo decorrido do `await`.
#[test]
fn retomada_com_compensacao_pulada_nao_desloca_o_await() {
    cenario(HEAD, "x: Text[..16] ^ Trusted, y: Text[..16] ^ Secret, n: Int ^ Trusted");
}

/// A variante de integridade: `pub` com parâmetro `^ Endorsed`, `y` não confiável.
#[test]
fn retomada_com_compensacao_pulada_nao_desloca_o_await_integridade() {
    let head = HEAD.replace("x: Text ^ Public", "x: Text ^ Endorsed");
    cenario(&head, "x: Text[..16] ^ Trusted, y: Text[..16] ^ Untrusted, n: Int ^ Trusted");
}

fn cenario(head: &str, sig: &str) {
    let body = "let r = atomic recover true {\n      sh(c, y)\n      boom(c)\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    let s = atomic recover okp(c) {\n      await { pub(c, \"p\")\n        okq(c) } within 10.0\n      \"ok\"\n    } on failure(e) { \"g\" } on compensation_failed(cf) { \"cf\" }\n    r";
    let src = format!(
        "{head}{AGENT}  on go({sig}) -> Text ! {{ Infer, Bank.Pay, CompensationFailed }} {{\n    {body}\n  }}\n}}\n"
    );
    let c = certified(&src);
    let dir = std::env::temp_dir().join(format!("aletheia-retomada-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pubs = |l: &[String]| l.iter().filter(|s| s.starts_with("pub")).count();
    let mut live_pubs = Vec::new();
    let mut resumed_pubs = Vec::new();
    for y in ["a", "b"] {
        let log1: Shared = Rc::new(RefCell::new(Vec::new()));
        let mut arx = Arx::new(&c.module, Box::new(W { log: log1.clone() }), Box::new(M));
        let (wp, tp) =
            (dir.join(format!("a-{y}-{}.wal", sig.len())), dir.join(format!("a-{y}-{}.wal.tape", sig.len())));
        let _ = std::fs::remove_file(&wp);
        let _ = std::fs::remove_file(&tp);
        arx.wal = Some(arx::wal::Wal::open(wp).unwrap());
        arx.tape = Some(arx::wal::Wal::open(tp).unwrap());
        let r1 = arx.run("A", "go", args(y)).map_err(|e| e.code.clone());
        let all1 = log1.borrow().clone();
        eprintln!("y={y} ao vivo: {all1:?} -> {r1:?}");
        live_pubs.push(pubs(&all1));
        let tape = arx.tape.as_ref().unwrap().log.entries.clone();
        let wal = arx.wal.as_ref().unwrap().log.entries.clone();
        // queda logo depois da primeira chamada `pub` dentro do `await`
        let first_pub =
            tape.iter().position(|e| e["kind"] == "ret" && e["detail"]["tool"] == "pub").expect("ret de pub");
        let saga2 = wal
            .iter()
            .position(|e| e["kind"] == "saga_begin" && e["detail"]["saga"] != wal[0]["detail"]["saga"])
            .unwrap_or(wal.len() - 1);
        let mut wcut = arx::journal::Journal::default();
        wcut.entries = wal[..=saga2].to_vec();
        let mut tcut = arx::journal::Journal::default();
        tcut.entries = tape[..=first_pub].to_vec();
        let calls_before: usize = tape[..=first_pub].iter().filter(|e| e["kind"] == "ret").count();
        // as compensações não têm `ret`: as chamadas do host antes da queda são as do registro
        let host_before: Vec<String> = {
            // tudo até a primeira `pub`, inclusive
            let i = all1.iter().position(|s| s.starts_with("pub")).unwrap();
            all1[..=i].to_vec()
        };
        let _ = calls_before;
        let log2: Shared = Rc::new(RefCell::new(Vec::new()));
        let mut arx2 = Arx::new(&c.module, Box::new(W { log: log2.clone() }), Box::new(M));
        let (wp2, tp2) =
            (dir.join(format!("b-{y}-{}.wal", sig.len())), dir.join(format!("b-{y}-{}.wal.tape", sig.len())));
        let _ = std::fs::remove_file(&wp2);
        let _ = std::fs::remove_file(&tp2);
        arx2.wal = Some(arx::wal::Wal::open(wp2).unwrap());
        arx2.tape = Some(arx::wal::Wal::open(tp2).unwrap());
        arx2.resume = Some(arx::resume::Resume::of(&wcut, &tcut));
        let r2 = arx2.run("A", "go", args(y)).map_err(|e| e.code.clone());
        let mut total = host_before.clone();
        total.extend(log2.borrow().iter().cloned());
        eprintln!("y={y} com queda e retomada: {total:?} -> {r2:?}");
        resumed_pubs.push(pubs(&total));
    }
    eprintln!("chamadas `pub` sem queda: {live_pubs:?}; com queda: {resumed_pubs:?}");
    assert_eq!(live_pubs[0], live_pubs[1], "sem queda o observável não depende de y");
    assert_eq!(
        resumed_pubs[0], resumed_pubs[1],
        "hostil/retomada_wal × R4-A1: com queda e retomada, o observável depende do dado protegido"
    );
    assert_eq!(resumed_pubs, live_pubs, "hostil/retomada_wal × a retomada é fiel à execução sem queda");
}

/// Fora do foco (não é tempo): duas compensações sem chave na mesma saga têm a mesma chave
/// `(saga, "")` em `Resume::compensated`; uma queda depois da primeira faz a retomada pular as duas.
#[test]
fn compensacoes_sem_chave_nao_colidem_na_retomada() {
    let body = "let r = atomic recover true {\n      sh(c, \"1\")\n      sh(c, \"2\")\n      boom(c)\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }\n    r";
    let src = format!(
        "{HEAD}{AGENT}  on go(x: Text[..16] ^ Trusted, y: Text[..16] ^ Trusted, n: Int ^ Trusted) -> Text ! {{ Infer, Bank.Pay, CompensationFailed }} {{\n    {body}\n  }}\n}}\n"
    );
    let c = certified(&src);
    let dir = std::env::temp_dir().join(format!("aletheia-retomada-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log1: Shared = Rc::new(RefCell::new(Vec::new()));
    let mut arx = Arx::new(&c.module, Box::new(W { log: log1.clone() }), Box::new(M));
    let (wp, tp) = (dir.join("k.wal"), dir.join("k.wal.tape"));
    let _ = std::fs::remove_file(&wp);
    let _ = std::fs::remove_file(&tp);
    arx.wal = Some(arx::wal::Wal::open(wp).unwrap());
    arx.tape = Some(arx::wal::Wal::open(tp).unwrap());
    let _ = arx.run("A", "go", args("q"));
    let all1 = log1.borrow().clone();
    let wal = arx.wal.as_ref().unwrap().log.entries.clone();
    let tape = arx.tape.as_ref().unwrap().log.entries.clone();
    let i = wal.iter().position(|e| e["kind"] == "compensated").unwrap();
    let mut wcut = arx::journal::Journal::default();
    wcut.entries = wal[..=i].to_vec();
    let mut tcut = arx::journal::Journal::default();
    tcut.entries = tape.clone();
    let log2: Shared = Rc::new(RefCell::new(Vec::new()));
    let mut arx2 = Arx::new(&c.module, Box::new(W { log: log2.clone() }), Box::new(M));
    let (wp2, tp2) = (dir.join("k2.wal"), dir.join("k2.wal.tape"));
    let _ = std::fs::remove_file(&wp2);
    let _ = std::fs::remove_file(&tp2);
    arx2.wal = Some(arx::wal::Wal::open(wp2).unwrap());
    arx2.tape = Some(arx::wal::Wal::open(tp2).unwrap());
    arx2.resume = Some(arx::resume::Resume::of(&wcut, &tcut));
    let r2 = arx2.run("A", "go", args("q"));
    eprintln!("desfecho retomado: {:?}", r2.map_err(|e| e.code));
    let n_unsh = all1.iter().position(|s| s.starts_with("unsh")).unwrap() + 1;
    let mut total = all1[..n_unsh].to_vec();
    total.extend(log2.borrow().iter().cloned());
    eprintln!("sem queda: {all1:?}\ncom queda depois da 1a compensação: {total:?}");
    assert_eq!(total, all1, "hostil/compensacoes_sem_chave × a retomada compensa cada operação uma vez");
}

/// Latência negativa vinda do host: o `ack` aceita (`lat > contrato` é falso) e o `await` não avança.
struct Neg(u32);
impl Host for Neg {
    fn call(&mut self, tool: &str, _args: &[Value]) -> Result<(Value, f64), HostError> {
        self.0 += 1;
        assert!(self.0 < 1000, "{} avaliações de `{tool}` sem o prazo de 10 s esgotar", self.0);
        Ok((Value::Bool(false), -5.0))
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

#[test]
fn latencia_negativa_do_host_e_recusada() {
    let body = "let s = atomic recover true {\n      await okq(c) within 10.0\n      \"ok\"\n    } on failure(e) { \"g\" } on compensation_failed(cf) { \"cf\" }\n    s";
    let src = format!(
        "{HEAD}{AGENT}  on go(x: Text[..16] ^ Trusted, y: Text[..16] ^ Trusted, n: Int ^ Trusted) -> Text ! {{ Infer, Bank.Pay, CompensationFailed }} {{\n    {body}\n  }}\n}}\n"
    );
    let c = certified(&src);
    let mut arx = Arx::new(&c.module, Box::new(Neg(0)), Box::new(M));
    // a primeira avaliação é recusada (R0701), o `atomic` captura e o tratador devolve "g"
    let r = arx.run("A", "go", args("q")).map(|v| v.show()).map_err(|e| e.code);
    assert_eq!(r, Ok("\"g\"".to_string()), "{r:?}");
    assert!(arx.journal.entries.iter().any(|e| e["kind"] == "contract_breach"), "o contrato de latência recusa");
}

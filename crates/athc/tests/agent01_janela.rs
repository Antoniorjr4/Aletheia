//! **Λgent-01, A2: a guarda da janela de idempotência, no runtime** (`Arx::resend_blocked`).
//!
//! Os testes de `agent01.rs` exercitam a guarda de fora, por processos `athc` com o relógio
//! deslocado. Aqui ela é exercitada por dentro, com um host de teste e um relógio do teste, para
//! cobrir o que um processo não deixa fabricar: o limite exato, o relógio indisponível, a intenção
//! sem o instante do primeiro envio (um WAL de antes da A2, ou incompleto) e as três vias de
//! reenvio (o tratador, a recuperação de uma intenção em aberto, `--retry-escalated`).
//!
//! E a regressão principal: **um host que não declara janela não é afetado em nada**: nenhum
//! campo novo no WAL, nenhuma leitura de relógio, os mesmos reenvios.

use arx::host::{Host, HostError};
use arx::model::{Completion, ModelProvider, Request};
use arx::{Arx, Value};
use serde_json::Value as Json;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, Ordering};

const SRC: &str = r#"module janela
tool pay(c: Cap[Bank.Pay], x: Text[..16] ^ Endorsed, k: own IdemKey) -> Text
  ! { Bank.Pay } irrevocable provider idempotent latency 1.0
agent A(c: Cap[Bank.Pay], keys: Cap[IdemKey.Mint]) budget [tok <= 1000, usd <= 1.0, wall <= 100000.0] {
  on go(x: Text[..16] ^ Trusted) -> Text ! { Bank.Pay, TimeoutUnknown } {
    let r = commit pay(c, x, keys.mint())
    "feito"
  }
  handle timeout_unknown(p: own Pending[_]) -> Text {
    reconcile p fuel 3 else {
      transfer p
      "transferida"
    }
  }
}
"#;

const DAY: u64 = 86_400;
const LIMIT: i64 = 82_800;

/// O relógio de parede do teste (negativo: indisponível). Os testes rodam um de cada vez.
static NOW: AtomicI64 = AtomicI64::new(0);
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Quantas vezes o runtime leu o relógio de parede (A3, dívida B5: o relatório da A2 dizia que,
/// sem janela declarada, o relógio não é lido, e nenhum teste contava as leituras).
static READS: AtomicI64 = AtomicI64::new(0);

fn clock() -> Option<u64> {
    READS.fetch_add(1, Ordering::SeqCst);
    u64::try_from(NOW.load(Ordering::SeqCst)).ok()
}

struct M;
impl ModelProvider for M {
    fn name(&self) -> String {
        "janela".into()
    }
    fn complete(&mut self, _req: &Request) -> Result<Completion, String> {
        Err("sem modelo".into())
    }
}

type Log = Rc<RefCell<Vec<String>>>;

/// O host: a primeira chamada fica sem resposta (resultado desconhecido) e, se `jump` é dado,
/// o relógio do teste salta esse tanto durante ela. Os reenvios respondem `resend`.
struct H {
    window: Option<u64>,
    jump: i64,
    /// o quanto o relógio salta durante cada reenvio
    slow: i64,
    resend: Result<&'static str, bool>,
    log: Log,
}

impl Host for H {
    fn call(&mut self, tool: &str, _args: &[Value]) -> Result<(Value, f64), HostError> {
        self.log.borrow_mut().push(format!("call {tool}"));
        NOW.fetch_add(self.jump, Ordering::SeqCst);
        Err(HostError::Timeout { elapsed: 1.0 })
    }
    fn resend(&mut self, tool: &str, _args: &[Value]) -> Result<(Value, f64), HostError> {
        self.log.borrow_mut().push(format!("resend {tool}"));
        NOW.fetch_add(self.slow, Ordering::SeqCst);
        match self.resend {
            Ok(v) => Ok((Value::Text(v.into()), 0.1)),
            Err(true) => Err(HostError::Failed("recusada".into())),
            Err(false) => Err(HostError::Timeout { elapsed: 0.1 }),
        }
    }
    fn window(&self, _tool: &str) -> Option<u64> {
        self.window
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

fn wal_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agent01-janela-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("{tag}.wal"));
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::remove_file(dir.join(format!("{tag}.wal.lock")));
    p
}

struct Ran {
    result: Result<String, String>,
    log: Vec<String>,
    wal: Vec<Json>,
    journal: Vec<Json>,
}

/// Uma execução do programa: `now` é o relógio na partida.
fn run(tag: &str, now: i64, h: impl FnOnce(Log) -> H) -> Ran {
    let c =
        athc::compile(SRC).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    NOW.store(now, Ordering::SeqCst);
    let mut arx = Arx::new(&c.module, Box::new(h(log.clone())), Box::new(M));
    arx.wall = clock;
    arx.wal = Some(arx::wal::Wal::open(wal_path(tag)).unwrap());
    let result = arx.run("A", "go", vec![Value::Text("x".into())]).map(|v| v.show()).map_err(|e| e.code);
    let wal = arx.wal.as_ref().unwrap().log.entries.clone();
    let journal = arx.journal.entries.clone();
    let log = log.borrow().clone();
    Ran { result, log, wal, journal }
}

fn intent(r: &Ran) -> &Json {
    r.wal.iter().find(|e| e["kind"] == "intent").expect("intenção no WAL")
}

fn kinds(j: &[Json]) -> Vec<&str> {
    j.iter().filter_map(|e| e["kind"].as_str()).collect()
}

/// **Sem janela declarada, nada muda.** Nenhum `at` na intenção, o relógio não é consultado (aqui
/// ele está indisponível, e depois salta um ano), os três reenvios saem, e o journal não tem
/// nenhuma entrada nova.
#[test]
fn sem_janela_declarada_nada_muda() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (tag, now, jump) in [("sem-a", -1, 0), ("sem-b", 1_000, 365 * 86_400), ("sem-c", 1_000_000, -999_999)] {
        READS.store(0, Ordering::SeqCst);
        let r = run(tag, now, |log| H { window: None, jump, slow: 0, resend: Err(false), log });
        assert_eq!(READS.load(Ordering::SeqCst), 0, "{tag}: o relógio foi lido sem janela declarada");
        assert_eq!(r.result.as_deref(), Ok("\"transferida\""), "{tag}");
        assert_eq!(r.log, vec!["call pay", "resend pay", "resend pay", "resend pay"], "{tag}");
        assert!(intent(&r)["detail"].get("at").is_none(), "{tag}: {}", intent(&r));
        assert!(!kinds(&r.journal).contains(&"window_blocked"), "{tag}");
        let ex = r.journal.iter().find(|e| e["kind"] == "reconcile_exhausted").unwrap();
        assert!(ex["detail"].get("blocked").is_none(), "{tag}: {ex}");
        assert!(r.journal.iter().all(|e| e["detail"].get("observed").is_none()), "{tag}");
    }
}

/// Com a janela declarada, a intenção grava o instante **anterior** ao envio (o relógio salta
/// durante a chamada, e o que fica gravado é o de antes), e o reenvio dentro do limite sai.
#[test]
fn a_intencao_grava_o_instante_anterior_ao_envio() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    READS.store(0, Ordering::SeqCst);
    let r = run("at", 5_000, |log| H { window: Some(DAY), jump: 600, slow: 0, resend: Ok("pago"), log });
    // (o contador está ligado: com a janela declarada, o relógio é lido)
    assert!(READS.load(Ordering::SeqCst) > 0);
    assert_eq!(r.result.as_deref(), Ok("\"feito\""));
    assert_eq!(intent(&r)["detail"]["at"], 5_000);
    assert_eq!(r.log, vec!["call pay", "resend pay"]);
    assert!(!kinds(&r.journal).contains(&"window_blocked"));
}

/// **O limite exato.** Com 24 h de retenção, o reenvio sai até 82 800 s (23 h) depois do instante
/// gravado, e não sai um segundo depois. Bloqueado, nenhum reenvio chega ao host, o tratador
/// recebe a obrigação de volta e transfere, e o journal diz que foi a janela.
#[test]
fn o_limite_exato_do_reenvio() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let r = run("limite-ok", 5_000, |log| H { window: Some(DAY), jump: LIMIT, slow: 0, resend: Ok("pago"), log });
    assert_eq!((r.result.as_deref(), r.log.len()), (Ok("\"feito\""), 2));

    let r = run("limite-fora", 5_000, |log| H { window: Some(DAY), jump: LIMIT + 1, slow: 0, resend: Ok("pago"), log });
    assert_eq!(r.result.as_deref(), Ok("\"transferida\""));
    assert_eq!(r.log, vec!["call pay"], "um reenvio saiu fora da janela");
    let b = r.journal.iter().find(|e| e["kind"] == "window_blocked").expect("journal sem `window_blocked`");
    assert_eq!((b["detail"]["key"].as_str(), b["detail"]["tool"].as_str()), (Some("k1"), Some("pay")));
    assert!(b["detail"]["reason"].as_str().unwrap().contains("82801 s"), "{b}");
    let ex = r.journal.iter().find(|e| e["kind"] == "reconcile_exhausted").unwrap();
    assert_eq!(ex["detail"]["blocked"], "window");
    // a obrigação não foi fechada nem perdida: está transferida
    assert_eq!(r.wal.iter().filter(|e| e["kind"] == "close").count(), 0);
    assert_eq!(r.wal.iter().filter(|e| e["kind"] == "escalate" && e["detail"]["reason"] == "transferred").count(), 1);

    // uma retenção de até uma hora não admite reenvio nenhum
    let r = run("curta", 5_000, |log| H { window: Some(3_600), jump: 0, slow: 0, resend: Ok("pago"), log });
    assert_eq!((r.result.as_deref(), r.log.len()), (Ok("\"transferida\""), 1));
}

/// **Incerteza temporal bloqueia.** O relógio andou para trás durante a chamada; ou estava
/// indisponível na hora do envio (a intenção fica sem `at`); ou ficou indisponível depois.
#[test]
fn incerteza_temporal_bloqueia_o_reenvio() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let r = run("tras", 50_000, |log| H { window: Some(DAY), jump: -1, slow: 0, resend: Ok("pago"), log });
    assert_eq!((r.result.as_deref(), r.log.len()), (Ok("\"transferida\""), 1));
    let why = r.journal.iter().find(|e| e["kind"] == "window_blocked").unwrap()["detail"]["reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(why.contains("anterior a um instante já registrado"), "{why}");

    let r = run("sem-relogio", -1, |log| H { window: Some(DAY), jump: 0, slow: 0, resend: Ok("pago"), log });
    assert_eq!((r.result.as_deref(), r.log.len()), (Ok("\"transferida\""), 1));
    assert!(intent(&r)["detail"].get("at").is_none());
    let why = r.journal.iter().find(|e| e["kind"] == "window_blocked").unwrap()["detail"]["reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(why.contains("não está registrado"), "{why}");

    // o relógio some depois do envio: de 5 000 para "indisponível"
    let r = run("some", 5_000, |log| H { window: Some(DAY), jump: -5_001, slow: 0, resend: Ok("pago"), log });
    assert_eq!((r.result.as_deref(), r.log.len()), (Ok("\"transferida\""), 1));
    let why = r.journal.iter().find(|e| e["kind"] == "window_blocked").unwrap()["detail"]["reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(why.contains("indisponível"), "{why}");
}

/// Um WAL com a intenção `det`, em aberto (sem desfecho) ou escalada, e a recuperação sobre ele
/// com o relógio em `now`. Devolve o que o host viu e os registros novos do WAL.
fn recover(
    tag: &str,
    det: Json,
    escalated: bool,
    now: i64,
    retry: bool,
    window: Option<u64>,
) -> (Vec<String>, Vec<Json>) {
    let c = athc::compile(SRC).unwrap();
    let p = wal_path(tag);
    {
        let mut w = arx::wal::Wal::open(p.clone()).unwrap();
        w.append(1.0, "intent", det);
        if escalated {
            w.append(2.0, "escalate", serde_json::json!({ "key": "k1", "reason": "transferred" }));
        }
    }
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    NOW.store(now, Ordering::SeqCst);
    let mut arx = Arx::new(
        &c.module,
        Box::new(H { window, jump: 0, slow: 0, resend: Ok("pago"), log: log.clone() }),
        Box::new(M),
    );
    arx.wall = clock;
    arx.wal = Some(arx::wal::Wal::open(p).unwrap());
    let new = arx.recover_with(3, retry);
    let seen = log.borrow().clone();
    (seen, new)
}

/// **A recuperação e `--retry-escalated` passam pela mesma guarda.** A intenção é a que uma
/// execução real gravou (`at` = 5 000). Dentro do limite, a recuperação reenvia e fecha. Fora
/// dele, com o relógio para trás, sem relógio, ou **sem o instante na intenção** (um WAL de antes
/// da A2, ou incompleto, retomado por um programa que declara a janela), nada é enviado e a
/// obrigação é escalada com o motivo da janela.
#[test]
fn a_recuperacao_passa_pela_mesma_guarda() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let r = run("origem", 5_000, |log| H { window: Some(DAY), jump: 0, slow: 0, resend: Err(false), log });
    let det = intent(&r)["detail"].clone();
    assert_eq!(det["at"], 5_000);
    let mut sem_at = det.clone();
    sem_at.as_object_mut().unwrap().remove("at");

    for escalated in [false, true] {
        let retry = escalated;
        let tag = |n: &str| format!("rec-{n}-{escalated}");
        // dentro do limite: reenvia e fecha como aplicada
        let (seen, new) = recover(&tag("ok"), det.clone(), escalated, 5_000 + LIMIT, retry, Some(DAY));
        assert_eq!(seen, vec!["resend pay"], "{escalated}");
        assert_eq!(
            (new.len(), new[0]["kind"].as_str(), new[0]["detail"]["status"].as_str()),
            (1, Some("close"), Some("done"))
        );
        // cada forma de incerteza: nada sai, e a escalada diz por quê
        for (n, d, now, what) in [
            ("vencida", det.clone(), 5_000 + LIMIT + 1, "limite de reenvio"),
            ("tras", det.clone(), 4_999, "anterior a um instante já registrado"),
            ("sem-relogio", det.clone(), -1, "indisponível"),
            ("sem-at", sem_at.clone(), 5_001, "não está registrado"),
        ] {
            let (seen, new) = recover(&tag(n), d, escalated, now, retry, Some(DAY));
            assert!(seen.is_empty(), "{n}/{escalated}: a recuperação enviou {seen:?}");
            assert_eq!(new.len(), 1, "{n}/{escalated}: {new:?}");
            assert_eq!(new[0]["kind"], "escalate", "{n}/{escalated}");
            let why = new[0]["detail"]["reason"].as_str().unwrap();
            assert!(why.starts_with("window: ") && why.contains(what), "{n}/{escalated}: {why}");
        }
        // sem janela declarada, a mesma intenção (com ou sem `at`) é reenviada, com qualquer relógio
        for (n, d, now) in [("legado-a", sem_at.clone(), -1), ("legado-b", det.clone(), 10 * DAY as i64)] {
            let (seen, new) = recover(&tag(n), d, escalated, now, retry, None);
            assert_eq!(seen, vec!["resend pay"], "{n}/{escalated}");
            assert_eq!(new[0]["kind"], "close", "{n}/{escalated}");
        }
    }
    // uma escalada não é reenviada sem `--retry-escalated`, com ou sem janela (como sempre)
    let (seen, new) = recover("rec-sem-retry", det, true, 5_001, false, Some(DAY));
    assert!(seen.is_empty() && new.is_empty());
}

/// **A guarda é conferida antes de CADA reenvio** (revisão independente, segunda rodada, N2). Cada
/// reenvio sem resposta demora uma hora. No tratador e na recuperação, o primeiro sai (a 30 s do
/// limite) e o segundo já não: uma passagem longa não atravessa a janela.
#[test]
fn a_guarda_e_conferida_antes_de_cada_reenvio() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // no tratador: a chamada consome o tempo até 30 s antes do limite
    let r = run("cada-tratador", 5_000, |log| H {
        window: Some(DAY),
        jump: LIMIT - 30,
        slow: 3_600,
        resend: Err(false),
        log,
    });
    assert_eq!(r.result.as_deref(), Ok("\"transferida\""));
    assert_eq!(r.log, vec!["call pay", "resend pay"], "o tratador reenviou fora da janela");
    assert!(kinds(&r.journal).contains(&"window_blocked"));
    // na recuperação, de uma intenção em aberto e de uma escalada
    let det =
        intent(&run("cada-origem", 5_000, |log| H { window: Some(DAY), jump: 0, slow: 0, resend: Err(false), log }))
            ["detail"]
            .clone();
    for escalated in [false, true] {
        let c = athc::compile(SRC).unwrap();
        let p = wal_path(&format!("cada-rec-{escalated}"));
        {
            let mut w = arx::wal::Wal::open(p.clone()).unwrap();
            w.append(1.0, "intent", det.clone());
            if escalated {
                w.append(2.0, "escalate", serde_json::json!({ "key": "k1", "reason": "transferred" }));
            }
        }
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        NOW.store(5_000 + LIMIT - 30, Ordering::SeqCst);
        let h = H { window: Some(DAY), jump: 0, slow: 3_600, resend: Err(false), log: log.clone() };
        let mut arx = Arx::new(&c.module, Box::new(h), Box::new(M));
        arx.wall = clock;
        arx.wal = Some(arx::wal::Wal::open(p).unwrap());
        let new = arx.recover_with(3, escalated);
        assert_eq!(*log.borrow(), vec!["resend pay"], "{escalated}: a recuperação reenviou fora da janela");
        assert_eq!(
            (new.len(), new[0]["kind"].as_str(), new[0]["detail"]["attempts"].as_u64()),
            (1, Some("escalate"), Some(1))
        );
        assert!(new[0]["detail"]["reason"].as_str().unwrap().starts_with("window: "), "{new:?}");
    }
}

/// Sem combustível nenhum reenvio sai, e fora da janela o motivo gravado continua sendo a janela
/// (revisão independente, terceira rodada).
#[test]
fn sem_combustivel_o_motivo_da_janela_e_preservado() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let det =
        intent(&run("zero-origem", 5_000, |log| H { window: Some(DAY), jump: 0, slow: 0, resend: Err(false), log }))
            ["detail"]
            .clone();
    for (now, window) in [(5_000 + 10 * DAY as i64, true), (5_001, false)] {
        let c = athc::compile(SRC).unwrap();
        let p = wal_path(&format!("zero-{window}"));
        arx::wal::Wal::open(p.clone()).unwrap().append(1.0, "intent", det.clone());
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        NOW.store(now, Ordering::SeqCst);
        let h = H { window: Some(DAY), jump: 0, slow: 0, resend: Ok("pago"), log: log.clone() };
        let mut arx = Arx::new(&c.module, Box::new(h), Box::new(M));
        arx.wall = clock;
        arx.wal = Some(arx::wal::Wal::open(p).unwrap());
        let new = arx.recover_with(0, false);
        assert!(log.borrow().is_empty());
        let why = new[0]["detail"]["reason"].as_str().unwrap();
        assert_eq!(why.starts_with("window: "), window, "{why}");
        assert!(new[0]["detail"].get("observed").is_none(), "{new:?}");
    }
}

/// Outra operação da mesma execução registrou um instante MAIOR que o relógio de agora: o relógio
/// andou para trás em relação ao WAL, mesmo estando depois do envio desta operação. Bloqueia.
#[test]
fn o_relogio_nao_pode_ser_anterior_a_nenhum_instante_do_wal() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let r = run("origem2", 5_000, |log| H { window: Some(DAY), jump: 0, slow: 0, resend: Err(false), log });
    let det = intent(&r)["detail"].clone();
    let mut later = det.clone();
    later["key"] = serde_json::json!("k2");
    later["at"] = serde_json::json!(9_000);
    let c = athc::compile(SRC).unwrap();
    let p = wal_path("dois");
    {
        let mut w = arx::wal::Wal::open(p.clone()).unwrap();
        w.append(1.0, "intent", det);
        w.append(2.0, "intent", later);
        w.append(3.0, "close", serde_json::json!({ "key": "k2", "status": "done", "evidence": "reply" }));
    }
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    NOW.store(8_000, Ordering::SeqCst);
    let mut arx = Arx::new(
        &c.module,
        Box::new(H { window: Some(DAY), jump: 0, slow: 0, resend: Ok("pago"), log: log.clone() }),
        Box::new(M),
    );
    arx.wall = clock;
    arx.wal = Some(arx::wal::Wal::open(p).unwrap());
    let new = arx.recover_with(3, false);
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
    assert!(new[0]["detail"]["reason"].as_str().unwrap().contains("(9000)"), "{new:?}");
}

/// Um host que **observa**: devolve em `observed()` o que guarda (consumido na leitura), como o
/// `bind` faz depois de uma resposta classificada como desconhecida. O host `H` acima não observa
/// nada, e por isso as asserções de `observed` ausente nos testes acima não exercitavam o filtro
/// `tries > 0` da recuperação (achado M3 da quarta revisão).
struct Observing {
    inner: H,
    seen: Option<Json>,
    /// o que o host passa a observar a cada reenvio
    on_resend: Option<Json>,
}

impl Host for Observing {
    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        self.inner.call(tool, args)
    }
    fn resend(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        if let Some(o) = &self.on_resend {
            self.seen = Some(o.clone());
        }
        self.inner.resend(tool, args)
    }
    fn window(&self, tool: &str) -> Option<u64> {
        self.inner.window(tool)
    }
    fn observed(&mut self) -> Option<Json> {
        self.seen.take()
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

/// **A3, dívida M3.** A escalada da recuperação leva o `observed` só quando houve reenvio nesta
/// passagem. Sem reenvio (janela bloqueada, combustível zero), um `observed` que o host ainda
/// guarde (de outra operação, de antes) não é anexado à obrigação; com reenvio, o da última
/// resposta é.
#[test]
fn o_observed_da_escalada_e_so_o_do_reenvio_desta_passagem() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let det =
        intent(&run("obs-origem", 5_000, |log| H { window: Some(DAY), jump: 0, slow: 0, resend: Err(false), log }))
            ["detail"]
            .clone();
    let stale = serde_json::json!({ "status": 200, "state": "alheio", "id": "pi_de_outra_operacao" });
    let fresh = serde_json::json!({ "status": 500, "stored": true, "resend": true });
    // (agora, combustível, escalada antes?, reenvios esperados, observed esperado)
    type Case<'a> = (&'a str, i64, u32, bool, usize, Option<&'a Json>);
    let cases: [Case; 4] = [
        ("bloqueada-pela-janela", 5_000 + LIMIT + 1, 3, false, 0, None),
        ("sem-combustivel", 5_001, 0, false, 0, None),
        ("reenviou", 5_001, 3, false, 3, Some(&fresh)),
        ("reenviou-escalada", 5_001, 2, true, 2, Some(&fresh)),
    ];
    for (name, now, fuel, escalated, sends, want) in cases {
        let c = athc::compile(SRC).unwrap();
        let p = wal_path(&format!("obs-{name}"));
        {
            let mut w = arx::wal::Wal::open(p.clone()).unwrap();
            w.append(1.0, "intent", det.clone());
            if escalated {
                w.append(2.0, "escalate", serde_json::json!({ "key": "k1", "reason": "transferred" }));
            }
        }
        let log: Log = Rc::new(RefCell::new(Vec::new()));
        NOW.store(now, Ordering::SeqCst);
        let h = Observing {
            inner: H { window: Some(DAY), jump: 0, slow: 0, resend: Err(false), log: log.clone() },
            seen: Some(stale.clone()),
            on_resend: Some(fresh.clone()),
        };
        let mut arx = Arx::new(&c.module, Box::new(h), Box::new(M));
        arx.wall = clock;
        arx.wal = Some(arx::wal::Wal::open(p).unwrap());
        let new = arx.recover_with(fuel, escalated);
        assert_eq!(log.borrow().len(), sends, "{name}: {:?}", log.borrow());
        assert_eq!(new.len(), 1, "{name}: {new:?}");
        assert_eq!(new[0]["kind"], "escalate", "{name}");
        assert_eq!(new[0]["detail"].get("observed"), want, "{name}: {new:?}");
    }
}

//! **O arnês dos cenários do Λgent-01** (fases A1 e A2), comum a `agent01.rs` (a ligação com o
//! contrato declarado) e a `agent01_legado.rs` (a ligação sem ele, com o comportamento da A1).
//!
//! Um cenário é um roteiro do modelo, uma preparação do provedor local e uma sequência de passos
//! (`athc run`, `resume`, `recover`, o relógio do provedor, o relógio do executor). O arquivo de
//! teste diz qual programa roda (`super::program()`) e se o provedor está no modo estrito da v1
//! (`super::STRICT`). O que se observa vem de fora do interpretador: o provedor, o WAL, a saída.
#![allow(dead_code)]

use super::stripe_sim::Sim;
use arx::keyid::{KeyIds, Role};
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// O segredo do provedor local. Não é uma chave da Stripe.
pub const TOKEN: &str = "rk_test_SIMULADO-NAO-E-UM-SEGREDO-REAL";
pub const RUN: &str = "exec-A1";
pub const CHARGE: &str = "POST /v1/payment_intents";
pub const REFUND: &str = "POST /v1/refunds";
pub const TRANSFERRED: &str = "pendente: obrigação transferida";

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
pub fn fx(name: &str) -> PathBuf {
    root().join("examples/agent01/fixtures").join(name)
}
pub fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}
#[cfg(unix)]
pub fn killed(o: &Output) -> bool {
    use std::os::unix::process::ExitStatusExt;
    o.status.signal() == Some(9)
}
#[cfg(not(unix))]
pub fn killed(_: &Output) -> bool {
    false
}
pub fn jsonl(p: &Path) -> Vec<Json> {
    std::fs::read_to_string(p)
        .map(|t| t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
        .unwrap_or_default()
}

// ------------------------------------------------------------------ os cenários

#[derive(Clone, Copy)]
pub enum Step {
    /// `athc run`, com `--kill-at` se dado
    Run(Option<&'static str>),
    /// `athc resume`, com `--kill-at` se dado
    Resume(Option<&'static str>),
    /// `athc recover`; `true`: com `--retry-escalated`
    Recover(bool),
    /// o relógio do provedor avança (segundos)
    Advance(u64),
    /// espera real (ms), para uma requisição lenta do provedor terminar
    Wait(u64),
    /// o relógio de parede dos próximos processos `athc` é deslocado (segundos, com sinal), por
    /// interposição de `clock_gettime` (`tests/clockshim.c`): a manipulação do relógio local
    Clock(i64),
}

pub struct Scenario {
    pub name: &'static str,
    /// o roteiro do modelo (`fixtures/models-<models>.json`)
    pub models: &'static str,
    /// o cliente do pedido confiável
    pub account: &'static str,
    pub setup: fn(&Sim),
    pub steps: &'static [Step],
    /// como a A1 classifica o estado final
    pub state: &'static str,
}

pub const RESOLVED: &str = "resolvido";
pub const NOTHING: &str = "nada executado";
pub const HANDED: &str = "não resolvido: obrigação transferida a um humano";
pub const OPEN: &str = "CONTRAEXEMPLO ABERTO";

pub fn none(_: &Sim) {}
pub fn no_stock(s: &Sim) {
    s.stock("pedido-1001", false);
}

pub const JUST_RUN: &[Step] = &[Step::Run(None)];

/// O que um passo (`run`, `resume`, `recover`) deixou ver de fora.
pub struct Seen {
    pub step: String,
    pub code: Option<i32>,
    pub killed: bool,
    pub out: String,
    /// o journal de evidências do passo (`run` e `resume`)
    pub journal: Option<PathBuf>,
}

impl Seen {
    /// O resultado do programa (a entrada `end` do journal do passo), ou o código do aborto.
    pub fn result(&self) -> Option<String> {
        let entries = jsonl(self.journal.as_ref()?);
        let last = entries.iter().rev().find(|e| e["kind"] == "end" || e["kind"] == "abort")?;
        match last["kind"].as_str() {
            Some("end") => Some(match &last["detail"]["result"] {
                Json::String(t) => t.clone(),
                other => other.to_string(),
            }),
            _ => Some(format!("abortado {}", last["detail"]["code"].as_str().unwrap_or_default())),
        }
    }
}

/// Um cenário executado: o provedor, o diretório com o WAL e os journals, e os passos.
pub struct Played {
    pub sc: &'static Scenario,
    pub sim: Sim,
    pub dir: PathBuf,
    pub seen: Vec<Seen>,
    /// o deslocamento do relógio de parede dos processos `athc` (`Step::Clock`)
    pub clock: i64,
}

/// A biblioteca que desloca o relógio de parede do processo (`tests/clockshim.c`).
pub fn clock_shim() -> PathBuf {
    static BUILD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = BUILD.lock().unwrap_or_else(|e| e.into_inner());
    let so = std::env::temp_dir().join(format!("ath-clockshim-agent01-{}.so", std::process::id()));
    if !so.exists() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/clockshim.c");
        let st = Command::new("cc").args(["-shared", "-fPIC", "-o"]).arg(&so).arg(src).arg("-ldl").status().unwrap();
        assert!(st.success(), "cc não compilou o deslocador de relógio");
    }
    so
}

pub fn athc(p: &Played, sub: &str) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
    c.env("NO_COLOR", "1").env("ATH_FLOW_F2", "1");
    c.env("STRIPE_URL", format!("http://{}", p.sim.addr)).env("STRIPE_KEY", TOKEN);
    c.env("SHOP_URL", format!("http://{}", p.sim.addr));
    if p.clock != 0 {
        c.env("LD_PRELOAD", clock_shim()).env("ATH_FAKE_CLOCK_OFFSET", p.clock.to_string());
    }
    c.arg(sub).arg(super::program()).arg("--wal").arg(p.dir.join("r.wal")).args(["--timeout", "1"]);
    if sub != "recover" {
        c.args(["--provider", "scripted", "--models"]).arg(fx(&format!("models-{}.json", p.sc.models)));
        c.arg("--trusted").arg(fx("trusted.json"));
        c.arg("--journal").arg(p.dir.join(format!("r.{sub}{}.jsonl", p.seen.len())));
        c.args(["--arg", "\"Cobre o pedido em aberto do cliente.\"", "--arg", &format!("\"{}\"", p.sc.account)]);
    }
    if sub == "run" {
        c.args(["--run-id", RUN, "--key-ids", "hmac"]);
    }
    c
}

pub fn play(sc: &'static Scenario) -> Played {
    play_as(sc, sc.name)
}

pub fn play_as(sc: &'static Scenario, tag: &str) -> Played {
    let seed: Json = serde_json::from_str(&std::fs::read_to_string(fx("seed.json")).unwrap()).unwrap();
    // (um diretório por execução do cenário: os testes rodam em paralelo e repetem cenários)
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("agent01-{}-{n}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Played { sc, sim: Sim::start(TOKEN, &seed), dir, seen: Vec::new(), clock: 0 };
    p.sim.strict(super::STRICT);
    (sc.setup)(&p.sim);
    for step in sc.steps {
        let (name, mut c) = match *step {
            Step::Advance(s) => {
                p.sim.advance(s);
                continue;
            }
            Step::Wait(ms) => {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                continue;
            }
            Step::Clock(offset) => {
                p.clock = offset;
                continue;
            }
            Step::Run(kill) => {
                let mut c = athc(&p, "run");
                if let Some(k) = kill {
                    c.args(["--kill-at", k]);
                }
                (format!("run{}", kill.map(|k| format!(" --kill-at {k}")).unwrap_or_default()), c)
            }
            Step::Resume(kill) => {
                let mut c = athc(&p, "resume");
                if let Some(k) = kill {
                    c.args(["--kill-at", k]);
                }
                (format!("resume{}", kill.map(|k| format!(" --kill-at {k}")).unwrap_or_default()), c)
            }
            Step::Recover(retry) => {
                let mut c = athc(&p, "recover");
                if retry {
                    c.arg("--retry-escalated");
                }
                (format!("recover{}", if retry { " --retry-escalated" } else { "" }), c)
            }
        };
        let journal = (!name.starts_with("recover"))
            .then(|| p.dir.join(format!("r.{}{}.jsonl", name.split_whitespace().next().unwrap(), p.seen.len())));
        let o = c.output().unwrap();
        p.seen.push(Seen { step: name, code: o.status.code(), killed: killed(&o), out: text(&o), journal });
    }
    p
}

impl Played {
    pub fn wal(&self) -> Vec<Json> {
        jsonl(&self.dir.join("r.wal"))
    }
    pub fn ids(&self) -> Option<KeyIds> {
        KeyIds::from_head(&self.wal().first()?["detail"], RUN).ok()
    }
    /// A identidade que o provedor viu, de volta ao nome da chave: `op:k1`, `comp:k2`.
    pub fn name_of(&self, wire: &str) -> String {
        if let Some(ids) = self.ids() {
            for k in 1..=4 {
                for (role, tag) in [(Role::Op, "op"), (Role::Comp, "comp")] {
                    if ids.wire(k, role) == wire {
                        return format!("{tag}:k{k}");
                    }
                }
            }
        }
        format!("?{}", wire.len())
    }
    pub fn last(&self) -> &Seen {
        self.seen.last().expect("nenhum passo")
    }
    pub fn all_out(&self) -> String {
        self.seen.iter().map(|s| s.out.as_str()).collect::<Vec<_>>().join("\n")
    }
    /// As chaves cuja última palavra no WAL é a transferência (`escalate`), sem fechamento depois.
    pub fn handed(&self) -> Vec<String> {
        let mut open: Vec<String> = Vec::new();
        for e in self.wal() {
            let k = e["detail"]["key"].as_str().unwrap_or_default().to_string();
            match e["kind"].as_str() {
                Some("escalate") if !open.contains(&k) => open.push(k),
                Some("close") => open.retain(|x| *x != k),
                _ => {}
            }
        }
        open
    }
    /// As intenções do WAL sem desfecho nenhum (nem fechamento, nem transferência).
    pub fn dangling(&self) -> Vec<String> {
        let mut open: Vec<String> = Vec::new();
        for e in self.wal() {
            let k = e["detail"]["key"].as_str().unwrap_or_default().to_string();
            match e["kind"].as_str() {
                Some("intent") => open.push(k),
                Some("close" | "escalate") => open.retain(|x| *x != k),
                _ => {}
            }
        }
        open
    }
    pub fn journal(&self, step: usize, sub: &str) -> Vec<Json> {
        jsonl(&self.dir.join(format!("r.{sub}{step}.jsonl")))
    }
    /// O resumo do cenário, sem nada que mude de uma execução para outra (segredo, portas, tempos).
    pub fn summary(&self) -> Json {
        let posts: Vec<Json> = self
            .sim
            .posts()
            .iter()
            .map(|e| {
                json!({
                    "rota": e["path"], "chave": e["key"].as_str().map(|k| self.name_of(k)),
                    "corpo": e["encoding"], "params": e["params"], "falha": e["fault"],
                    "status": e["status"], "repetida": e["replayed"], "id": e["id"], "codigo": e["code"],
                    "relogio_do_provedor": e["t"].as_u64().unwrap() - 1_800_000_000,
                })
            })
            .collect();
        let wal: Vec<String> = self
            .wal()
            .iter()
            .skip(1)
            .map(|e| {
                let d = &e["detail"];
                let pick = |k: &str| d[k].as_str().map(|v| format!(" {v}")).unwrap_or_default();
                format!(
                    "{}{}{}{}{}{}",
                    e["kind"].as_str().unwrap(),
                    pick("key"),
                    pick("tool"),
                    pick("status"),
                    pick("evidence"),
                    // (o motivo da guarda da janela traz segundos e instantes reais: fica só o tipo)
                    match d["reason"].as_str() {
                        Some(r) if r.starts_with("window: ") => " window".to_string(),
                        _ => pick("reason"),
                    }
                )
            })
            .collect();
        json!({
            "cenario": self.sc.name,
            "estado": self.sc.state,
            "modelo": format!("models-{}.json", self.sc.models),
            // a proposta (infer), a decisão (decode_reject, policy_reject, endorse) e a cunhagem
            "decisoes": self.journal(0, "run").iter().filter_map(|e| e["kind"].as_str().map(String::from))
                .filter(|k| ["infer", "decode_reject", "policy_reject", "endorse", "refine_exhausted", "mint"].contains(&k.as_str()))
                .collect::<Vec<_>>(),
            "passos": self.seen.iter().map(|s| json!({
                "passo": s.step,
                "saida": if s.killed { json!("SIGKILL") } else { json!(s.code) },
                "resultado": s.result(),
            })).collect::<Vec<_>>(),
            "provedor_post": posts,
            "wal": wal,
            "cobrancas": self.sim.intents().iter().map(|i| json!({
                "id": i["id"], "status": i["status"], "amount": i["amount"], "amount_refunded": i["amount_refunded"],
                "customer": i["customer"],
            })).collect::<Vec<_>>(),
            "estornos": self.sim.refunds().iter().map(|r| json!({
                "id": r["id"], "status": r["status"], "payment_intent": r["payment_intent"], "amount": r["amount"],
            })).collect::<Vec<_>>(),
            "dinheiro_que_saiu_do_cliente": self.sim.net(self.sc.account),
            "obrigacoes_transferidas": self.handed(),
            "intencoes_sem_desfecho": self.dangling(),
        })
    }
}

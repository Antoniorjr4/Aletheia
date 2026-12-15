//! ARX — runtime de Aletheia Core 0.
//!
//! Interpreta programas já aceitos por `athc check`. Garantias impostas aqui,
//! independentemente do compilador (defesa em profundidade):
//! - toda chamada de ferramenta confere a capacidade em tempo de execução;
//! - orçamento por reserva: nenhuma chamada começa se o pior custo sob o
//!   contrato Δ não couber no saldo; depois, liquida-se o custo real;
//! - latência observada acima da declarada é `ContractBreach`;
//! - todo efeito e toda amostra vão para um journal encadeado por hash.

pub mod anchor;
pub mod bind;
pub mod cassette;
pub mod cee;
pub mod gate;
pub mod grant;
pub mod host;
pub mod journal;
pub mod keyid;
pub mod lifecycle;
pub mod lock;
pub mod mcp;
pub mod model;
pub mod quota;
pub mod receipt;
pub mod remote;
pub mod resume;
pub mod sandbox;

/// O escopo, na âncora, da `slot`-ésima fita de uma execução (`id` = programa e execução).
fn tape_scope(id: &str, slot: u32) -> String {
    blake3::hash(format!("aletheia/v1/tape\n{id}\n{slot}").as_bytes()).to_hex().to_string()
}

/// O `nonce` de um passo de uma execução durável: 128 bits do gerador do sistema, em hexadecimal.
/// Liga o journal do passo à marca do passo na fita; não é segredo nem assinatura.
pub fn step_nonce() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b)
        .map_err(|e| format!("o gerador de aleatoriedade do sistema falhou ({e}); nada foi executado"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// O selo de uma fita na âncora: (escopo, marca, registros selados).
pub type TapeSeal = (u32, anchor::Mark, u64);

/// **A conferência da fita contra a âncora** (`L0008`). Devolve quantas fitas desta execução
/// (programa, execução) a âncora já marcou e, para uma retomada (`resuming`), o escopo cuja
/// marca se compromete com um prefixo de `entries`: `(escopo, marca, registros selados)`. Se
/// há marcas e nenhuma passa por esta fita, ela foi reescrita, truncada, apagada ou trocada.
/// É chamada **antes de qualquer envio**: `athc resume` a faz antes da fase de recuperação.
pub fn tape_verify(
    a: &mut dyn anchor::Anchor,
    program: &str,
    run: &str,
    entries: &[serde_json::Value],
    resuming: bool,
) -> Result<(u32, Option<TapeSeal>), String> {
    let id = format!("{program}\n{run}");
    let mut marks = Vec::new();
    loop {
        let m = a
            .read(&tape_scope(&id, marks.len() as u32))
            .map_err(|e| format!("L0005: a âncora da fita não respondeu: {e:?}; nada foi executado"))?;
        if m.seq == 0 {
            break;
        }
        marks.push(m);
    }
    if !resuming || marks.is_empty() {
        return Ok((marks.len() as u32, None));
    }
    let found = marks.iter().enumerate().find_map(|(slot, m)| {
        entries.iter().enumerate().find_map(|(i, e)| {
            let n = i as u64 + 1;
            (tape_commit(n, e["hash"].as_str().unwrap_or_default()) == m.head).then_some((slot as u32, m.clone(), n))
        })
    });
    match found {
        Some(f) => Ok((marks.len() as u32, Some(f))),
        None => Err(format!(
            "L0008: a fita não passa por nenhuma marca da âncora ({} fita(s) marcada(s) nesta execução): foi reescrita, truncada ou trocada; nada foi executado",
            marks.len()
        )),
    }
}

/// Um valor de tipo `Unit` lido da fita é `Unit`, diga a fita o que disser.
fn as_unit(ty: &TypeExpr, v: Value) -> Value {
    if ty.unlabeled().base_name() == "Unit" {
        Value::Unit
    } else {
        v
    }
}

/// O compromisso da âncora com a fita: o comprimento e o hash do último registro.
fn tape_commit(len: u64, head: &str) -> String {
    blake3::hash(format!("aletheia/v1/tape-mark\n{len}\n{head}").as_bytes()).to_hex().to_string()
}
pub mod sign;
pub mod value;
pub mod wal;

use ath_grammar::Shape;
use ath_syntax::ast::*;
use ath_syntax::{est_tokens, parse_expr_str};
use host::{Host, HostError, Status, TrustedSnapshot};
use journal::Journal;
use model::{Completion, ModelProvider, Request};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
pub use value::{Draft, Value};

#[derive(Clone, Debug)]
pub struct RtError {
    pub code: String,
    pub msg: String,
}

/// O relógio de parede do executor, em segundos Unix (Λgent-01, A2). Um relógio anterior a 1970
/// não é um relógio: `None`.
fn wall_clock() -> Option<u64> {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
}

fn rt(code: &str, msg: impl Into<String>) -> RtError {
    RtError { code: code.to_string(), msg: msg.into() }
}

enum Unwind {
    Ret(Value),
    Err(RtError),
    /// O tratador de `TimeoutUnknown` reconciliou a operação: a chamada original devolve este valor.
    Resume(Value),
    /// O tratador encerrou o evento com este valor (a obrigação foi transferida).
    Abort(Value),
}

/// Efeito compensável executado dentro de um `atomic` (inclusive os que terminaram em resultado desconhecido).
struct SagaOp<'m> {
    tool: &'m ToolDecl,
    args: Vec<Value>,
    /// A reserva do compensador (US$, s): separada do saldo quando o efeito entrou no quadro e
    /// liberada quando a saga fecha, quando a compensação é liquidada ou quando a reconciliação
    /// refuta a operação (`R0611`).
    held: (f64, f64),
}

impl SagaOp<'_> {
    fn key(&self) -> Option<u64> {
        self.args.iter().find_map(|v| if let Value::Key(k) = v { Some(*k) } else { None })
    }
}

/// Recuo entre tentativas de reconciliação, em segundos.
const RECONCILE_BACKOFF: f64 = 2.0;
/// Intervalo entre sondagens de um `await`, em segundos.
const AWAIT_POLL: f64 = 5.0;

impl From<RtError> for Unwind {
    fn from(e: RtError) -> Self {
        Unwind::Err(e)
    }
}

type R<T> = Result<T, Unwind>;

#[derive(Clone, Debug, Default)]
pub struct Meter {
    pub lim_tok: Option<u64>,
    pub lim_usd: Option<f64>,
    pub lim_wall: Option<f64>,
    pub tok: u64,
    pub usd: f64,
    pub wall: f64,
    /// A reserva de compensação (Rev13, M-IV): o pior custo declarado dos compensadores das
    /// operações em sagas abertas. Não é gasto, mas não está disponível: toda reserva nova
    /// confere `gasto + reserva + custo ≤ limite`, e a recuperação de uma falha encontra o que
    /// precisa já separado.
    pub held_usd: f64,
    pub held_wall: f64,
}

impl Meter {
    /// Reserva antes, liquida depois: se o pior custo não cabe no saldo (o limite menos o gasto
    /// e menos a reserva de compensação), a chamada não começa.
    pub fn reserve(&self, tok: u64, usd: f64, wall: f64, what: &str) -> Result<(), RtError> {
        let over = |name: &str, need: String, left: String| {
            rt("R0801", format!("BudgetExhausted: reserva de {need} para `{what}` excede o saldo de {name} ({left})"))
        };
        if let Some(l) = self.lim_tok {
            if self.tok + tok > l {
                return Err(over("tokens", format!("{tok} tok"), format!("{} tok", l - self.tok)));
            }
        }
        if let Some(l) = self.lim_usd {
            if self.usd + self.held_usd + usd > l + 1e-12 {
                return Err(over(
                    "dólares",
                    format!("US$ {usd:.4}"),
                    format!("US$ {:.4}", l - self.usd - self.held_usd),
                ));
            }
        }
        if let Some(l) = self.lim_wall {
            if self.wall + self.held_wall + wall > l + 1e-9 {
                return Err(over("tempo", format!("{wall:.1} s"), format!("{:.1} s", l - self.wall - self.held_wall)));
            }
        }
        Ok(())
    }

    /// Separa a reserva de um compensador.
    pub fn hold(&mut self, usd: f64, wall: f64) {
        self.held_usd += usd;
        self.held_wall += wall;
    }

    /// Libera a reserva de um compensador.
    pub fn release(&mut self, usd: f64, wall: f64) {
        self.held_usd = (self.held_usd - usd).max(0.0);
        self.held_wall = (self.held_wall - wall).max(0.0);
    }

    pub fn settle(&mut self, tok: u64, usd: f64, wall: f64) {
        self.tok += tok;
        self.usd += usd;
        self.wall += wall;
    }
}

/// Linha de trilha para a saída do `athc run`.
#[derive(Clone, Debug)]
pub struct Event {
    pub t: f64,
    pub dt: f64,
    pub what: String,
    pub detail: String,
    pub note: Option<String>,
    pub verdict: Option<(bool, String)>,
}

/// Uma autoridade declarada pelo módulo (`authority nome { … }`).
#[derive(Clone, Debug)]
pub struct Authority {
    pub name: String,
    /// identidade: a chave pública (`None`: a chave declarada não é um ponto da curva)
    pub key: Option<[u8; 32]>,
    /// contexto: as operações que ela pode conceder
    pub ops: Option<Vec<String>>,
    /// validade: a duração máxima, em segundos, do que ela assina
    pub max_age: Option<u64>,
    /// o consumo das concessões dela exige âncora
    pub anchored: bool,
    /// declara vínculos: só vale assinatura com carimbo (programa, execução, prazo)
    pub bound: bool,
    /// a chave como declarada (`ed25519:…`)
    pub key_text: String,
    /// garantia temporal (RC4): forma tipada com escopo, prazo, registro ancorado e testemunhas
    pub temporal: bool,
    /// a testemunha de tempo (chave, tolerância) e a de desfechos (chave)
    pub clock: Option<(String, u64)>,
    pub outcomes: Option<String>,
}

pub struct Arx<'m> {
    m: &'m Module,
    /// Hash do Codex de cada modelo: a identidade do contrato Δ registrada no journal.
    pub contracts: HashMap<String, String>,
    tools: HashMap<&'m str, &'m ToolDecl>,
    models: HashMap<&'m str, &'m ModelDecl>,
    policies: HashMap<&'m str, &'m PolicyDecl>,
    variants: HashMap<&'m str, (&'m TypeDecl, &'m Variant)>,
    pub host: Box<dyn Host + 'm>,
    /// Uma única fotografia confiável para prompt, política e autorização.
    snapshot: TrustedSnapshot,
    /// A fotografia entra no journal na primeira leitura de `s.…`.
    snapshot_logged: bool,
    pub provider: Box<dyn ModelProvider + 'm>,
    pub meter: Meter,
    pub journal: Journal,
    pub clock: f64,
    /// O mesmo relógio em µs inteiros: cada avanço é arredondado uma vez, na fronteira (host,
    /// provedor, espera). O `await` conta o prazo por ele, e não por diferenças do `clock` em `f64`,
    /// cujo arredondamento depende do valor do relógio (Ciclo 2, E4, revisões A1 e A1').
    pub ticks_us: i64,
    pub events: Vec<Event>,
    scopes: Vec<Vec<(String, Value)>>,
    next_key: u64,
    /// **RC5**: a retomada (`resume.rs`). Com ela, as entradas gravadas vêm do WAL.
    pub resume: Option<resume::Resume>,
    /// a divergência que envenenou a retomada (`R0650`): nada sai depois dela
    pub diverged: Option<String>,
    /// na retomada, a recuperação fecha as intenções e deixa as sagas para a re-execução
    pub skip_sagas: bool,
    /// Λgent-01, A2: o relógio de parede do executor, em segundos Unix (`None`: indisponível).
    /// Só é lido para ferramentas cujo contrato declara a janela de retenção da chave.
    pub wall: fn() -> Option<u64>,
    /// o instante anterior ao primeiro envio de cada operação com janela declarada, por chave
    sent_at: std::collections::BTreeMap<String, u64>,
    /// v1.0-RC8: o que o último `refine` com `keeping` deixou de fora (para `as nome`)
    last_dropped: Option<Vec<Value>>,
    /// **E7.1-R.** As políticas em avaliação, da mais externa à mais interna. Reentrar numa delas é
    /// recursão (`R0111`); passar de `POLICY_DEPTH_MAX` é cadeia funda demais (`R0112`).
    policy_stack: Vec<&'m str>,
    /// Sprint 1: as avaliações de política da decisão em curso (`R0113`)
    policy_calls: u64,
    /// o módulo declara `bind`, e o host desta execução é a ligação (`bind::BoundHost`)
    pub binds: bool,
    pub bound: bool,
    /// a fita das entradas (`<wal>.tape`): `input`, `ret`, `value`. O WAL fica como na RC4.
    pub tape: Option<wal::Wal>,
    /// A3 do Λgent-01: a identidade deste passo de uma execução durável (`run`, `n`, `nonce`),
    /// gravada no `start` do journal; o mesmo `nonce` está na marca do passo na fita (`origin`
    /// no passo 0, `resume` nos seguintes). Sem WAL, `None`, e o journal é o de antes.
    pub step: Option<serde_json::Value>,
    tape_anchor: Option<Box<dyn anchor::Anchor>>,
    tape_id: String,
    tape_slot: u32,
    tape_mark: anchor::Mark,
    tape_sealed: u64,
    /// as concessões que as operações já decididas desta execução consumiram: na re-execução
    /// a conferência antecipada (`refine`) as vê livres, e a fronteira não as consome de novo
    pub replay_grants: BTreeSet<String>,
    mint_seq: u64,
    tool_seq: u64,
    infer_seq: u64,
    committing: bool,
    agent: Option<&'m AgentDecl>,
    sagas: Vec<Vec<SagaOp<'m>>>,
    /// A identidade de cada saga aberta, no WAL (paralela a `sagas`).
    saga_ids: Vec<u64>,
    next_saga: u64,
    /// O write-ahead log das operações com chave e das sagas (M-III), se ativado.
    pub wal: Option<wal::Wal>,
    /// As obrigações `requires` levantadas para os `refine` e o destino de cada sítio (M-I).
    obligations: ath_syntax::obligations::Obligations,
    /// O sítio da chamada em curso (para saber se a obrigação dela está descarregada).
    call_site: Option<ath_syntax::Span>,
    /// As linhas das relações confiáveis que autorizaram o contrato em curso (`s.binds`).
    auth: Vec<serde_json::Value>,
    /// As concessões desta execução (`s.authorizes`) e a identidade da execução.
    pub grants: grant::GrantStore,
    pub run_id: String,
    /// A derivação das identidades externas das chaves (`keyid`). `None`: a legada,
    /// `{run_id}:k{n}`, como em toda execução anterior ao endurecimento.
    key_ids: Option<keyid::KeyIds>,
    /// As concessões reivindicadas pela avaliação em curso (ainda não consumidas).
    claim: Vec<usize>,
    /// O contrato em curso consultou uma concessão: a sua recusa é linear, não defeito da análise.
    linear: bool,
    grants_logged: bool,
    /// O registro de consumo, lido sob a trava, para a recuperação decidir sobre as intenções
    /// que citam concessões (`athc recover`).
    /// As autoridades que o módulo declara (`authority`): nome e chave pública. Não vazio: toda
    /// fonte de autoridade exige a assinatura de uma delas.
    pub authorities: Vec<Authority>,
    /// A assinatura dos argumentos do evento: os argumentos como escritos e a assinatura.
    pub args_attestation: Option<(Vec<String>, String)>,
    /// A fotografia confiável foi conferida (ou não há autoridade declarada).
    trusted_ok: bool,
    /// Concessão → a autoridade que a assinou (conferido no primeiro `s.authorizes`).
    grant_auth: Vec<Option<String>>,
    /// A identidade canônica do programa: a raiz do Codex. Entra em cada consumo, no escopo da
    /// âncora e no que a autoridade assina (v1.0-RC3).
    pub program: String,
    /// O instante (segundos Unix) contra o qual a validade das fontes assinadas é conferida.
    pub now_unix: u64,
    /// Sprint 1 (`--profile prod`): a entrada de cada inferência é reservada pelos **bytes** do
    /// prompt (teto de tokens), e passar da estimativa do contrato é sempre quebra (`R0705`)
    pub strict_input: bool,
    /// Sprint 1 (`--quotas`): o registro durável das chamadas com cota; sem ele, a contagem é a
    /// desta execução (`quota_log`: ferramenta e instante do relógio da execução)
    pub quotas: Option<quota::QuotaLedger>,
    pub quota_log: Vec<(String, u64)>,
    /// chave da operação → o hash da linha do consumo que a pagou (o `close` do WAL o cita)
    spend_of: std::collections::BTreeMap<String, String>,
    /// O protocolo do ciclo de vida (RC4): registro unificado ancorado e tempo autenticado.
    pub lc: Option<lifecycle::Lc>,
    /// as chaves que a recuperação ancorada já decidiu (a recuperação local não as toca)
    pub lc_handled: BTreeSet<String>,
    /// o módulo declara autoridade temporal
    pub temporal: bool,
    pub spent_view: Option<std::collections::BTreeMap<String, grant::Owner>>,
    /// Compensação, recuperação e reconciliação são obrigações: não pedem reserva de orçamento.
    obligation: bool,
}

fn type_name(t: &TypeExpr) -> String {
    t.base_name().to_string()
}

fn cap_set(t: &TypeExpr) -> BTreeSet<String> {
    match t.unlabeled() {
        TypeExpr::Cap(effs, _) => effs.iter().map(|e| e.name.clone()).collect(),
        _ => BTreeSet::new(),
    }
}

/// Valor de um documento já validado contra a forma.
pub fn from_json(shape: &Shape, j: &serde_json::Value) -> Value {
    match shape {
        Shape::List { elem, .. } => {
            Value::List(j.as_array().map(|a| a.iter().map(|x| from_json(elem, x)).collect()).unwrap_or_default())
        }
        Shape::Int { .. } => Value::Int(j.as_i64().unwrap_or_default()),
        Shape::Bool => Value::Bool(j.as_bool().unwrap_or_default()),
        Shape::Text { .. } => Value::Text(j.as_str().unwrap_or_default().to_string()),
        Shape::Adt { name, variants } => {
            let kind = j["kind"].as_str().unwrap_or_default();
            let fields = variants
                .iter()
                .find(|v| v.name == kind)
                .map(|v| v.fields.iter().map(|(f, fs)| (f.clone(), from_json(fs, &j[f.as_str()]))).collect())
                .unwrap_or_default();
            Value::Adt { ty: name.clone(), variant: kind.to_string(), fields }
        }
    }
}

/// O valor pertence à forma, inclusive aos refinamentos?
pub fn fits(shape: &Shape, v: &Value) -> bool {
    match (shape, v) {
        (Shape::Int { min, max }, Value::Int(n)) => min.is_none_or(|m| *n >= m) && max.is_none_or(|m| *n <= m),
        (Shape::Bool, Value::Bool(_)) => true,
        (Shape::List { elem, min, max }, Value::List(items)) => {
            (*min as usize..=*max as usize).contains(&items.len()) && items.iter().all(|x| fits(elem, x))
        }
        (Shape::Text { max_chars }, Value::Text(s)) => max_chars.is_none_or(|m| s.chars().count() as u32 <= m),
        (Shape::Adt { variants, .. }, Value::Adt { variant, fields, .. }) => {
            variants.iter().find(|x| &x.name == variant).is_some_and(|x| {
                x.fields.len() == fields.len()
                    && x.fields.iter().all(|(f, fs)| fields.iter().any(|(g, gv)| g == f && fits(fs, gv)))
            })
        }
        _ => false,
    }
}

/// Rótulo `Trusted` de um campo do prompt que vem da fotografia do host.
pub use ath_syntax::prompt::TRUSTED_HEADER;

impl<'m> Arx<'m> {
    /// Registra a fotografia confiável no journal, uma vez, na primeira leitura de `s.…`.
    fn log_snapshot(&mut self) {
        if self.snapshot_logged {
            return;
        }
        self.snapshot_logged = true;
        let mut detail = json!({
            "managed": self.snapshot.managed,
            "replicas": self.snapshot.replicas,
            "cpu_pct": self.snapshot.cpu_pct,
        });
        if !self.snapshot.inventories.is_empty() {
            detail["inventories"] = json!(self.snapshot.inventories);
        }
        self.journal.push(self.clock, "snapshot", detail);
    }

    /// **O contrato `requires` de uma ferramenta, fora de uma execução** (gateway, `arx::gate`).
    /// Os argumentos são os da chamada, na ordem dos parâmetros que o chamador envia (os `Cap[…]`
    /// ficam de fora), e a avaliação é a mesma da fronteira do efeito: o mesmo `eval`, sobre a
    /// mesma fotografia confiável do host. `Ok(None)`: a ferramenta não declara contrato. Uma
    /// consulta a concessões (`s.authorizes`) não encontra nenhuma aqui e devolve falso.
    pub fn requires_holds(&mut self, tool: &str, args: &[(String, Value)]) -> Result<Option<bool>, RtError> {
        let Some(t) = self.tools.get(tool).copied() else {
            return Err(rt("R0108", format!("ferramenta `{tool}` não declarada")));
        };
        let Some(req) = &t.requires else {
            return Ok(None);
        };
        let saved = std::mem::take(&mut self.scopes);
        self.scopes = vec![args.to_vec()];
        self.auth.clear();
        self.claim.clear();
        self.linear = false;
        let r = self.eval(req);
        self.scopes = saved;
        self.claim.clear();
        match r {
            Ok(Value::Bool(b)) => Ok(Some(b)),
            Ok(_) => Err(rt("R0109", "contrato não devolveu Bool")),
            Err(Unwind::Err(e)) => Err(e),
            Err(_) => Err(rt("R0109", "contrato não devolveu Bool")),
        }
    }

    pub fn new(m: &'m Module, host: Box<dyn Host + 'm>, provider: Box<dyn ModelProvider + 'm>) -> Self {
        let snapshot = host.trusted_snapshot();
        let mut a = Arx {
            m,
            contracts: HashMap::new(),
            tools: HashMap::new(),
            models: HashMap::new(),
            policies: HashMap::new(),
            variants: HashMap::new(),
            host,
            snapshot,
            snapshot_logged: false,
            provider,
            meter: Meter::default(),
            journal: Journal::default(),
            clock: 0.0,
            ticks_us: 0,
            events: Vec::new(),
            scopes: Vec::new(),
            next_key: 1,
            resume: None,
            diverged: None,
            skip_sagas: false,
            wall: wall_clock,
            sent_at: Default::default(),
            last_dropped: None,
            policy_stack: Vec::new(),
            policy_calls: 0,
            binds: false,
            bound: false,
            tape: None,
            step: None,
            tape_anchor: None,
            tape_id: String::new(),
            tape_slot: 0,
            tape_mark: anchor::Mark::zero(),
            tape_sealed: 0,
            replay_grants: BTreeSet::new(),
            mint_seq: 0,
            tool_seq: 0,
            infer_seq: 0,
            committing: false,
            agent: None,
            sagas: Vec::new(),
            saga_ids: Vec::new(),
            next_saga: 1,
            wal: None,
            obligations: ath_syntax::obligations::analyze(m),
            call_site: None,
            auth: Vec::new(),
            grants: grant::GrantStore::default(),
            run_id: String::new(),
            key_ids: None,
            claim: Vec::new(),
            linear: false,
            grants_logged: false,
            program: ath_codex::address(m).map(|c| c.root).unwrap_or_default(),
            now_unix: 0,
            strict_input: false,
            quotas: None,
            quota_log: Vec::new(),
            spend_of: Default::default(),
            lc: None,
            lc_handled: BTreeSet::new(),
            temporal: false,
            spent_view: None,
            authorities: Vec::new(),
            args_attestation: None,
            trusted_ok: false,
            grant_auth: Vec::new(),
            obligation: false,
        };
        for item in &m.items {
            match item {
                Item::Tool(t) => {
                    a.tools.insert(&t.name.name, t);
                }
                Item::Model(d) => {
                    a.models.insert(&d.name.name, d);
                }
                // uma chave que não é um ponto da curva não verifica nada: a autoridade continua
                // declarada (tudo exige assinatura) e nenhuma assinatura confere
                Item::Authority(d) => {
                    let witness = |r: &Option<Ident>| {
                        let r = r.as_ref()?;
                        m.items.iter().find_map(|i| match i {
                            Item::Witness(w) if w.name.name == r.name => Some(w),
                            _ => None,
                        })
                    };
                    let temporal = d.guarantee() == Guarantee::Temporal;
                    a.temporal |= temporal;
                    a.authorities.push(Authority {
                        name: d.name.name.clone(),
                        key: sign::parse_public(&d.key).ok(),
                        ops: d.ops.clone(),
                        max_age: d.max_age,
                        anchored: d.anchored,
                        bound: d.bound(),
                        key_text: d.key.clone(),
                        temporal,
                        clock: witness(&d.clock).map(|w| (w.key.clone(), w.tolerance.unwrap_or(0))),
                        outcomes: witness(&d.outcomes).map(|w| w.key.clone()),
                    });
                }
                Item::Witness(_) => {}
                Item::Bind(_) => a.binds = true,
                Item::Policy(p) => {
                    a.policies.insert(&p.name.name, p);
                }
                Item::Type(t) => {
                    for v in &t.variants {
                        a.variants.insert(&v.name.name, (t, v));
                    }
                }
                Item::Agent(_) => {}
            }
        }
        a
    }

    pub fn handler(&self, agent: &str, event: &str) -> Option<(&'m AgentDecl, &'m Handler)> {
        self.m.items.iter().find_map(|i| match i {
            Item::Agent(a) if a.name.name == agent => a.handlers.iter().find(|h| h.event.name == event).map(|h| (a, h)),
            _ => None,
        })
    }

    /// Converte um literal textual (`"api"`, `3`, `Restart { deploy: "api" }`, `["a", "b"]`) num
    /// valor do tipo pedido.
    pub fn literal_from_str(&self, src: &str, ty: &TypeExpr) -> Option<Value> {
        let e = parse_expr_str(src.trim()).ok()?;
        self.literal(&e, ty)
    }

    /// Valor de um argumento no formato de `Value::to_json` (o que journals e cassetes guardam).
    pub fn value_from_json(&self, j: &serde_json::Value, te: &TypeExpr) -> Option<Value> {
        if let TypeExpr::List { elem, .. } = te.unlabeled() {
            return j
                .as_array()?
                .iter()
                .map(|x| self.value_from_json(x, elem))
                .collect::<Option<Vec<_>>>()
                .map(Value::List);
        }
        match te.base_name() {
            "Int" => j.as_i64().map(Value::Int),
            "Bool" => j.as_bool().map(Value::Bool),
            "Text" => j.as_str().map(|s| Value::Text(s.to_string())),
            adt => {
                let (variant, fields) = j.as_object()?.iter().next()?;
                let (td, v) = self.variants.get(variant.as_str())?;
                if td.name.name != adt {
                    return None;
                }
                let mut out = Vec::new();
                for fd in &v.fields {
                    out.push((fd.name.name.clone(), self.value_from_json(fields.get(&fd.name.name)?, &fd.ty)?));
                }
                Some(Value::Adt { ty: adt.to_string(), variant: variant.clone(), fields: out })
            }
        }
    }

    fn literal(&self, e: &Expr, te: &TypeExpr) -> Option<Value> {
        if let (TypeExpr::List { elem, .. }, ExprKind::List(items)) = (te.unlabeled(), &e.kind) {
            return items.iter().map(|x| self.literal(x, elem)).collect::<Option<Vec<_>>>().map(Value::List);
        }
        let ty = te.base_name();
        match (ty, &e.kind) {
            ("Int", ExprKind::Int(n)) => Some(Value::Int(*n)),
            ("Int", ExprKind::Unary(UnOp::Neg, inner)) => match inner.kind {
                ExprKind::Int(n) => Some(Value::Int(-n)),
                _ => None,
            },
            ("Bool", ExprKind::Bool(b)) => Some(Value::Bool(*b)),
            ("Text", ExprKind::Str(s)) => Some(Value::Text(s.clone())),
            (adt, ExprKind::Ctor { name, fields }) => {
                let (td, v) = self.variants.get(name.name.as_str())?;
                if td.name.name != adt || fields.len() != v.fields.len() {
                    return None;
                }
                let mut out = Vec::new();
                for fd in &v.fields {
                    let (_, fe) = fields.iter().find(|(n, _)| n.name == fd.name.name)?;
                    out.push((fd.name.name.clone(), self.literal(fe, &fd.ty)?));
                }
                Some(Value::Adt { ty: adt.to_string(), variant: v.name.name.clone(), fields: out })
            }
            _ => None,
        }
    }

    /// **Quem assinou, e se a assinatura vale aqui e agora.** Devolve a autoridade declarada
    /// cuja assinatura sobre a carga confere, ou o motivo da recusa.
    ///
    /// * `v1`: só a assinatura (formato do RC2). Aceita apenas por uma autoridade sem vínculos.
    /// * `v2`: a assinatura com carimbo. Conferidos, nesta ordem: o **programa** é este (raiz do
    ///   Codex), a **execução** é esta, o **instante** está no intervalo, a duração não passa de
    ///   `max_age`, e a operação (se há) está no **escopo** `ops` da autoridade.
    pub fn attest(
        &self,
        kind: &str,
        base: &str,
        v1: Option<&str>,
        v2: Option<&sign::Stamp>,
        op: Option<&str>,
    ) -> Result<String, String> {
        for a in &self.authorities {
            let Some(key) = a.key.as_ref() else { continue };
            if let Some(st) = v2 {
                if st.verify(key, &format!("{kind}2"), base) {
                    // o instante real está em [lo, hi]: atestado pela testemunha (RC4) ou, nas
                    // formas anteriores, lido do relógio do executor (lo = hi)
                    let (lo, hi) = self.time_bounds();
                    return if st.program != self.program {
                        Err("assinada para outro programa".into())
                    } else if st.run != self.run_id {
                        Err(format!("assinada para outra execução (`{}`)", st.run))
                    } else if lo < st.issued {
                        Err("ainda não é válida".into())
                    } else if hi > st.expires {
                        Err(format!("expirou há {} s", hi - st.expires))
                    } else if a.max_age.is_some_and(|m| st.expires.saturating_sub(st.issued) > m) {
                        Err(format!("validade maior que o `max_age` da autoridade `{}`", a.name))
                    } else if op.is_some_and(|op| a.ops.as_ref().is_some_and(|ops| !ops.iter().any(|o| o == op))) {
                        Err(format!("`{}` está fora do escopo da autoridade `{}`", op.unwrap_or_default(), a.name))
                    } else {
                        Ok(a.name.clone())
                    };
                }
            }
            if let Some(sig) = v1 {
                if sign::verify(key, kind, base, sig) {
                    return if a.bound {
                        Err(format!(
                            "a autoridade `{}` exige assinatura ligada ao programa, à execução e a um prazo",
                            a.name
                        ))
                    } else {
                        Ok(a.name.clone())
                    };
                }
            }
        }
        Err("sem a assinatura de uma autoridade do módulo".into())
    }

    /// A autoridade que assinou a concessão, ou por que ela não vale.
    pub fn attest_grant(&self, g: &grant::Grant) -> Result<String, String> {
        let stamp = g.stamp();
        let v1 = if stamp.is_some() { None } else { g.sig.as_deref() };
        self.attest("grant", &g.id, v1, stamp.as_ref(), Some(&g.op))
    }

    /// **A fotografia confiável é de quem diz ser, para esta execução, e ainda vale.** Com uma
    /// autoridade declarada, o conteúdo de `s.…` só é consultado se o host apresenta a
    /// assinatura dela sobre os bytes que leu.
    fn attest_trusted(&mut self) -> Result<(), RtError> {
        if self.trusted_ok || self.authorities.is_empty() {
            return Ok(());
        }
        let by = match self.host.attestation() {
            Some((digest, text)) => {
                let (v1, v2) = sign::Stamp::parse(&text);
                self.attest("trusted", &digest, v1.as_deref(), v2.as_ref(), None).map(|a| (a, digest, v2))
            }
            None => Err("sem a assinatura de uma autoridade do módulo".into()),
        };
        match by {
            Ok((authority, digest, v2)) => {
                self.trusted_ok = true;
                let mut d = json!({ "what": "trusted", "digest": digest, "authority": authority });
                if let Some(st) = &v2 {
                    self.lc_stamp("trusted", st.expires);
                }
                if let Some(st) = v2 {
                    d["issued"] = json!(st.issued);
                    d["expires"] = json!(st.expires);
                }
                self.journal.push(self.clock, "attested", d);
                Ok(())
            }
            Err(why) => {
                Err(rt("R0635", format!("a fotografia confiável não é aceita ({why}): `s.…` não é consultado")))
            }
        }
    }

    /// Executa `on <event>` do agente. Capacidades concedidas = as declaradas nos parâmetros.
    /// Fixa a derivação das identidades externas desta execução, no runtime e no host. Vem antes
    /// de qualquer efeito: do cabeçalho do WAL numa retomada, ou da opção de quem inicia.
    ///
    /// Não vale com autoridade temporal (`K0008`) nem com ferramentas por MCP (`K0009`): ver
    /// `keyid::refusal`. O `athc` confere o mesmo antes de montar o host; aqui é a última barreira.
    pub fn set_key_ids(&mut self, ids: keyid::KeyIds) -> Result<(), String> {
        if let Some(why) = keyid::refusal(self.m) {
            return Err(why);
        }
        if !self.host.set_key_ids(&ids) {
            return Err(
                "K0006: o host desta execução não adota a derivação das identidades das chaves; nada foi enviado"
                    .into(),
            );
        }
        self.key_ids = Some(ids);
        Ok(())
    }

    pub fn key_ids(&self) -> keyid::KeyIds {
        self.key_ids.clone().unwrap_or_else(|| keyid::KeyIds::legacy(&self.run_id))
    }

    pub fn run(&mut self, agent: &str, event: &str, args: Vec<Value>) -> Result<Value, RtError> {
        let (a, h) = self
            .handler(agent, event)
            .ok_or_else(|| rt("R0001", format!("handler `{agent}.{event}` não encontrado")))?;
        if args.len() != h.params.len() {
            return Err(rt("R0002", format!("`{agent}.{event}` recebe {} argumento(s)", h.params.len())));
        }
        // **RC5.** Um programa que liga ferramentas a provedores reais só executa com a ligação.
        if self.binds && !self.bound {
            return Err(rt("R0641", bind::R0641));
        }
        // **RC4.** Um programa com autoridade temporal só executa com o protocolo inteiro: o
        // registro reaceito, o tempo atestado. Sem isso, nada (`R0639`).
        self.lc_start()?;
        // **Os argumentos `Trusted` são de quem diz ser.** Com uma autoridade declarada, um
        // parâmetro rotulado `Trusted` (também sob `own` ou `^ Internal`; revisão da E3, M2) só é aceito com a assinatura dela sobre a execução e os
        // argumentos: o pedido de uma execução não vale em outra.
        let trusted_param = h.params.iter().any(|p| p.ty.top_label() == Some(ath_syntax::ast::Label::Trusted));
        if trusted_param && !self.authorities.is_empty() {
            let by = match self.args_attestation.as_ref() {
                Some((raw, text)) => {
                    let (v1, v2) = sign::Stamp::parse(text);
                    self.attest("args", &sign::args_payload(&self.run_id, raw), v1.as_deref(), v2.as_ref(), None)
                        .map(|a| (a, v2))
                }
                None => Err("sem a assinatura de uma autoridade do módulo".into()),
            };
            match by {
                Ok((authority, v2)) => {
                    let mut d = json!({ "what": "args", "authority": authority });
                    if let Some(st) = &v2 {
                        self.lc_stamp("args", st.expires);
                    }
                    if let Some(st) = v2 {
                        d["issued"] = json!(st.issued);
                        d["expires"] = json!(st.expires);
                    }
                    self.journal.push(self.clock, "attested", d)
                }
                Err(why) => {
                    return Err(rt(
                        "R0636",
                        format!("`{agent}.{event}` recebe um argumento `Trusted` que não é aceito ({why})"),
                    ))
                }
            }
        }
        self.agent = Some(a);
        self.meter.lim_tok = a.budget("tok").map(|v| v as u64);
        self.meter.lim_usd = a.budget("usd");
        self.meter.lim_wall = a.budget("wall");
        let mut scope = Vec::new();
        let mut grants = serde_json::Map::new();
        for p in &a.params {
            let caps = cap_set(&p.ty);
            grants.insert(p.name.name.clone(), json!(caps.iter().cloned().collect::<Vec<_>>()));
            scope.push((p.name.name.clone(), Value::Cap(caps)));
        }
        for (p, v) in h.params.iter().zip(&args) {
            // Refinamentos dos parâmetros do evento são invariantes de entrada: conferidos aqui.
            if let Ok(shape) = ath_grammar::shape_of(self.m, &p.ty) {
                if !fits(&shape, v) {
                    return Err(rt(
                        "R0003",
                        format!("argumento `{}` = {} viola o tipo `{}`", p.name.name, v.show(), type_name(&p.ty)),
                    ));
                }
            }
            scope.push((p.name.name.clone(), v.clone()));
        }
        self.scopes = vec![scope];
        let mut start = json!({ "agent": agent, "event": event, "args": args.iter().map(|v| v.to_json()).collect::<Vec<_>>(), "grants": grants });
        if let Some(st) = &self.step {
            start["step"] = st.clone();
        }
        self.journal.push(self.clock, "start", start);
        let (out, aborted) = match self.block(&h.body) {
            Ok(v) | Err(Unwind::Ret(v)) => (v, false),
            Err(Unwind::Abort(v)) => (v, true),
            Err(Unwind::Err(e)) => {
                self.journal.push(self.clock, "abort", json!({ "code": e.code, "msg": e.msg }));
                return Err(e);
            }
            Err(Unwind::Resume(_)) => {
                let e = rt("R0950", "retomada fora de uma chamada em aberto");
                self.journal.push(self.clock, "abort", json!({ "code": e.code, "msg": e.msg }));
                return Err(e);
            }
        };
        self.journal.push(
            self.clock,
            "end",
            json!({
                "result": out.to_json(),
                "aborted_by_handler": aborted,
                "spent": { "tok": self.meter.tok, "usd": self.meter.usd, "wall": self.meter.wall },
            }),
        );
        Ok(out)
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        for s in self.scopes.iter().rev() {
            for (n, v) in s.iter().rev() {
                if n == name {
                    return Some(v.clone());
                }
            }
        }
        None
    }

    fn block(&mut self, b: &Block) -> R<Value> {
        self.scopes.push(Vec::new());
        let r = self.block_inner(b);
        self.scopes.pop();
        r
    }

    fn block_inner(&mut self, b: &Block) -> R<Value> {
        for s in &b.stmts {
            match s {
                Stmt::Let { name, value, .. } => {
                    let v = self.eval(value)?;
                    self.scopes.last_mut().unwrap().push((name.name.clone(), v));
                    // v1.0-RC8: `keeping … as nome`: o que o `refine` deixou de fora
                    if let ExprKind::Refine { keep: Some(Keep { bind: Some(b), .. }), .. } = &value.kind {
                        let d = Value::List(self.last_dropped.take().unwrap_or_default());
                        self.scopes.last_mut().unwrap().push((b.name.clone(), d));
                    }
                }
                Stmt::Expr(e) => {
                    self.eval(e)?;
                }
            }
        }
        match &b.tail {
            Some(t) => self.eval(t),
            None => Ok(Value::Unit),
        }
    }

    fn eval(&mut self, e: &Expr) -> R<Value> {
        match &e.kind {
            ExprKind::Int(n) => Ok(Value::Int(*n)),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Str(s) => Ok(Value::Text(s.clone())),
            ExprKind::Var(n) => {
                self.lookup(n).ok_or_else(|| rt("R0100", format!("variável `{n}` não vinculada")).into())
            }
            ExprKind::Field(r, f) => {
                let field_of = |v: Value| -> R<Value> {
                    match v {
                        Value::Adt { fields, .. } => fields
                            .into_iter()
                            .find(|(k, _)| *k == f.name)
                            .map(|(_, v)| v)
                            .ok_or_else(|| rt("R0101", format!("campo `{}` ausente", f.name)).into()),
                        _ => Err(rt("R0101", "acesso a campo de valor sem campos").into()),
                    }
                };
                match self.eval(r)? {
                    // v1.0-RC8: projeção numa lista de registros
                    Value::List(items) => Ok(Value::List(items.into_iter().map(field_of).collect::<R<Vec<_>>>()?)),
                    v => field_of(v),
                }
            }
            ExprKind::Call { callee, args } => {
                let site = e.span;
                self.call_with_site(callee, args, site)
            }
            ExprKind::Method { recv, method, args } => {
                // `s` é um identificador reservado, não uma variável de modelo.
                // Os métodos contextuais leem a MESMA fotografia imutável que
                // originou o texto de estado enviado ao planner.
                if matches!(&recv.kind, ExprKind::Var(name) if name == "s") {
                    // Os argumentos são avaliados antes da leitura, na ordem do backend Python (ANF).
                    let vals: Vec<Value> = args.iter().map(|a| self.eval(a)).collect::<Result<_, _>>()?;
                    let known = matches!(
                        (method.name.as_str(), vals.len()),
                        ("managed", 0)
                            | ("telemetry", 0)
                            | ("is_managed", 1)
                            | ("scale_justified", 2)
                            | ("inventory", 1)
                            | ("member", 2)
                            | ("within", 2)
                            | ("mentions", 2)
                            | ("links_within", 2)
                    ) || (matches!(method.name.as_str(), "binds" | "authorizes") && vals.len() >= 2);
                    if !known {
                        return Err(rt("R0108", format!("método `s.{}` desconhecido", method.name)).into());
                    }
                    self.log_snapshot();
                    if method.name != "authorizes" {
                        self.attest_trusted()?;
                    }
                    return match (method.name.as_str(), vals.as_slice()) {
                        ("managed", []) => Ok(Value::Text(self.snapshot.managed_text())),
                        ("telemetry", []) => Ok(Value::Text(self.snapshot.telemetry_text())),
                        ("is_managed", [Value::Text(d)]) => Ok(Value::Bool(self.snapshot.is_managed(d))),
                        ("scale_justified", [Value::Text(d), Value::Int(n)]) => {
                            Ok(Value::Bool(self.snapshot.scale_justified(d, *n)))
                        }
                        ("inventory", [Value::Text(k)]) => Ok(Value::Text(self.snapshot.inventory_text(k))),
                        ("member", [Value::Text(k), Value::Text(x)]) => Ok(Value::Bool(self.snapshot.member(k, x))),
                        ("member", [Value::Text(k), Value::Int(n)]) => {
                            Ok(Value::Bool(self.snapshot.member(k, &n.to_string())))
                        }
                        ("within", [Value::Text(k), Value::Text(x)]) => Ok(Value::Bool(self.snapshot.within(k, x))),
                        ("within", [Value::Text(k), Value::Int(n)]) => {
                            Ok(Value::Bool(self.snapshot.within(k, &n.to_string())))
                        }
                        ("mentions", [Value::Text(k), Value::Text(x)]) => Ok(Value::Bool(self.snapshot.mentions(k, x))),
                        ("links_within", [Value::Text(k), Value::Text(x)]) => {
                            Ok(Value::Bool(self.snapshot.links_within(k, x)))
                        }
                        ("mentions", [Value::Text(k), Value::Int(n)]) => {
                            Ok(Value::Bool(self.snapshot.mentions(k, &n.to_string())))
                        }
                        ("binds", [Value::Text(k), rest @ ..]) => {
                            let xs: Option<Vec<String>> = rest
                                .iter()
                                .map(|v| match v {
                                    Value::Text(x) => Some(x.clone()),
                                    Value::Int(n) => Some(n.to_string()),
                                    _ => None,
                                })
                                .collect();
                            let hit = xs.and_then(|xs| self.snapshot.binds(k, &xs));
                            if let Some(row) = &hit {
                                self.auth.push(json!({ "relation": k, "row": row, "id": blake3::hash(row.as_bytes()).to_hex().to_string() }));
                            }
                            Ok(Value::Bool(hit.is_some()))
                        }
                        // `s.authorizes("op", x1, …, xn)`: há uma concessão livre desta execução
                        // para a tupla inteira. A avaliação a reivindica; o efeito a consome.
                        ("authorizes", [Value::Text(op), rest @ ..]) => {
                            let xs: Option<Vec<String>> = rest
                                .iter()
                                .map(|v| match v {
                                    Value::Text(x) => Some(x.clone()),
                                    Value::Int(n) => Some(n.to_string()),
                                    _ => None,
                                })
                                .collect();
                            self.linear = true;
                            if !self.grants_logged {
                                self.grants_logged = true;
                                // com autoridade declarada, só vale a concessão que ela assinou,
                                // para este programa, no prazo e no escopo dela
                                let verdicts: Vec<Result<String, String>> =
                                    self.grants.grants.iter().map(|g| self.attest_grant(g)).collect();
                                let signed = !self.authorities.is_empty();
                                let bound = self.authorities.iter().any(|a| a.bound);
                                let mut refused: Vec<&str> = Vec::new();
                                let mut why = serde_json::Map::new();
                                if signed {
                                    for (i, g) in self.grants.grants.iter().enumerate() {
                                        if let Err(w) = &verdicts[i] {
                                            self.grants.barred.insert(i);
                                            refused.push(&g.id);
                                            why.insert(g.id.clone(), json!(w));
                                        }
                                    }
                                }
                                let auth: Vec<Option<String>> = verdicts.iter().map(|v| v.clone().ok()).collect();
                                let live: Vec<serde_json::Value> = self
                                    .grants
                                    .grants
                                    .iter()
                                    .enumerate()
                                    .filter(|(i, g)| {
                                        g.run == self.run_id
                                            && !self.grants.spent.contains(&g.id)
                                            && !self.grants.barred.contains(i)
                                    })
                                    .map(|(_, g)| g.to_json())
                                    .collect();
                                let mut d = json!({ "run": self.run_id, "live": live });
                                if signed {
                                    d["unauthenticated"] = json!(refused);
                                }
                                if bound {
                                    d["refused"] = serde_json::Value::Object(why);
                                }
                                self.journal.push(self.clock, "grants", d);
                                self.grant_auth = auth;
                            }
                            let hit = xs.and_then(|xs| self.grants.find(&self.run_id, op, &xs, &self.claim));
                            if let Some(i) = hit {
                                self.claim.push(i);
                            }
                            Ok(Value::Bool(hit.is_some()))
                        }
                        (m, _) => Err(rt("R0103", format!("argumentos inválidos para `s.{m}`")).into()),
                    };
                }
                let r = self.eval(recv)?;
                match (&r, method.name.as_str()) {
                    (Value::Cap(c), "mint") if c.contains("IdemKey.Mint") => {
                        self.mint_seq += 1;
                        let k = match &self.resume {
                            // na retomada a chave é função da ordem da cunhagem: a original, ou
                            // uma geração nova se a original morreu sem ser aplicada
                            Some(rs) => rs.key_for(self.mint_seq),
                            None => {
                                let k = self.next_key;
                                self.next_key += 1;
                                k
                            }
                        };
                        self.journal.push(self.clock, "mint", json!({ "key": format!("k{k}") }));
                        Ok(Value::Key(k))
                    }
                    _ => Err(rt("R0502", format!("`{}` não autorizado por esta capacidade", method.name)).into()),
                }
            }
            ExprKind::Ctor { name, fields } => {
                let (td, _) = *self
                    .variants
                    .get(name.name.as_str())
                    .ok_or_else(|| rt("R0102", format!("construtor `{}` desconhecido", name.name)))?;
                let mut out = Vec::new();
                for (f, x) in fields {
                    out.push((f.name.clone(), self.eval(x)?));
                }
                Ok(Value::Adt { ty: td.name.name.clone(), variant: name.name.clone(), fields: out })
            }
            ExprKind::Binary(op, l, r) => self.binary(*op, l, r),
            ExprKind::Unary(op, x) => match (op, self.eval(x)?) {
                (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
                // `i64` com volta, como `+ - *` e o runtime Python (E4: `-i64::MIN` abortava o processo)
                (UnOp::Neg, Value::Int(n)) => Ok(Value::Int(n.wrapping_neg())),
                _ => Err(rt("R0103", "operando inválido").into()),
            },
            ExprKind::If { cond, then, els } => match self.eval(cond)? {
                Value::Bool(true) => self.block(then),
                Value::Bool(false) => match els {
                    Some(b) => self.block(b),
                    None => Ok(Value::Unit),
                },
                _ => Err(rt("R0103", "condição não booleana").into()),
            },
            ExprKind::Match { scrut, arms } => {
                let Value::Adt { variant, fields, .. } = self.eval(scrut)? else {
                    return Err(rt("R0103", "`match` sobre valor não algébrico").into());
                };
                let arm =
                    arms.iter().find(|a| a.variant.name == variant).ok_or_else(|| rt("R0104", "nenhum braço casou"))?;
                let scope = arm
                    .binds
                    .iter()
                    .zip(&arm.fields)
                    .filter_map(|(b, f)| {
                        fields.iter().find(|(k, _)| *k == f.name).map(|(_, v)| (b.name.clone(), v.clone()))
                    })
                    .collect();
                self.scopes.push(scope);
                let r = self.eval(&arm.body);
                self.scopes.pop();
                r
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::Return(v) => {
                let v = self.eval(v)?;
                Err(Unwind::Ret(v))
            }
            ExprKind::Infer { model, out, fields } => {
                let ty = out.display();
                let mut prompt = ath_syntax::prompt::head(&ty);
                for (k, v) in fields {
                    use ath_syntax::prompt::Field;
                    let val = self.eval(v)?.prompt_text();
                    if matches!(v.kind, ExprKind::Quote(_)) {
                        prompt.push_str(&ath_syntax::prompt::field(&k.name, Field::Quoted, &neutralize_quoted(&val)));
                    } else if v.is_snapshot_field() {
                        prompt.push_str(&ath_syntax::prompt::field(&k.name, Field::Trusted, &val));
                    } else {
                        prompt.push_str(&ath_syntax::prompt::field(&k.name, Field::Plain, &val));
                    }
                }
                Ok(Value::Draft(Rc::new(Draft {
                    model: model.name.clone(),
                    out: ty,
                    out_ty: out.clone(),
                    prompt,
                    site: e.span,
                })))
            }
            ExprKind::Refine { draft, policy, retry, els, keep } => {
                let Value::Draft(d) = self.eval(draft)? else {
                    return Err(rt("R0105", "`refine` sobre valor que não é rascunho").into());
                };
                let p = *self.policies.get(policy.name.as_str()).ok_or_else(|| rt("R0106", "política ausente"))?;
                let q = match keep {
                    Some(k) => Some(
                        *self.policies.get(k.policy.name.as_str()).ok_or_else(|| rt("R0106", "política ausente"))?,
                    ),
                    None => None,
                };
                // v1.0-RC8: no `else`, nada foi deixado de fora de um plano que não existe
                self.last_dropped = Some(Vec::new());
                for attempt in 1..=*retry {
                    let (decoded, idx) = self.sample(&d, attempt)?;
                    match decoded {
                        None => {
                            self.events[idx].verdict = Some((false, format!("fora do tipo `{}`, descartada", d.out)));
                            self.journal.push(self.clock, "decode_reject", json!({ "attempt": attempt }));
                        }
                        Some(v) => {
                            // **v1.0-RC7: `keeping`.** Antes de a política do plano decidir, os
                            // elementos que a política do elemento recusa são deixados de fora
                            // (e registrados). O plano que resta é o que a política do plano, as
                            // obrigações levantadas e o endosso veem: tudo o que vale, vale para o
                            // que será executado.
                            let (v, dropped_vals) = match (keep, q) {
                                (Some(k), Some(q)) => match self.prune(v, k, q, attempt)? {
                                    Some(x) => x,
                                    None => {
                                        self.events[idx].verdict = Some((
                                            false,
                                            format!(
                                                "`{}` ficaria abaixo do mínimo sem o que `{}` recusa",
                                                k.field.name, k.policy.name
                                            ),
                                        ));
                                        continue;
                                    }
                                },
                                _ => (v, Vec::new()),
                            };
                            let dropped = dropped_vals.len();
                            let pruned_note = match keep {
                                Some(k) if dropped > 0 => {
                                    format!(" · {dropped} deixado(s) de fora por {}", k.policy.name)
                                }
                                _ => String::new(),
                            };
                            let accepted = self.eval_policy_refine(p, v.clone())?;
                            // M-I: as obrigações `requires` levantadas para este `refine`, sobre o
                            // valor proposto; uma violação é uma recusa, com retentativa e `else`
                            if accepted {
                                if let Some(tool) = self.lifted_violation(e.span, &v)? {
                                    self.events[idx].verdict = Some((false, format!("viola o contrato de `{tool}`")));
                                    self.journal.push(
                                        self.clock,
                                        "obligation_reject",
                                        json!({ "policy": policy.name, "tool": tool, "attempt": attempt }),
                                    );
                                    continue;
                                }
                            }
                            if accepted {
                                self.events[idx].verdict =
                                    Some((true, format!("Endorsed({}){pruned_note}", policy.name)));
                                self.last_dropped = Some(dropped_vals);
                                self.journal.push(
                                    self.clock,
                                    "endorse",
                                    json!({ "policy": policy.name, "value": v.to_json(), "attempt": attempt }),
                                );
                                return Ok(v);
                            }
                            self.events[idx].verdict =
                                Some((false, format!("rejeitada por {}{pruned_note}", policy.name)));
                            self.journal.push(
                                self.clock,
                                "policy_reject",
                                json!({ "policy": policy.name, "value": v.to_json(), "attempt": attempt }),
                            );
                        }
                    }
                }
                self.journal.push(self.clock, "refine_exhausted", json!({ "policy": policy.name, "attempts": retry }));
                self.events.push(Event {
                    t: self.clock,
                    dt: 0.0,
                    what: format!("refine esgotou {retry} tentativa(s)"),
                    detail: "executando o `else`".into(),
                    note: None,
                    verdict: None,
                });
                let r = self.block(els);
                // v1.0-RC8: o plano vem do `else`, não de uma amostra aceita: `as` liga uma lista
                // vazia, e não o que um `refine` aninhado no `else` tenha deixado de fora
                self.last_dropped = Some(Vec::new());
                r
            }
            ExprKind::Quote(x) => self.eval(x),
            ExprKind::Commit(x) => {
                self.committing = true;
                let r = self.eval(x);
                self.committing = false;
                r
            }
            ExprKind::Atomic { recover, body, on_failure, on_cf } => {
                self.atomic(recover, body, on_failure.as_ref(), on_cf.as_ref())
            }
            ExprKind::Await { cond, within } => self.await_cond(cond, *within),
            ExprKind::Reconcile { pending, fuel, els } => self.reconcile(pending, *fuel, els),
            ExprKind::Transfer(p) => {
                let Some(Value::Pending { key, tool, .. }) = self.lookup(&p.name) else {
                    return Err(rt("R0940", "`transfer` sobre valor que não é obrigação").into());
                };
                self.journal.push(self.clock, "transfer", json!({ "key": format!("k{key}"), "tool": tool }));
                // a obrigação sai do processo sem desfecho conclusivo: o WAL a escala
                self.wlog("escalate", json!({ "key": format!("k{key}"), "reason": "transferred" }));
                self.events.push(Event {
                    t: self.clock,
                    dt: 0.0,
                    what: format!("transfer Pending[k{key}]"),
                    detail: format!("`{tool}` entregue ao reconciliador durável"),
                    note: None,
                    verdict: Some((false, "obrigação escalada".into())),
                });
                Ok(Value::Unit)
            }
            ExprKind::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for x in items {
                    out.push(self.eval(x)?);
                }
                Ok(Value::List(out))
            }
            ExprKind::For { var, iter, body } => {
                let Value::List(items) = self.eval(iter)? else {
                    return Err(rt("R0103", "`for` sobre valor que não é lista").into());
                };
                for item in items {
                    self.block_with(var, item, body)?;
                }
                Ok(Value::Unit)
            }
            ExprKind::Quant { op: QuantOp::Sum, var, iter, body } => {
                let Value::List(items) = self.eval(iter)? else {
                    return Err(rt("R0103", "`sum` sobre valor que não é lista").into());
                };
                // Mesma aritmética de `+`: inteiro de 64 bits com volta (igual ao runtime Python).
                let mut acc: i64 = 0;
                for item in items {
                    self.scopes.push(vec![(var.name.clone(), item)]);
                    let r = self.eval(body);
                    self.scopes.pop();
                    match r? {
                        Value::Int(n) => acc = acc.wrapping_add(n),
                        _ => return Err(rt("R0103", "corpo de `sum` não inteiro").into()),
                    }
                }
                Ok(Value::Int(acc))
            }
            ExprKind::Quant { op, var, iter, body } => {
                let all = &(*op == QuantOp::All);
                let Value::List(items) = self.eval(iter)? else {
                    return Err(rt("R0103", "quantificador sobre valor que não é lista").into());
                };
                for item in items {
                    self.scopes.push(vec![(var.name.clone(), item)]);
                    let r = self.eval(body);
                    self.scopes.pop();
                    match r? {
                        Value::Bool(b) if b != *all => return Ok(Value::Bool(b)),
                        Value::Bool(_) => {}
                        _ => return Err(rt("R0103", "corpo de quantificador não booleano").into()),
                    }
                }
                Ok(Value::Bool(*all))
            }
        }
    }

    fn line(&mut self, what: impl Into<String>, detail: impl Into<String>, dt: f64, verdict: Option<(bool, String)>) {
        self.events.push(Event {
            t: self.clock - dt,
            dt,
            what: what.into(),
            detail: detail.into(),
            note: None,
            verdict,
        });
    }

    /// Saga: executa o corpo; em falha, compensa em ordem reversa, roda a sonda de recuperação e
    /// escolhe o tratador. Compensar não desfaz o passado: leva o mundo a um estado que a sonda
    /// confirma; se não confirma, ou se uma compensação falha, o efeito é `CompensationFailed`.
    fn atomic(
        &mut self,
        recover: &Expr,
        body: &Block,
        on_failure: Option<&(Ident, Block)>,
        on_cf: Option<&(Ident, Block)>,
    ) -> R<Value> {
        self.sagas.push(Vec::new());
        let sid = self.next_saga;
        self.next_saga += 1;
        self.saga_ids.push(sid);
        self.wlog("saga_begin", json!({ "saga": sid }));
        let r = self.block(body);
        let ops = self.sagas.pop().unwrap_or_default();
        self.saga_ids.pop();
        // O quadro fecha: as reservas dele voltam ao saldo. Se a saga falhou, cada compensação
        // é liquidada a seguir com o custo real, que a reserva liberada cobre (`cc ≤ ccost`).
        for op in &ops {
            self.meter.release(op.held.0, op.held.1);
        }
        let cause = match r {
            Ok(v) => {
                self.journal.push(self.clock, "saga_commit", json!({ "compensable_ops": ops.len() }));
                self.wlog("saga_end", json!({ "saga": sid, "outcome": "commit" }));
                return Ok(v);
            }
            Err(Unwind::Ret(v)) => {
                self.wlog("saga_end", json!({ "saga": sid, "outcome": "exit" }));
                return Err(Unwind::Ret(v));
            }
            Err(Unwind::Resume(v)) => {
                self.wlog("saga_end", json!({ "saga": sid, "outcome": "exit" }));
                return Err(Unwind::Resume(v));
            }
            Err(other) => other,
        };
        let reason = match &cause {
            Unwind::Err(e) => format!("{} {}", e.code, e.msg),
            _ => "obrigação transferida durante a saga".to_string(),
        };
        self.journal.push(self.clock, "saga_abort", json!({ "reason": reason, "compensable_ops": ops.len() }));
        self.line("atomic falhou", format!("{reason} → compensando {} efeito(s)", ops.len()), 0.0, None);

        let prev = std::mem::replace(&mut self.obligation, true);
        let mut residual = Vec::new();
        for (slot, op) in ops.iter().enumerate().rev() {
            let Some(comp) = op.tool.compensator.as_ref().and_then(|c| self.tools.get(c.name.as_str()).copied()) else {
                residual.push(format!("{}: sem compensador", op.tool.name.name));
                continue;
            };
            let key = op.args.iter().find_map(|v| if let Value::Key(k) = v { Some(format!("k{k}")) } else { None });
            // RC5: uma compensação que a execução original já fez não é refeita. Sem chave, a
            // operação é identificada pela posição na saga (`#slot`): com uma só identidade para
            // todas, a retomada pulava compensações que não tinham sido feitas (quarta revisão da
            // E4, achado incidental). WAL anterior, sem `slot`: a identidade antiga
            let ident = key.clone().unwrap_or_else(|| format!("#{slot}"));
            let done = self.resume.as_ref().and_then(|rs| {
                rs.compensated
                    .get(&(sid, ident.clone()))
                    .or_else(|| if key.is_none() { rs.compensated.get(&(sid, String::new())) } else { None })
                    .copied()
            });
            if let Some(ok) = done {
                self.journal.push(
                    self.clock,
                    "compensate",
                    json!({ "of": op.tool.name.name, "tool": comp.name.name, "key": key, "ok": ok, "replayed": true }),
                );
                if !ok {
                    residual.push(format!("{}: a compensação falhou antes da queda", comp.name.name));
                }
                continue;
            }
            if self.diverged.is_some() {
                residual.push(format!("{}: retomada divergente, nada é enviado", comp.name.name));
                continue;
            }
            let res = match self.host.compensate_for(&op.tool.name.name, &comp.name.name, &op.args) {
                Ok((_, lat)) if !(lat.is_finite() && lat >= 0.0) => {
                    Err(HostError::Failed(format!("`{}`: latência inválida devolvida pelo host", comp.name.name)))
                }
                r => r,
            };
            match res {
                Ok((out, lat)) => {
                    let q = self.advance(lat);
                    self.meter.settle(0, comp.usd, q);
                    if comp.usd > op.held.0 + 1e-12 || lat > op.held.1 + 1e-9 {
                        // A hipótese `cc ≤ ccost` falhou: o compensador custou mais do que o
                        // contrato reservou. Fica no journal; o orçamento não é mais garantido.
                        self.journal.push(
                            self.clock,
                            "compensation_overrun",
                            json!({ "tool": comp.name.name, "held_usd": op.held.0, "held_wall": op.held.1,
                                    "usd": comp.usd, "wall": lat }),
                        );
                    }
                    self.journal.push(
                        self.clock,
                        "compensate",
                        json!({ "of": op.tool.name.name, "tool": comp.name.name, "key": key, "ok": true, "result": out.to_json() }),
                    );
                    self.wlog(
                        "compensated",
                        json!({ "saga": sid, "of": op.tool.name.name, "key": key, "slot": slot, "ok": true }),
                    );
                    self.line(format!("↩ {}({})", comp.name.name, key.unwrap_or_default()), out.show(), lat, None);
                }
                Err(e) => {
                    let msg = match e {
                        HostError::Failed(m) | HostError::Unreachable(m) => m,
                        HostError::Timeout { elapsed } => {
                            // um `elapsed` inválido do host conta como o contrato (quinta revisão)
                            let elapsed = if elapsed.is_finite() && elapsed >= 0.0 { elapsed } else { comp.latency };
                            self.advance(elapsed);
                            format!("`{}` sem resposta em {elapsed:.1} s", comp.name.name)
                        }
                    };
                    self.journal.push(
                        self.clock,
                        "compensate",
                        json!({ "of": op.tool.name.name, "tool": comp.name.name, "key": key, "ok": false, "error": msg }),
                    );
                    self.wlog(
                        "compensated",
                        json!({ "saga": sid, "of": op.tool.name.name, "key": key, "slot": slot, "ok": false }),
                    );
                    self.line(
                        format!("↩ {}({})", comp.name.name, key.unwrap_or_default()),
                        msg.clone(),
                        0.0,
                        Some((false, "compensação falhou".into())),
                    );
                    residual.push(msg);
                }
            }
        }
        let restored = match self.eval(recover) {
            Ok(Value::Bool(b)) => b,
            Ok(_) => false,
            Err(Unwind::Err(e)) => {
                residual.push(format!("sonda de recuperação: {}", e.msg));
                false
            }
            Err(_) => false,
        };
        self.obligation = prev;
        if residual.is_empty() && restored {
            self.wlog("saga_end", json!({ "saga": sid, "outcome": "abort", "residual": 0 }));
            self.journal.push(self.clock, "saga_recovered", json!({}));
            self.line("invariante de recuperação", "observado pela sonda", 0.0, Some((true, "recuperado".into())));
            return match (cause, on_failure) {
                (Unwind::Abort(v), _) => Err(Unwind::Abort(v)),
                (_, Some((bind, b))) => self.block_with(bind, Value::Text(reason), b),
                (other, None) => Err(other),
            };
        }
        if !restored && residual.is_empty() {
            residual.push("a sonda de recuperação não observou o invariante".into());
        }
        let cf = residual.join("; ");
        self.wlog("saga_end", json!({ "saga": sid, "outcome": "abort", "residual": residual.len() }));
        self.journal.push(self.clock, "compensation_failed", json!({ "residual": residual, "cause": reason }));
        self.line("CompensationFailed", cf.clone(), 0.0, Some((false, "estado não recuperado".into())));
        match on_cf {
            Some((bind, b)) => self.block_with(bind, Value::Text(cf), b),
            None => Err(rt("R0920", format!("CompensationFailed: {cf}")).into()),
        }
    }

    fn block_with(&mut self, bind: &Ident, v: Value, b: &Block) -> R<Value> {
        self.scopes.push(vec![(bind.name.clone(), v)]);
        let r = self.block(b);
        self.scopes.pop();
        r
    }

    /// Avança o relógio, em `f64` e em µs inteiros (o avanço arredondado uma vez), e devolve o
    /// avanço arredondado, em segundos: é o que o medidor liquida. O medidor em tempo cru e o
    /// `await` em µs arredondados divergiam em até 0,5 µs por avaliação, e o orçamento podia se
    /// esgotar conforme um dado protegido num programa que o E6 aceitava (quinta revisão da E4).
    fn advance(&mut self, dt: f64) -> f64 {
        self.clock += dt;
        let us = (dt * 1e6).round() as i64;
        self.ticks_us = self.ticks_us.saturating_add(us);
        us as f64 / 1e6
    }

    /// Pós-condição observada: sonda até ser verdadeira ou até o prazo esgotar.
    ///
    /// O prazo é contado em µs inteiros desde a entrada, não no relógio absoluto em `f64` (Ciclo 2,
    /// E4, revisão A1): com `deadline = start + within`, o arredondamento fazia o número de
    /// avaliações depender do relógio na entrada, que pode depender de dado protegido (chamadas
    /// num ramo anterior). Assim, o número depende só do prazo e das latências da condição.
    fn await_cond(&mut self, cond: &Expr, within: f64) -> R<Value> {
        let start = self.clock;
        let within_us = (within * 1e6).round() as i64;
        let poll_us = (AWAIT_POLL * 1e6).round() as i64;
        let mut elapsed_us: i64 = 0;
        loop {
            let before = self.ticks_us;
            let ok = match self.eval(cond)? {
                Value::Bool(b) => b,
                _ => return Err(rt("R0103", "pós-condição não booleana").into()),
            };
            elapsed_us += self.ticks_us - before;
            if ok {
                self.journal.push(self.clock, "await_ok", json!({ "after_s": self.clock - start }));
                return Ok(Value::Unit);
            }
            if elapsed_us >= within_us {
                self.journal.push(self.clock, "await_timeout", json!({ "within_s": within }));
                return Err(rt("R0910", format!("pós-condição não observada em {within:.0} s")).into());
            }
            let step_us = (within_us - elapsed_us).min(poll_us);
            elapsed_us += step_us;
            self.clock += step_us as f64 / 1e6;
            self.ticks_us += step_us;
            self.meter.settle(0, 0.0, step_us as f64 / 1e6);
        }
    }

    /// `TimeoutUnknown` na chamada `t(args)` com chave `key`: entrega a obrigação ao tratador do agente.
    fn on_timeout(&mut self, t: &'m ToolDecl, args: Vec<Value>, key: u64) -> R<Value> {
        let Some(h) = self.agent.and_then(|a| a.handles.iter().find(|h| h.effect.name == "timeout_unknown")) else {
            return Err(rt("R0930", format!("TimeoutUnknown em `{}` sem tratador", t.name.name)).into());
        };
        let Some(p) = h.params.first() else { return Err(rt("R0930", "tratador sem parâmetro").into()) };
        let caps: Vec<(String, Value)> = self
            .agent
            .map(|a| a.params.iter().map(|p| (p.name.name.clone(), Value::Cap(cap_set(&p.ty)))).collect())
            .unwrap_or_default();
        let saved = std::mem::replace(
            &mut self.scopes,
            vec![caps, vec![(p.name.name.clone(), Value::Pending { key, tool: t.name.name.clone(), args })]],
        );
        let r = self.block(&h.body);
        self.scopes = saved;
        match r {
            Err(Unwind::Resume(v)) => Ok(v),
            Ok(v) | Err(Unwind::Ret(v)) | Err(Unwind::Abort(v)) => Err(Unwind::Abort(v)),
            Err(e) => Err(e),
        }
    }

    /// **O instante anterior ao primeiro envio** (Λgent-01, A2) de uma operação cuja ferramenta
    /// declara a janela de retenção da chave: lido uma vez, antes de a intenção ir ao WAL.
    fn stamp(&mut self, tool: &str, key: u64) -> Option<u64> {
        self.host.window(tool)?;
        let k = format!("k{key}");
        if let Some(at) = self.sent_at.get(&k) {
            return Some(*at);
        }
        let at = (self.wall)()?;
        self.sent_at.insert(k, at);
        Some(at)
    }

    /// O instante anterior ao primeiro envio da operação de chave `key`: o desta vida do
    /// processo ou, numa retomada, o que a intenção gravou no WAL.
    fn first_sent(&self, key: &str) -> Option<u64> {
        self.sent_at.get(key).copied().or_else(|| {
            self.wal
                .iter()
                .flat_map(|w| w.log.entries.iter())
                .find(|e| e["kind"] == "intent" && e["detail"]["key"] == key)
                .and_then(|e| e["detail"]["at"].as_u64())
        })
    }

    /// **A guarda da janela de idempotência** (Λgent-01, A2). Um reenvio de `tool`, cujo primeiro
    /// envio foi precedido do instante `at`, pode sair? `None`: pode (ou a ferramenta não declara
    /// janela, e nada muda). `Some(motivo)`: não pode; o resultado continua desconhecido e a
    /// obrigação vai para um humano.
    ///
    /// O reenvio só sai se tudo isto vale: o instante do primeiro envio está registrado; o
    /// relógio de agora existe, não é anterior a ele nem a nenhum instante já registrado nesta
    /// execução (um relógio que andou para trás não mede nada); e o tempo decorrido não passa
    /// do limite operacional (`ath_syntax::ast::resend_limit`: a retenção menos a margem). Fora
    /// da janela o provedor pode já ter esquecido a chave, e o "reenvio" executaria de novo.
    pub fn resend_blocked(&self, tool: &str, at: Option<u64>) -> Option<String> {
        let window = self.host.window(tool)?;
        let Some(at) = at else {
            return Some("o instante do primeiro envio não está registrado".into());
        };
        let Some(now) = (self.wall)() else {
            return Some("o relógio do executor está indisponível".into());
        };
        let recorded = self.wal.iter().flat_map(|w| w.log.entries.iter()).filter_map(|e| e["detail"]["at"].as_u64());
        let latest = recorded.chain(self.sent_at.values().copied()).max().unwrap_or(at).max(at);
        if now < latest {
            return Some(format!("o relógio do executor ({now}) é anterior a um instante já registrado ({latest})"));
        }
        let (age, limit) = (now - at, ath_syntax::ast::resend_limit(window));
        // (com retenção de até uma hora o limite é zero: não há margem, e nenhum reenvio sai)
        if limit == 0 || age > limit {
            return Some(format!(
                "{age} s desde o primeiro envio; o limite de reenvio é {limit} s (retenção de {window} s)"
            ));
        }
        None
    }

    /// Protocolo de reconciliação, conforme a classe do provedor da operação em aberto:
    /// `idempotent` reenvia com a mesma chave; `queryable` consulta o status pela chave;
    /// `opaque` não tem protocolo. Termina em Done (retoma a chamada), Failed (a chamada falha)
    /// ou esgota o combustível (o `else` recebe a obrigação de volta).
    fn reconcile(&mut self, p: &Ident, fuel: u32, els: &Block) -> R<Value> {
        let Some(Value::Pending { key, tool, args }) = self.lookup(&p.name) else {
            return Err(rt("R0940", "`reconcile` sobre valor que não é obrigação").into());
        };
        let decl = *self.tools.get(tool.as_str()).ok_or_else(|| rt("R0941", "ferramenta da obrigação ausente"))?;
        let prev = std::mem::replace(&mut self.obligation, true);
        let mut outcome: Option<Result<Value, String>> = None;
        let mut blocked = false;
        for attempt in 1..=fuel {
            // Λgent-01, A2: fora da janela de retenção da chave, o reenvio não sai
            if decl.provider == ProviderClass::Idempotent {
                let at = self.first_sent(&format!("k{key}"));
                if let Some(why) = self.resend_blocked(&tool, at) {
                    self.journal.push(
                        self.clock,
                        "window_blocked",
                        json!({ "key": format!("k{key}"), "tool": tool, "reason": why, "reconcile": true }),
                    );
                    self.line(format!("reconcile Pending[k{key}]"), format!("reenvio bloqueado: {why}"), 0.0, None);
                    blocked = true;
                    break;
                }
            }
            let (status, lat) = match decl.provider {
                ProviderClass::Opaque => {
                    self.journal.push(
                        self.clock,
                        "reconcile",
                        json!({ "key": format!("k{key}"), "attempt": attempt, "status": "opaque" }),
                    );
                    self.line(format!("reconcile Pending[k{key}]"), "provedor opaco: sem protocolo", 0.0, None);
                    break;
                }
                // RC4: um reenvio exige a mesma validade que a fronteira; sem ela, nada sai
                ProviderClass::Idempotent if self.lc_recheck(key).is_err() => {
                    self.journal.push(
                        self.clock,
                        "expired_at_boundary",
                        json!({ "key": format!("k{key}"), "reconcile": true }),
                    );
                    (Status::Unknown, 0.0)
                }
                ProviderClass::Idempotent => match self.host.resend(&tool, &args) {
                    Ok((v, lat)) => (Status::Done(v), lat),
                    Err(HostError::Failed(m)) => {
                        outcome = Some(Err(m));
                        (Status::NotApplied, decl.latency)
                    }
                    Err(HostError::Timeout { elapsed }) => (Status::Unknown, elapsed),
                    // o provedor não foi alcançado: o reenvio não saiu e nada se aprendeu
                    Err(HostError::Unreachable(_)) => (Status::Unknown, 0.0),
                },
                ProviderClass::Queryable => self.host.status_with(&tool, key, &args),
            };
            let q = self.advance(lat);
            self.meter.settle(0, 0.0, q);
            let label = match &status {
                Status::Done(_) => "done",
                Status::NotApplied => "not_applied",
                Status::Unknown => "unknown",
            };
            let mut entry = json!({ "key": format!("k{key}"), "attempt": attempt, "provider": decl.provider.name(), "status": label });
            // (só um host com contrato declarado observa algo: sem ele, a entrada é a de sempre)
            if let Some(seen) = self.host.observed() {
                entry["observed"] = seen;
            }
            self.journal.push(self.clock, "reconcile", entry);
            let how = if decl.provider == ProviderClass::Idempotent { "reenvio" } else { "consulta" };
            self.line(format!("reconcile Pending[k{key}] · {how} {attempt}/{fuel}"), label, lat, None);
            match status {
                Status::Done(v) => {
                    outcome = Some(Ok(v));
                    break;
                }
                Status::NotApplied => {
                    outcome.get_or_insert(Err("o provedor confirma que a operação não foi aplicada".into()));
                    break;
                }
                Status::Unknown if attempt < fuel => {
                    let q = self.advance(RECONCILE_BACKOFF);
                    self.meter.settle(0, 0.0, q);
                }
                Status::Unknown => {}
            }
        }
        self.obligation = prev;
        match outcome {
            Some(Ok(v)) => {
                // RC5.1: o valor que a reconciliação obteve entra no programa pelo mesmo monitor
                let blame = self.monitor(decl, &v, false);
                if let Some(j) = resume::enc(&v) {
                    self.tlog("value", json!({ "key": format!("k{key}"), "value": j, "blame": blame }));
                }
                self.wclose(key, "done", "reconcile");
                if let Some(why) = blame {
                    self.journal.push(self.clock, "resolved", json!({ "key": format!("k{key}"), "status": "done" }));
                    return Err(self.blamed(&tool, &Some(format!("k{key}")), decl, &why, "na reconciliação"));
                }
                self.journal.push(self.clock, "resolved", json!({ "key": format!("k{key}"), "status": "done" }));
                self.line(
                    format!("Pending[k{key}] resolvida"),
                    format!("`{tool}` aplicada: {}", v.show()),
                    0.0,
                    Some((true, "Done".into())),
                );
                Err(Unwind::Resume(v))
            }
            Some(Err(m)) => {
                // `R0611`: a reconciliação provou que a operação não aconteceu. Ela sai do quadro
                // da saga (não há o que estornar) e a reserva do compensador é liberada. O campo
                // `tool` só aparece aqui, para a vista do núcleo desempilhar; o `resolved` de
                // `Done` fica como era, e os journals gravados continuam reproduzíveis.
                self.wclose(key, "failed", "reconcile");
                self.unlog(key);
                self.journal.push(
                    self.clock,
                    "resolved",
                    json!({ "key": format!("k{key}"), "tool": tool, "status": "failed" }),
                );
                self.line(format!("Pending[k{key}] resolvida"), m.clone(), 0.0, Some((false, "Failed".into())));
                Err(rt("R0611", format!("`{tool}` não aplicada (reconciliado): {m}")).into())
            }
            // Λgent-01, A2: a guarda da janela impediu o reenvio. O `else` recebe a obrigação de
            // volta, como quando o combustível acaba; o journal diz que foi a janela.
            None if blocked => {
                self.journal.push(
                    self.clock,
                    "reconcile_exhausted",
                    json!({ "key": format!("k{key}"), "fuel": fuel, "blocked": "window" }),
                );
                self.line(format!("Pending[k{key}]"), "sem reenvio possível: a obrigação volta ao tratador", 0.0, None);
                self.block(els)
            }
            None => {
                self.journal.push(self.clock, "reconcile_exhausted", json!({ "key": format!("k{key}"), "fuel": fuel }));
                self.line(
                    format!("Pending[k{key}]"),
                    format!("combustível esgotado após {fuel} tentativa(s)"),
                    0.0,
                    None,
                );
                self.block(els)
            }
        }
    }

    /// Tira dos quadros abertos a operação de chave `key` (a mais interna primeiro) e libera a
    /// reserva dela.
    fn unlog(&mut self, key: u64) {
        for (fi, frame) in self.sagas.iter_mut().enumerate().rev() {
            if let Some(i) = frame.iter().rposition(|op| op.key() == Some(key)) {
                let op = frame.remove(i);
                self.meter.release(op.held.0, op.held.1);
                let sid = self.saga_ids.get(fi).copied().unwrap_or_default();
                self.wlog("saga_unlog", json!({ "saga": sid, "key": format!("k{key}") }));
                return;
            }
        }
    }

    /// Acrescenta um registro ao WAL, se ativado.
    fn wlog(&mut self, kind: &str, mut detail: serde_json::Value) {
        let t = self.clock;
        // o desfecho cita o consumo que pagou a operação: concessão → intenção → consumo → desfecho
        if kind == "close" {
            if let Some(h) = detail["key"].as_str().and_then(|k| self.spend_of.get(k)) {
                detail["spend"] = json!(h);
            }
        }
        // RC5: a re-execução reproduz os registros de saga da execução original; não os duplica
        if kind.starts_with("saga_") && self.resume.as_mut().is_some_and(|rs| rs.absorb(kind, &detail)) {
            return;
        }
        if let Some(w) = self.wal.as_mut() {
            w.append(t, kind, detail);
        }
    }

    /// **A marca da fita na âncora (RC5.1).** A fita é local e quem escreve no disco pode
    /// reescrevê-la com o encadeamento refeito. Numa execução ancorada, a âncora guarda (por
    /// execução, só avançando) quantos registros a fita tem e o hash do último, antes de cada
    /// operação com chave sair e ao fim da execução. A retomada só aceita uma fita que passa
    /// pela marca (`tape_attach`, `L0008`): o que foi observado antes do último efeito,
    /// inclusive o orçamento gasto, não pode ser reescrito nem apagado.
    pub fn tape_seal(&mut self) -> Result<(), String> {
        let (Some(a), Some(t)) = (self.tape_anchor.as_mut(), self.tape.as_ref()) else { return Ok(()) };
        // (a âncora avança um passo por vez: a marca é o número do selo e o compromisso com o
        // comprimento e a cabeça da fita)
        let len = t.log.entries.len() as u64;
        if len <= self.tape_sealed {
            return Ok(());
        }
        loop {
            let to = anchor::Mark { seq: self.tape_mark.seq + 1, head: tape_commit(len, &t.log.head) };
            match a.advance(&tape_scope(&self.tape_id, self.tape_slot), &self.tape_mark, &to) {
                Ok(()) => {
                    self.tape_mark = to;
                    self.tape_sealed = len;
                    return Ok(());
                }
                // o primeiro selo de uma execução nova: outro executor da mesma execução tomou
                // este escopo; a fita deste processo fica no seguinte
                Err(anchor::AnchorError::Conflict(_)) if self.tape_mark.seq == 0 && self.tape_slot < 4096 => {
                    self.tape_slot += 1;
                }
                Err(e) => return Err(format!("a âncora não guardou a marca da fita: {e:?}; nada foi enviado")),
            }
        }
    }

    /// Liga a fita à âncora. Cada fita de uma execução (programa, execução) tem o seu escopo:
    /// uma execução nova toma o primeiro livre; a retomada procura o escopo cuja marca se
    /// compromete com um prefixo **desta** fita, e recusa a fita se nenhum o faz (`L0008`).
    pub fn tape_attach(&mut self, mut a: Box<dyn anchor::Anchor>, program: &str, run: &str) -> Result<(), String> {
        self.tape_id = format!("{program}\n{run}");
        let entries = self.tape.as_ref().map(|t| t.log.entries.as_slice()).unwrap_or_default();
        let (slots, found) = tape_verify(a.as_mut(), program, run, entries, self.resume.is_some())?;
        self.tape_slot = slots;
        if let Some((slot, mark, sealed)) = found {
            self.tape_slot = slot;
            self.tape_mark = mark;
            self.tape_sealed = sealed;
        }
        self.tape_anchor = Some(a);
        Ok(())
    }

    /// Acrescenta um registro à fita das entradas, se houver.
    pub(crate) fn tlog(&mut self, kind: &str, detail: serde_json::Value) {
        let t = self.clock;
        if let Some(w) = self.tape.as_mut() {
            w.append(t, kind, detail);
        }
    }

    /// A queda injetada no ponto `at` da operação de chave `key`.
    fn wcrash(&self, at: wal::CrashPoint, key: u64) {
        if let Some(w) = &self.wal {
            w.maybe_crash_key(at, key);
        }
    }

    /// Registra a operação no quadro da saga corrente (e no WAL).
    fn push_op(&mut self, t: &'m ToolDecl, args: &[Value], held: (f64, f64)) {
        if let Some(frame) = self.sagas.last_mut() {
            frame.push(SagaOp { tool: t, args: args.to_vec(), held });
            self.meter.hold(held.0, held.1);
            let sid = self.saga_ids.last().copied().unwrap_or_default();
            let key = args.iter().find_map(|v| if let Value::Key(k) = v { Some(format!("k{k}")) } else { None });
            self.wlog(
                "saga_op",
                json!({ "saga": sid, "tool": t.name.name, "key": key,
                        "args": args.iter().map(|v| v.to_json()).collect::<Vec<_>>() }),
            );
        }
    }

    /// O desfecho com evidência de uma operação com chave, no WAL, entre os pontos de queda
    /// `confirmed` (o desfecho é conhecido) e `closed` (o desfecho está persistido).
    fn wclose(&mut self, key: u64, status: &str, via: &str) {
        if self.wal.is_some() {
            // RC4: o desfecho vai para a âncora, com o recibo, antes do `close` local
            let anchored = self.lc_settle(key, status, via);
            self.wcrash(wal::CrashPoint::Confirmed, key);
            let mut d = json!({ "key": format!("k{key}"), "status": status, "evidence": via });
            if let Some((field, h)) = anchored {
                d[field] = json!(h);
            }
            self.wlog("close", d);
            self.wcrash(wal::CrashPoint::Closed, key);
        }
    }

    /// Um argumento de ferramenta lido do WAL, no tipo do parâmetro.
    fn arg_from_json(&self, j: &serde_json::Value, te: &TypeExpr) -> Option<Value> {
        match te.unlabeled() {
            TypeExpr::Cap(..) => {
                Some(Value::Cap(j["cap"].as_array()?.iter().filter_map(|x| x.as_str().map(String::from)).collect()))
            }
            t if t.base_name() == "IdemKey" => j.as_str()?.strip_prefix('k')?.parse().ok().map(Value::Key),
            _ => self.value_from_json(j, te),
        }
    }

    /// **A recuperação depois do reinício** (`lean/Aletheia/Wal.lean`). Para cada intenção em
    /// aberto no WAL, reconcilia pelo protocolo do provedor — `idempotent` reenvia com a mesma
    /// chave, `queryable` consulta o status, `opaque` não tem protocolo — com até `fuel`
    /// tentativas, e persiste o desfecho com a evidência: `close done`, `close failed` ou
    /// `escalate`. Nunca fecha sem resposta, nunca descarta. Depois compensa, da mais recente à
    /// mais antiga, as operações das sagas que a queda interrompeu, menos as refutadas.
    /// Devolve os registros acrescentados.
    pub fn recover(&mut self, fuel: u32) -> Vec<serde_json::Value> {
        self.recover_with(fuel, false)
    }

    /// A recuperação, opcionalmente retomando também as operações **escaladas** de uma passagem
    /// anterior cujo provedor tem protocolo (`idempotent`, `queryable`): o provedor estava fora
    /// do ar, ou o programa transferiu a obrigação (`transfer p`). Um desfecho conclusivo
    /// obtido agora é persistido depois da escalada e a substitui. `opaque` continua escalada:
    /// não há o que perguntar. (O teorema `no_silent_loss` de `Wal.lean` fala de uma passagem;
    /// a retomada é uma nova passagem, pedida pelo operador.)
    pub fn recover_with(&mut self, fuel: u32, retry_escalated: bool) -> Vec<serde_json::Value> {
        let Some(w) = &self.wal else { return Vec::new() };
        let before = w.log.entries.len();
        let st = wal::WalState::of(&w.log);
        let open: Vec<(String, serde_json::Value)> = st
            .intents
            .iter()
            .filter(|(k, d)| match st.outcome.get(k).map(String::as_str) {
                None => true,
                Some("escalated") => retry_escalated && d["provider"] != "opaque",
                Some(_) => false,
            })
            .cloned()
            .collect();
        for (key, d) in open {
            // RC4: o que a recuperação ancorada decidiu não é decidido de novo pelo WAL local
            if self.lc_handled.contains(&key) {
                continue;
            }
            let tool = d["tool"].as_str().unwrap_or_default().to_string();
            let Some(decl) = self.tools.get(tool.as_str()).copied() else {
                self.wlog("escalate", json!({ "key": key, "reason": "ferramenta ausente do programa" }));
                continue;
            };
            let kn: u64 = key.strip_prefix('k').and_then(|x| x.parse().ok()).unwrap_or_default();
            // **Intenção que cita concessões** (`Txn.lean`, `recover`). O envio só acontece
            // depois do consumo persistido, e o consumo cita o hash desta intenção. Logo:
            //   consumo presente → a operação pode ter saído: segue o protocolo do provedor;
            //   consumo ausente  → a operação não saiu do processo, com certeza: é fechada como
            //                      não enviada e a concessão continua livre (nada é reenviado
            //                      com uma autoridade que não chegou a ser gasta);
            //   registro ilegível → não há como saber: escala, sem enviar.
            let cited: Vec<String> =
                d["grants"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            if !cited.is_empty() {
                let mine = st.hashes.get(&key);
                match &self.spent_view {
                    None => {
                        self.wlog(
                            "escalate",
                            json!({ "key": key, "reason": "registro de consumo indisponível", "attempts": 0 }),
                        );
                        continue;
                    }
                    Some(view) => {
                        let paid = cited.iter().all(|id| view.get(id).is_some_and(|o| o.intent.as_ref() == mine));
                        if let Some(h) =
                            cited.first().and_then(|id| view.get(id)).and_then(|o| o.line.clone()).filter(|_| paid)
                        {
                            self.spend_of.insert(key.clone(), h);
                        }
                        if !paid {
                            self.wlog(
                                "close",
                                json!({ "key": key, "status": "failed", "evidence": "recovery:unspent",
                                        "attempts": 0, "released": cited }),
                            );
                            continue;
                        }
                    }
                }
            }
            let args: Option<Vec<Value>> = decl
                .params
                .iter()
                .zip(d["args"].as_array().into_iter().flatten())
                .map(|(p, j)| self.arg_from_json(j, &p.ty))
                .collect();
            let mut outcome: Option<bool> = None;
            let mut value: Option<Value> = None;
            let mut tries = 0;
            // Λgent-01, A2: fora da janela de retenção da chave, a recuperação não reenvia; a
            // obrigação fica escalada, com o motivo. A guarda é conferida antes de CADA reenvio:
            // uma passagem longa (prazo grande, processo suspenso) pode sair da janela no meio.
            let mut window: Option<String> = None;
            // (sem combustível o laço não roda: a janela é conferida mesmo assim, para o motivo)
            if fuel == 0 && decl.provider == ProviderClass::Idempotent {
                window = self.resend_blocked(&tool, d["at"].as_u64());
            }
            if decl.provider != ProviderClass::Opaque {
                for _ in 0..fuel {
                    if decl.provider == ProviderClass::Idempotent {
                        window = self.resend_blocked(&tool, d["at"].as_u64());
                        if window.is_some() {
                            break;
                        }
                    }
                    tries += 1;
                    let r = match decl.provider {
                        ProviderClass::Idempotent => match args.as_ref().map(|a| self.host.resend(&tool, a)) {
                            Some(Ok((v, _))) => {
                                value = Some(v);
                                Some(true)
                            }
                            // só uma resposta do provedor é evidência: o provedor inalcançável
                            // (`Unreachable`) e o prazo esgotado deixam a obrigação em aberto
                            Some(Err(HostError::Failed(_))) => Some(false),
                            Some(Err(HostError::Unreachable(_) | HostError::Timeout { .. })) | None => None,
                        },
                        _ => match self.host.status_with(&tool, kn, args.as_deref().unwrap_or_default()).0 {
                            Status::Done(v) => {
                                value = Some(v);
                                Some(true)
                            }
                            Status::NotApplied => Some(false),
                            Status::Unknown => None,
                        },
                    };
                    if r.is_some() {
                        outcome = r;
                        break;
                    }
                }
            }
            let via = if decl.provider == ProviderClass::Idempotent { "recovery:resend" } else { "recovery:status" };
            match outcome {
                Some(b) => {
                    let d = json!({ "key": key, "status": if b { "done" } else { "failed" }, "evidence": via, "attempts": tries });
                    // RC5: o valor que o provedor devolveu, para a retomada (na fita)
                    if let Some(v) = value.as_ref().and_then(resume::enc) {
                        self.tlog("value", json!({ "key": key, "value": v }));
                    }
                    self.wlog("close", d)
                }
                None => {
                    let blocked = window.map(|why| format!("window: {why}"));
                    let reason = match &blocked {
                        Some(w) => w.as_str(),
                        None if decl.provider == ProviderClass::Opaque => "opaque: sem protocolo",
                        None => "sem resposta conclusiva",
                    };
                    let mut d = json!({ "key": key, "reason": reason, "attempts": tries });
                    // Λgent-01, A2: o que a última resposta trouxe (código, estado, identificador)
                    // fica com a obrigação, para quem a recebe (só se houve reenvio nesta passagem)
                    if let Some(seen) = self.host.observed().filter(|_| tries > 0) {
                        d["observed"] = seen;
                    }
                    self.wlog("escalate", d)
                }
            }
        }
        // RC5: na retomada, as sagas interrompidas continuam; quem as termina é o programa
        if self.skip_sagas {
            return self.wal.as_ref().map(|w| w.log.entries[before..].to_vec()).unwrap_or_default();
        }
        // as sagas interrompidas: compensa o que foi ou pode ter sido aplicado, menos o refutado
        let st = wal::WalState::of(&self.wal.as_ref().expect("wal").log);
        for (sid, sg) in st.sagas.iter().rev() {
            if sg.ended {
                continue;
            }
            let mut residual = 0;
            let mut unreached = false;
            for op in sg.ops.iter().rev() {
                let key = op["key"].as_str().map(String::from);
                if let Some(k) = &key {
                    if sg.unlogged.contains(k) {
                        continue;
                    }
                    if st.outcome.get(k).map(String::as_str) == Some("failed") {
                        self.wlog("saga_unlog", json!({ "saga": sid, "key": k }));
                        continue;
                    }
                }
                let tool = op["tool"].as_str().unwrap_or_default();
                let Some(decl) = self.tools.get(tool).copied() else { continue };
                if decl.class != EffClass::Compensable {
                    continue;
                }
                let Some(comp) = decl.compensator.as_ref().and_then(|c| self.tools.get(c.name.as_str()).copied())
                else {
                    residual += 1;
                    continue;
                };
                let args: Option<Vec<Value>> = comp
                    .params
                    .iter()
                    .zip(op["args"].as_array().into_iter().flatten())
                    .map(|(p, j)| self.arg_from_json(j, &p.ty))
                    .collect();
                let ok = match args.map(|a| self.host.compensate_for(tool, &comp.name.name, &a)) {
                    Some(Ok(_)) => true,
                    // o provedor não foi alcançado: o estorno não saiu. A saga continua aberta
                    // para a próxima recuperação; nada é dado por compensado nem por perdido
                    Some(Err(HostError::Unreachable(_))) => {
                        unreached = true;
                        continue;
                    }
                    _ => false,
                };
                residual += usize::from(!ok);
                self.wlog("compensated", json!({ "saga": sid, "of": tool, "key": key, "ok": ok, "via": "recovery" }));
            }
            if unreached {
                self.wlog(
                    "saga_pending",
                    json!({ "saga": sid, "reason": "provedor inalcançável: estornos por fazer" }),
                );
                continue;
            }
            self.wlog("saga_end", json!({ "saga": sid, "outcome": "recovered", "residual": residual }));
        }
        self.wal.as_ref().map(|w| w.log.entries[before..].to_vec()).unwrap_or_default()
    }

    /// A reserva do compensador de `t`: o custo e a latência declarados da ferramenta nomeada em
    /// `compensable by`.
    fn comp_reserve(&self, t: &ToolDecl) -> (f64, f64) {
        if t.class != EffClass::Compensable {
            return (0.0, 0.0);
        }
        t.compensator
            .as_ref()
            .and_then(|c| self.tools.get(c.name.as_str()))
            .map(|c| (c.usd, c.latency))
            .unwrap_or((0.0, 0.0))
    }

    fn binary(&mut self, op: BinOp, l: &Expr, r: &Expr) -> R<Value> {
        let lv = self.eval(l)?;
        if op == BinOp::And || op == BinOp::Or {
            let Value::Bool(a) = lv else { return Err(rt("R0103", "operando não booleano").into()) };
            if (op == BinOp::And && !a) || (op == BinOp::Or && a) {
                return Ok(Value::Bool(a));
            }
            return match self.eval(r)? {
                Value::Bool(b) => Ok(Value::Bool(b)),
                _ => Err(rt("R0103", "operando não booleano").into()),
            };
        }
        let rv = self.eval(r)?;
        Ok(match (op, lv, rv) {
            (BinOp::Eq, a, b) => Value::Bool(a == b),
            (BinOp::Ne, a, b) => Value::Bool(a != b),
            (BinOp::Concat, Value::Text(a), Value::Text(b)) => Value::Text(a + &b),
            (BinOp::Add, Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_add(b)),
            (BinOp::Sub, Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_sub(b)),
            (BinOp::Mul, Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_mul(b)),
            (BinOp::Div, Value::Int(_), Value::Int(0)) => return Err(rt("R0107", "divisão por zero").into()),
            // `i64::MIN / -1` volta a `i64::MIN` (E4: abortava o processo)
            (BinOp::Div, Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_div(b)),
            (BinOp::Lt, Value::Int(a), Value::Int(b)) => Value::Bool(a < b),
            (BinOp::Le, Value::Int(a), Value::Int(b)) => Value::Bool(a <= b),
            (BinOp::Gt, Value::Int(a), Value::Int(b)) => Value::Bool(a > b),
            (BinOp::Ge, Value::Int(a), Value::Int(b)) => Value::Bool(a >= b),
            _ => return Err(rt("R0103", format!("operandos inválidos para `{}`", op.symbol())).into()),
        })
    }

    /// A primeira obrigação levantada para o `refine` em `site` que o valor `v` viola (o nome da
    /// ferramenta), ou nenhuma. Percorre o caminho de cada obrigação — campos e elementos de
    /// lista —, toma os elementos da variante e confere o contrato com os parâmetros ligados aos
    /// campos.
    fn lifted_violation(&mut self, site: ath_syntax::Span, v: &Value) -> R<Option<String>> {
        let lifted = self.obligations.lifted_at(site).to_vec();
        // as concessões reivindicadas acumulam ao longo da proposta inteira: duas operações
        // iguais pedem duas concessões
        self.claim.clear();
        let r = self.lifted_violation_in(v, lifted);
        self.claim.clear();
        r
    }

    fn lifted_violation_in(&mut self, v: &Value, lifted: Vec<ath_syntax::obligations::Lifted>) -> R<Option<String>> {
        use ath_syntax::obligations::Step;
        for l in lifted {
            let mut cur = vec![v.clone()];
            for st in &l.path {
                cur = cur
                    .into_iter()
                    .flat_map(|x| match (st, x) {
                        (Step::Field(var, f), Value::Adt { variant, fields, .. }) if &variant == var => {
                            fields.into_iter().filter(|(k, _)| k == f).map(|(_, y)| y).collect::<Vec<_>>()
                        }
                        (Step::Elem, Value::List(items)) => items,
                        _ => Vec::new(),
                    })
                    .collect();
            }
            let Some(t) = self.tools.get(l.tool.as_str()).copied() else { continue };
            let Some(req) = &t.requires else { continue };
            for x in cur {
                let Value::Adt { variant, fields, .. } = x else { continue };
                if variant != l.variant {
                    continue;
                }
                let scope: Vec<(String, Value)> = l
                    .binds
                    .iter()
                    .filter_map(|(p, f)| fields.iter().find(|(k, _)| k == f).map(|(_, y)| (p.clone(), y.clone())))
                    .collect();
                let saved = std::mem::replace(&mut self.scopes, vec![scope]);
                let r = self.eval(req);
                self.scopes = saved;
                self.auth.clear();
                if !matches!(r?, Value::Bool(true)) {
                    return Ok(Some(l.tool.clone()));
                }
            }
        }
        Ok(None)
    }

    fn call_with_site(&mut self, callee: &Ident, args: &[Expr], site: ath_syntax::Span) -> R<Value> {
        if self.tools.contains_key(callee.name.as_str()) {
            let mut vals = Vec::new();
            for a in args {
                vals.push(self.eval(a)?);
            }
            let t = self.tools[callee.name.as_str()];
            self.call_site = Some(site);
            return self.call_tool(t, vals);
        }
        self.call(callee, args)
    }

    fn call(&mut self, callee: &Ident, args: &[Expr]) -> R<Value> {
        match callee.name.as_str() {
            "fit" => {
                let v = self.eval(&args[0])?;
                let n = match args[1].kind {
                    ExprKind::Int(n) => n.max(0) as usize,
                    _ => 0,
                };
                let Value::Text(s) = v else { return Err(rt("R0103", "`fit` sobre valor não textual").into()) };
                return Ok(Value::Text(s.chars().take(n * 4).collect()));
            }
            "text" => {
                let Value::Int(n) = self.eval(&args[0])? else {
                    return Err(rt("R0103", "`text` sobre valor que não é inteiro").into());
                };
                return Ok(Value::Text(n.to_string()));
            }
            "join" => {
                let Value::List(items) = self.eval(&args[0])? else {
                    return Err(rt("R0103", "`join` sobre valor que não é lista").into());
                };
                let Value::Text(sep) = self.eval(&args[1])? else {
                    return Err(rt("R0103", "`join` com separador não textual").into());
                };
                let mut parts = Vec::with_capacity(items.len());
                for x in items {
                    match x {
                        Value::Text(t) => parts.push(t),
                        _ => return Err(rt("R0103", "`join` sobre lista que não é de textos").into()),
                    }
                }
                return Ok(Value::Text(parts.join(&sep)));
            }
            "contains" => {
                let (Value::Text(t), Value::Text(p)) = (self.eval(&args[0])?, self.eval(&args[1])?) else {
                    return Err(rt("R0103", "`contains` sobre valor não textual").into());
                };
                return Ok(Value::Bool(t.contains(p.as_str())));
            }
            "lower" | "ascii_letters" | "ascii_digits" => {
                let Value::Text(t) = self.eval(&args[0])? else {
                    return Err(rt("R0103", format!("`{}` sobre valor não textual", callee.name)).into());
                };
                return Ok(match callee.name.as_str() {
                    "lower" => Value::Text(t.to_ascii_lowercase()),
                    "ascii_letters" => Value::Int(t.chars().filter(char::is_ascii_alphabetic).count() as i64),
                    _ => Value::Int(t.chars().filter(char::is_ascii_digit).count() as i64),
                });
            }
            "len" => {
                return match self.eval(&args[0])? {
                    Value::List(items) => Ok(Value::Int(items.len() as i64)),
                    // Caracteres (escalares Unicode), a mesma unidade de `Text[..n]`.
                    Value::Text(t) => Ok(Value::Int(t.chars().count() as i64)),
                    _ => Err(rt("R0103", "`len` sobre valor que não é lista nem texto").into()),
                };
            }
            "sample" => {
                let Value::Draft(d) = self.eval(&args[0])? else {
                    return Err(rt("R0105", "`sample` sobre valor que não é rascunho").into());
                };
                let (v, _) = self.sample(&d, 1)?;
                return v.ok_or_else(|| rt("R0610", format!("saída do modelo fora do tipo `{}`", d.out)).into());
            }
            _ => {}
        }
        if let Some(t) = self.tools.get(callee.name.as_str()).copied() {
            let mut vals = Vec::new();
            for a in args {
                vals.push(self.eval(a)?);
            }
            return self.call_tool(t, vals);
        }
        if let Some(p) = self.policies.get(callee.name.as_str()).copied() {
            // **E7.1: a chamada direta.** Os N argumentos, avaliados da esquerda para a direita
            // (como em F: `prim "policy:N"` sobre todos), ligados aos N parâmetros, na ordem.
            let mut vals = Vec::new();
            for a in args {
                vals.push(self.eval(a)?);
            }
            return Ok(Value::Bool(self.apply_policy(p, vals)?));
        }
        Err(rt("R0108", format!("função `{}` desconhecida", callee.name)).into())
    }

    /// **`refine … by P`**: a política do plano decide sobre o valor proposto, o único argumento
    /// (o verificador exige um parâmetro, `E0024`).
    fn eval_policy_refine(&mut self, p: &'m PolicyDecl, v: Value) -> R<bool> {
        self.apply_policy(p, vec![v])
    }

    /// **`keeping … by Q`**: a política do elemento recebe o elemento e, se declara o segundo
    /// parâmetro, a lista dos que ela já aceitou neste plano (`E0437`). A forma vem do uso, não
    /// da aridade observada na chamada.
    fn eval_policy_keeping(&mut self, q: &'m PolicyDecl, x: Value, kept: &[Value]) -> R<bool> {
        let args = if q.params.len() == 2 { vec![x, Value::List(kept.to_vec())] } else { vec![x] };
        self.apply_policy(q, args)
    }

    /// **E7.1: o avaliador único das políticas.** Liga cada parâmetro ao argumento da mesma
    /// posição e avalia o corpo num escopo só com eles. Aridade diferente da declarada é erro de
    /// execução registrado (`R0110`), nunca pânico nem argumento descartado: o verificador já a
    /// recusa (`E0007`, `E0024`, `E0437`, `E0025`), e isto é a defesa do runtime.
    fn apply_policy(&mut self, p: &'m PolicyDecl, args: Vec<Value>) -> R<bool> {
        if p.params.is_empty() || args.len() != p.params.len() {
            return Err(rt(
                "R0110",
                format!(
                    "política `{}`: {} parâmetro(s) declarado(s), {} argumento(s) recebido(s)",
                    p.name.name,
                    p.params.len(),
                    args.len()
                ),
            )
            .into());
        }
        // **E7.1-R: a defesa contra recursão.** O verificador recusa política recursiva e cadeia mais
        // funda que o limite (`C0001`, `C0002`); um programa que chegue aqui sem ele para com erro
        // registrado em vez de estourar a pilha do processo. Dentro de `atomic`, é uma falha como
        // qualquer outra do corpo: a saga compensa o que foi aplicado.
        let name: &'m str = p.name.name.as_str();
        if self.policy_stack.contains(&name) {
            return Err(rt("R0111", format!("política `{name}` recursiva: já está em avaliação")).into());
        }
        if self.policy_stack.len() >= ath_codex::POLICY_DEPTH_MAX {
            return Err(rt(
                "R0112",
                format!("cadeia de políticas mais funda que {} níveis em `{name}`", ath_codex::POLICY_DEPTH_MAX),
            )
            .into());
        }
        // **Sprint 1: o combustível.** Cada decisão (a política mais externa) começa do zero; o
        // verificador recusa o grafo que passaria do limite (`C0003`), e aqui a contagem é a real.
        if self.policy_stack.is_empty() {
            self.policy_calls = 0;
        }
        self.policy_calls += 1;
        if self.policy_calls > ath_codex::POLICY_CALLS_MAX {
            return Err(rt(
                "R0113",
                format!("avaliação de políticas passou de {} chamadas em `{name}`", ath_codex::POLICY_CALLS_MAX),
            )
            .into());
        }
        let saved = std::mem::take(&mut self.scopes);
        self.scopes = vec![p.params.iter().map(|prm| prm.name.name.clone()).zip(args).collect()];
        self.policy_stack.push(name);
        let r = self.eval(&p.body);
        self.policy_stack.pop();
        self.scopes = saved;
        match r? {
            Value::Bool(b) => Ok(b),
            _ => Err(rt("R0109", "política não devolveu Bool").into()),
        }
    }

    /// **A fronteira de toda chamada (RC5).** Com WAL, grava o que a chamada devolveu ao
    /// programa (`ret`); na retomada, devolve do WAL o que já foi observado, sem tocar no mundo,
    /// e decide a operação interrompida pelo desfecho que a recuperação gravou (`resume.rs`).
    fn call_tool(&mut self, t: &'m ToolDecl, args: Vec<Value>) -> R<Value> {
        let name = t.name.name.clone();
        let key_n = args.iter().find_map(|v| if let Value::Key(k) = v { Some(*k) } else { None });
        let n = if key_n.is_none() {
            self.tool_seq += 1;
            Some(self.tool_seq)
        } else {
            None
        };
        if self.tape.is_none() {
            return self.call_tool_live(t, args);
        }
        let key = key_n.map(|k| format!("k{k}"));
        let ah = resume::args_hash(&args);
        let clear = |me: &mut Self| {
            me.committing = false;
            me.call_site = None;
        };
        if self.diverged.is_some() {
            clear(self);
            return Err(rt("R0650", "retomada divergente: nenhuma chamada sai depois da divergência").into());
        }
        let in_saga = !self.sagas.is_empty();
        let held = if in_saga { self.comp_reserve(t) } else { (0.0, 0.0) };
        if let Some(rs) = &self.resume {
            let rec = match (&key, n) {
                (Some(k), _) => rs.rets.get(k).cloned(),
                (None, Some(n)) => rs.seq_rets.get(&n).cloned(),
                _ => None,
            };
            let intent = key.as_ref().and_then(|k| rs.intents.get(k).cloned());
            let outcome = key.as_ref().and_then(|k| rs.outcome.get(k).cloned());
            let same = |d: &serde_json::Value| {
                d["tool"] == json!(name)
                    && (d["args"] == json!(ah)
                        || d["args"] == json!(args.iter().map(|v| v.to_json()).collect::<Vec<_>>()))
            };
            let what = key.clone().unwrap_or_else(|| format!("chamada {}", n.unwrap_or_default()));
            if let Some(rec) = rec {
                clear(self);
                if !same(&rec) {
                    return Err(self.diverge(format!(
                        "{what}: o WAL registra `{}` com outros argumentos; o programa pede `{name}`",
                        rec["tool"].as_str().unwrap_or("?")
                    )));
                }
                // a entrada observada antes da queda: o relógio e o medidor voltam ao que eram
                self.clock = rec["clock"].as_f64().unwrap_or(0.0).max(self.clock);
                // O relógio em µs avança pelo que a chamada avançou ao vivo (`dt_us`), não até o valor
                // absoluto da fita: eventos pulados na retomada (uma compensação já feita) não
                // avançam o relógio, e saltar até o absoluto punha a latência deles dentro do tempo
                // decorrido do `await` seguinte (quarta revisão da E4, R4-A1). Recalcular do relógio
                // em `f64` refazia o arredondamento do A1' (terceira revisão, R3-A1). O relógio em µs
                // só é usado por diferenças, no `await`. Fita sem `dt_us`: o valor da fita, e, sem
                // ele (anterior a 29/11), o cálculo antigo; o `await` depois dessas retomadas pode
                // avaliar a condição um número diferente de vezes (seção 4 de `docs/CICLO-2.md`)
                // `dt_us` presente tem de ser um inteiro ≥ 0: um valor inválido caía em silêncio no
                // salto absoluto do R4-A1 (quinta revisão)
                if !rec["dt_us"].is_null() && !rec["dt_us"].as_i64().is_some_and(|d| d >= 0) {
                    return Err(self.diverge(format!("{what}: a fita registra `dt_us` inválido: {}", rec["dt_us"])));
                }
                self.ticks_us = match (rec["dt_us"].as_i64(), rec["ticks_us"].as_i64()) {
                    (Some(dt), _) => self.ticks_us.saturating_add(dt),
                    (None, Some(t)) => self.ticks_us.max(t),
                    (None, None) => self.ticks_us.max((self.clock * 1e6).round() as i64),
                };
                if let Some(m) = rec["meter"].as_array() {
                    // (só para cima: a fita nunca diminui o que a re-execução já contou)
                    self.meter.tok = m.first().and_then(|x| x.as_u64()).unwrap_or(0).max(self.meter.tok);
                    self.meter.usd = m.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0).max(self.meter.usd);
                    self.meter.wall = m.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0).max(self.meter.wall);
                }
                if rec["pushed"] == json!(true) && in_saga {
                    self.push_op(t, &args, held);
                }
                if let Some(rs) = self.resume.as_mut() {
                    rs.replayed += 1;
                }
                let r = &rec["r"];
                let val = |k: &str| resume::dec(&r[k]).unwrap_or(Value::Unit);
                let out: R<Value> = if !r["ok"].is_null() {
                    // RC5.1: o valor da fita passa pelo monitor de tipo como passou ao vivo
                    let v = as_unit(&t.ret, val("ok"));
                    let _ = self.host.raw();
                    match self.monitor(t, &v, true) {
                        Some(why) => Err(self.blamed(&name, &key, t, &why, "na fita")),
                        None => Ok(v),
                    }
                } else if let Some(e) = r["err"].as_array() {
                    Err(rt(e[0].as_str().unwrap_or("R0600"), e[1].as_str().unwrap_or_default()).into())
                } else if !r["abort"].is_null() {
                    // RC5.1: o desvio do tratador de `TimeoutUnknown`. Só existe para uma
                    // operação com chave num agente que tem o tratador, e o valor é do tipo que
                    // o tratador declara: é conferido contra ele, como seria ao vivo.
                    let handler =
                        self.agent.and_then(|a| a.handles.iter().find(|h| h.effect.name == "timeout_unknown"));
                    match (handler, key_n, resume::dec(&r["abort"])) {
                        (Some(h), Some(_), Some(v)) => match self.type_blame(&h.ret, &v.to_json(), true) {
                            None => Err(Unwind::Abort(as_unit(&h.ret, v))),
                            Some(why) => Err(rt(
                                "R0640",
                                format!(
                                    "`{name}`: o desvio do tratador gravado na fita está fora do tipo declarado `{}` ({why}); o valor não entrou no programa",
                                    h.ret.unlabeled().sig()
                                ),
                            )
                            .into()),
                        },
                        _ => Err(self.diverge(format!(
                            "{what}: a fita registra um desvio de tratador que esta chamada não pode produzir"
                        ))),
                    }
                } else {
                    // uma chamada só devolve valor, erro ou o desvio do tratador: qualquer outra
                    // variante na fita não veio de uma execução deste programa
                    Err(self.diverge(format!("{what}: a fita registra uma variante de retorno que não existe")))
                };
                let shown = match &out {
                    Ok(v) => v.show(),
                    Err(Unwind::Err(e)) => format!("{} {}", e.code, e.msg),
                    Err(_) => "desvio do tratador".into(),
                };
                self.journal.push(self.clock, "replayed", json!({ "tool": name, "key": key, "n": n }));
                self.line(
                    format!("↻ {name}({})", key.clone().unwrap_or_default()),
                    shown,
                    0.0,
                    Some((true, "do WAL".into())),
                );
                return out;
            }
            if let (Some(k), Some(intent)) = (key_n, intent) {
                // a operação que a queda interrompeu: a recuperação já a decidiu
                clear(self);
                if !same(&intent) {
                    return Err(self.diverge(format!(
                        "{what}: o WAL registra a intenção de `{}` com outros argumentos; o programa pede `{name}`",
                        intent["tool"].as_str().unwrap_or("?")
                    )));
                }
                let r: R<Value> = match outcome {
                    Some((s, d)) if s == "done" => {
                        let Some(v) = self
                            .resume
                            .as_ref()
                            .and_then(|rs| rs.values.get(&format!("k{k}")))
                            .and_then(|x| resume::dec(&x["value"]))
                        else {
                            return Err(self.diverge(format!(
                                "R0651 k{k}: o desfecho `done` não tem o valor na fita; a retomada não inventa resultados"
                            )));
                        };
                        let v = as_unit(&t.ret, v);
                        self.meter.settle(0, t.usd, 0.0);
                        if t.class == EffClass::Compensable && in_saga {
                            self.push_op(t, &args, held);
                        }
                        self.journal.push(
                            self.clock,
                            "resumed",
                            json!({ "tool": name, "key": key, "outcome": "done", "evidence": d["evidence"] }),
                        );
                        // RC5.1: o efeito aconteceu (e está contabilizado); o valor só entra no
                        // programa se habita o tipo. A culpa gravada ao vivo vale aqui, e o valor
                        // que veio da recuperação ou do recibo é conferido agora.
                        let recorded = self
                            .resume
                            .as_ref()
                            .and_then(|rs| rs.values.get(&format!("k{k}")))
                            .and_then(|x| x["blame"].as_str().map(String::from));
                        let _ = self.host.raw();
                        if let Some(why) = recorded.or_else(|| self.monitor(t, &v, true)) {
                            let e = self.blamed(&name, &key, t, &why, "no desfecho gravado");
                            let r: R<Value> = Err(e);
                            self.record_ret(&name, &key, n, &ah, &r, false);
                            return r;
                        }
                        self.line(
                            format!("↻ {name}(k{k})"),
                            v.show(),
                            0.0,
                            Some((true, format!("aplicada uma vez ({})", d["evidence"].as_str().unwrap_or("?")))),
                        );
                        Ok(v)
                    }
                    Some((s, d)) if s == "failed" => {
                        self.journal.push(
                            self.clock,
                            "resumed",
                            json!({ "tool": name, "key": key, "outcome": "failed", "evidence": d["evidence"] }),
                        );
                        let why = if d["evidence"] == "recovery:status" {
                            "o provedor respondeu que não aplicou, e a autorização daquela tentativa foi consumida"
                        } else {
                            "recusada pelo provedor"
                        };
                        Err(rt("R0600", format!("`{name}`: {why} (desfecho da recuperação)")).into())
                    }
                    Some(_) => {
                        // escalada: é o `TimeoutUnknown` da linguagem, e o tratador decide
                        if t.class == EffClass::Compensable && in_saga {
                            self.push_op(t, &args, held);
                        }
                        self.journal.push(
                            self.clock,
                            "timeout_unknown",
                            json!({ "tool": name, "key": key, "provider": t.provider.name(), "resumed": true }),
                        );
                        self.on_timeout(t, args.clone(), k)
                    }
                    None => Err(self.diverge(format!(
                        "R0651 k{k}: intenção em aberto sem desfecho; a retomada exige a recuperação antes"
                    ))),
                };
                self.record_ret(&name, &key, n, &ah, &r, false);
                return r;
            }
        }
        if let Some(rs) = self.resume.as_mut() {
            rs.live += 1;
        }
        // RC5.1: antes de um efeito sair, a âncora guarda a marca da fita (`tape_seal`)
        if key_n.is_some() {
            if let Err(e) = self.tape_seal() {
                self.committing = false;
                self.call_site = None;
                return Err(rt("L0005", e).into());
            }
        }
        let depth = self.sagas.last().map_or(0, |f| f.len());
        let t0 = self.ticks_us;
        let r = self.call_tool_live(t, args);
        let pushed = self.sagas.last().map_or(0, |f| f.len()) > depth;
        let dt = self.ticks_us - t0;
        self.record_ret_dt(&name, &key, n, &ah, &r, pushed, Some(dt));
        r
    }

    /// O monitor do tipo do resultado: `Some(motivo)` se o valor que o provedor devolveu não
    /// habita o tipo declarado. Cobre os tipos de dados que atravessam a fronteira (`Int`,
    /// `Bool`, `Text`, com os seus limites, e listas deles) e confere a resposta crua de um
    /// provedor real (`RemoteHost`, `bind`).
    ///
    /// `strict`: sem resposta crua, confere o valor convertido. É o caso de todo valor que
    /// chega ao programa **sem passar pelo provedor agora**: o que a retomada lê da fita e o
    /// que a recuperação gravou. Ao vivo (`strict = false`), só a resposta crua de um provedor
    /// real é conferida: o mundo simulado em memória não é um provedor.
    fn monitor(&mut self, t: &ToolDecl, out: &Value, strict: bool) -> Option<String> {
        if let Some(b) = self.host.provider_blame() {
            let _ = self.host.raw();
            return Some(b);
        }
        let raw = match (self.host.raw(), strict) {
            (Some(r), _) => r,
            (None, true) => out.to_json(),
            (None, false) => return None,
        };
        self.type_blame(&t.ret, &raw, strict)
    }

    /// `Some(motivo)` se `raw` não habita `ty`. Em modo estrito (a retomada), um tipo que esta
    /// conferência não cobre não é aceito às cegas: o valor não entra.
    fn type_blame(&self, ty: &TypeExpr, raw: &serde_json::Value, strict: bool) -> Option<String> {
        use ath_grammar::Shape;
        fn scalar(s: &Shape) -> bool {
            match s {
                Shape::Int { .. } | Shape::Bool | Shape::Text { .. } => true,
                Shape::List { elem, .. } => scalar(elem),
                _ => false,
            }
        }
        // (`Unit` não carrega valor: na retomada, o que a fita disser é descartado, `as_unit`)
        if ty.unlabeled().base_name() == "Unit" {
            return None;
        }
        match ath_grammar::shape_of(self.m, ty) {
            Ok(shape) if scalar(&shape) => {
                ath_grammar::check(&shape, &json!({ "value": raw })).err().map(|m| m.replace("`value`", "o resultado"))
            }
            _ => strict.then(|| "tipo que a retomada não sabe conferir".to_string()),
        }
    }

    /// **`keeping` (v1.0-RC7).** Deixa de fora, da lista `campo` do plano, os elementos que `q`
    /// recusa. Devolve o plano que resta e quantos saíram, ou `None` se a lista ficaria abaixo do
    /// mínimo do tipo (a amostra é recusada: o valor não sai do tipo). Um plano cuja variante não
    /// tem o campo passa inteiro.
    fn prune(&mut self, v: Value, k: &Keep, q: &'m PolicyDecl, attempt: u32) -> R<Option<(Value, Vec<Value>)>> {
        let Value::Adt { ty, variant, mut fields } = v else { return Ok(Some((v, Vec::new()))) };
        let field = k.field.name.as_str();
        let Some(pos) = fields.iter().position(|(n, x)| n == field && matches!(x, Value::List(_))) else {
            return Ok(Some((Value::Adt { ty, variant, fields }, Vec::new())));
        };
        let Value::List(items) = std::mem::replace(&mut fields[pos].1, Value::Unit) else { unreachable!() };
        let (mut kept, mut dropped) = (Vec::new(), Vec::new());
        let proposed = if k.all { items.clone() } else { Vec::new() };
        for x in items {
            // Em ordem. Um erro ao avaliar a política aborta o `refine`: nunca vira aceitação.
            if self.eval_policy_keeping(q, x.clone(), &kept)? {
                kept.push(x);
            } else {
                dropped.push(x);
            }
        }
        // `keeping all`: uma recusa basta para nada ficar; o que sai é a proposta inteira.
        if k.all && !dropped.is_empty() {
            kept.clear();
            dropped = proposed;
        }
        let min = self
            .m
            .items
            .iter()
            .find_map(|i| match i {
                Item::Type(t) if t.name.name == ty => t.variants.iter().find(|w| w.name.name == variant),
                _ => None,
            })
            .and_then(|w| w.fields.iter().find(|f| f.name.name == field))
            .and_then(|f| match f.ty.unlabeled() {
                TypeExpr::List { lo, .. } => Some(*lo as usize),
                _ => None,
            })
            .unwrap_or(0);
        if !dropped.is_empty() {
            self.journal.push(
                self.clock,
                "prune",
                json!({ "policy": k.policy.name, "field": field, "attempt": attempt, "kept": kept.len(),
                        "dropped": dropped.iter().map(Value::to_json).collect::<Vec<_>>() }),
            );
        }
        if kept.len() < min {
            self.journal.push(
                self.clock,
                "prune_underflow",
                json!({ "policy": k.policy.name, "field": field, "attempt": attempt, "kept": kept.len(), "min": min }),
            );
            return Ok(None);
        }
        fields[pos].1 = Value::List(kept);
        Ok(Some((Value::Adt { ty, variant, fields }, dropped)))
    }

    /// A culpa do provedor (`R0640`), num caminho que não é a chamada ao vivo.
    fn blamed(&mut self, name: &str, key: &Option<String>, t: &ToolDecl, why: &str, wher: &str) -> Unwind {
        self.journal.push(self.clock, "provider_blame", json!({ "tool": name, "key": key, "why": why, "where": wher }));
        rt(
            "R0640",
            format!(
                "`{name}`: valor fora do tipo declarado `{}` {wher} ({why}); o valor não entrou no programa",
                t.ret.unlabeled().sig()
            ),
        )
        .into()
    }

    /// Envenena a retomada: o programa pediu algo que o WAL não registra.
    fn diverge(&mut self, msg: String) -> Unwind {
        self.journal.push(self.clock, "diverged", json!({ "msg": msg }));
        self.diverged = Some(msg.clone());
        rt("R0650", format!("retomada divergente: {msg}")).into()
    }

    /// Grava no WAL o que a chamada devolveu ao programa, com o relógio e o medidor.
    fn record_ret(&mut self, tool: &str, key: &Option<String>, n: Option<u64>, ah: &str, r: &R<Value>, pushed: bool) {
        self.record_ret_dt(tool, key, n, ah, r, pushed, None)
    }

    /// `dt_us`: quanto a chamada avançou o relógio em µs ao vivo. A retomada avança o relógio por
    /// ele (quarta revisão da E4, R4-A1).
    #[allow(clippy::too_many_arguments)]
    fn record_ret_dt(
        &mut self,
        tool: &str,
        key: &Option<String>,
        n: Option<u64>,
        ah: &str,
        r: &R<Value>,
        pushed: bool,
        dt_us: Option<i64>,
    ) {
        if self.diverged.is_some() {
            return;
        }
        let body = match r {
            Ok(v) => resume::enc(v).map(|j| json!({ "ok": j })),
            Err(Unwind::Err(e)) => Some(json!({ "err": [e.code, e.msg] })),
            Err(Unwind::Abort(v)) => resume::enc(v).map(|j| json!({ "abort": j })),
            // (uma chamada não devolve `Ret` nem `Resume`: `on_timeout` os converte)
            Err(Unwind::Ret(_)) | Err(Unwind::Resume(_)) => None,
        };
        let Some(body) = body else { return };
        self.tlog(
            "ret",
            json!({ "key": key, "n": n, "tool": tool, "args": ah, "r": body, "clock": self.clock,
                    "ticks_us": self.ticks_us, "dt_us": dt_us,
                    "meter": [self.meter.tok, self.meter.usd, self.meter.wall], "pushed": pushed }),
        );
    }

    fn call_tool_live(&mut self, t: &'m ToolDecl, args: Vec<Value>) -> R<Value> {
        let committed = std::mem::replace(&mut self.committing, false);
        let site = self.call_site.take();
        let name = &t.name.name;
        // Defesa em profundidade: confere a capacidade de novo, em runtime.
        let held: BTreeSet<String> =
            args.iter().filter_map(|v| if let Value::Cap(c) = v { Some(c.clone()) } else { None }).flatten().collect();
        for eff in &t.effects {
            if !held.contains(&eff.name) {
                return Err(rt("R0502", format!("`{name}` exige capacidade para `{}`", eff.name)).into());
            }
        }
        if t.class == EffClass::Irrevocable && !committed {
            return Err(rt("R0301", format!("`{name}` é irrevocable e não veio de `commit`")).into());
        }
        // O contrato de autorização (`requires`): o monitor na fronteira do efeito. Avaliado
        // sobre os argumentos reais, antes da reserva e do host; falso, nada acontece no mundo.
        let mut claims: Vec<usize> = Vec::new();
        let mut auth_rows: Vec<serde_json::Value> = Vec::new();
        if let Some(req) = &t.requires {
            let saved = std::mem::take(&mut self.scopes);
            self.scopes = vec![t.params.iter().zip(&args).map(|(p, v)| (p.name.name.clone(), v.clone())).collect()];
            self.auth.clear();
            self.claim.clear();
            self.linear = false;
            let r = self.eval(req);
            self.scopes = saved;
            let discharged = site.is_some_and(|s| self.obligations.discharged(s));
            let claimed = std::mem::take(&mut self.claim);
            match r? {
                Value::Bool(true) => {
                    // a linha da relação confiável que ligou a operação; as concessões só são
                    // consumidas na seção crítica, junto com a intenção (mais abaixo)
                    auth_rows = std::mem::take(&mut self.auth);
                    claims = claimed;
                }
                // uma recusa que consultou as concessões é linear (a concessão não existe ou já
                // foi consumida), não um defeito da análise: a checagem no `refine` adianta a
                // recusa, e a fronteira do efeito continua sendo a que decide
                Value::Bool(false) if self.linear => {
                    self.journal.push(self.clock, "contract_refused", json!({ "tool": name, "linear": true }));
                    return Err(rt(
                        "R0632",
                        format!("`{name}`: nenhuma concessão livre desta execução autoriza estes argumentos"),
                    )
                    .into());
                }
                Value::Bool(false) if discharged => {
                    // a obrigação estava demonstrada: um `false` aqui é defeito da análise, não do plano
                    self.journal.push(self.clock, "contract_refused", json!({ "tool": name, "discharged": true }));
                    return Err(rt(
                        "R0631",
                        format!("obrigação de `{name}` descarregada e violada: defeito da análise"),
                    )
                    .into());
                }
                Value::Bool(false) => {
                    self.journal.push(self.clock, "contract_refused", json!({ "tool": name }));
                    return Err(rt("R0630", format!("o contrato `requires` de `{name}` recusou os argumentos")).into());
                }
                _ => return Err(rt("R0109", "contrato não devolveu Bool").into()),
            }
        }
        // **A cota (Sprint 1, `arx::quota`).** Depois do contrato, antes da reserva e do host: a
        // chamada que passaria de `n` na janela não acontece. Uma obrigação (compensação,
        // reconciliação) nunca é barrada por cota: desfazer não é raio de explosão.
        if let (Some((n, per)), false) = (t.quota, self.obligation) {
            let q = quota::Quota { n, per };
            let admitted = match &self.quotas {
                Some(l) => {
                    let now = self.now_unix + self.clock.max(0.0) as u64;
                    l.admit(name, q, now, &self.run_id).map_err(|e| rt("R0661", e))?
                }
                None => {
                    let now = self.clock.max(0.0) as u64;
                    let ok = q.used(self.quota_log.iter().filter(|(t, _)| t == name).map(|(_, t)| *t), now) < n;
                    if ok {
                        self.quota_log.push((name.to_string(), now));
                    }
                    ok
                }
            };
            if !admitted {
                self.journal.push(self.clock, "quota_refused", json!({ "tool": name, "n": n, "per": per }));
                let window = per.map(|w| format!(" a cada {w} s")).unwrap_or_else(|| " no total".into());
                return Err(rt("R0660", format!("`{name}`: cota esgotada ({n} chamada(s){window})")).into());
            }
        }
        // O que o medidor confere (`need` do modelo): o custo da chamada e, se ela vai entrar
        // num quadro de saga, o pior custo do seu compensador. Fora de saga não há o que compensar.
        let held = if self.sagas.is_empty() { (0.0, 0.0) } else { self.comp_reserve(t) };
        if !self.obligation {
            self.meter.reserve(0, t.usd + held.0, t.latency + held.1, name)?;
        }
        let shown: Vec<String> = args.iter().map(|v| v.show()).collect();
        let key_n = args.iter().find_map(|v| if let Value::Key(k) = v { Some(*k) } else { None });
        let key = key_n.map(|k| format!("k{k}"));
        // **A seção crítica da autorização (v1.0-RC2, `lean/Aletheia/Txn.lean`).** A ordem é
        // intenção → consumo → envio, sob a trava do registro de consumo:
        //   1. trava o registro e confere, relendo, que as concessões continuam livres;
        //   2. persiste a intenção no WAL, citando as concessões que ela vai consumir;
        //   3. persiste o consumo, citando a intenção; solta a trava;
        //   4. envia.
        // Em nenhum instante existe consumo sem intenção. Uma intenção sem consumo é, com
        // certeza, uma operação que não saiu do processo: a recuperação a fecha como não
        // enviada e a concessão continua livre.
        let walled = key_n.filter(|_| self.wal.is_some());
        if let Some(k) = walled {
            if let Some(w) = self.wal.as_mut() {
                w.nth += 1;
                let n = w.nth;
                w.ord.insert(k, n);
            }
            self.wcrash(wal::CrashPoint::Authorized, k);
        }
        // **RC4**: com autoridade temporal, a fronteira é o protocolo do ciclo de vida ancorado
        // (`lifecycle::lc_boundary`). Uma operação autorizada por concessão sem WAL ou sem o
        // protocolo não executa.
        if self.temporal && !claims.is_empty() {
            let Some(k) = walled.filter(|_| self.lc.is_some()) else {
                return Err(rt("R0639", lifecycle::R0639).into());
            };
            self.lc_boundary(name, t, &args, k, &claims)?;
            for &i in &claims {
                let g = &self.grants.grants[i];
                self.grants.spent.insert(g.id.clone());
                let mut row = json!({ "grant": g.id, "op": g.op, "args": g.args, "origin": g.origin, "run": g.run });
                if let Some(a) = self.grant_auth.get(i).and_then(|a| a.as_ref()) {
                    row["authority"] = json!(a);
                }
                auth_rows.push(row);
            }
        } else {
            let mut guard = match self.grants.begin(&claims) {
                Ok(g) => g,
                Err(grant::SpendError::Taken(id)) => {
                    self.journal.push(
                        self.clock,
                        "contract_refused",
                        json!({ "tool": name, "linear": true, "taken": id }),
                    );
                    return Err(rt(
                        "R0632",
                        format!(
                            "`{name}`: a concessão que autorizava estes argumentos foi consumida por outro executor"
                        ),
                    )
                    .into());
                }
                Err(grant::SpendError::Ledger(m)) => return Err(rt("R0633", m).into()),
            };
            // com autoridade que exige âncora, não há consumo sem ela
            if !claims.is_empty() && !self.grants.anchored() && self.authorities.iter().any(|a| a.anchored) {
                return Err(rt(
                    "R0637",
                    format!("`{name}`: a autoridade exige o registro de consumo ancorado e não há âncora (--anchor)"),
                )
                .into());
            }
            let ids: Vec<String> = claims.iter().map(|&i| self.grants.grants[i].id.clone()).collect();
            let mut intent_hash = None;
            if let Some(k) = walled {
                let sid = self.saga_ids.last().copied();
                let mut d = json!({ "key": format!("k{k}"), "tool": name, "provider": t.provider.name(),
                                    "obligation": "reconcile", "saga": sid,
                                    "args": args.iter().map(|v| v.to_json()).collect::<Vec<_>>() });
                // Λgent-01, A2: o instante anterior ao primeiro envio, só para a ferramenta cujo
                // contrato declara a janela de retenção da chave
                if let Some(at) = self.stamp(name, k) {
                    d["at"] = json!(at);
                }
                if !ids.is_empty() {
                    d["grants"] = json!(ids);
                }
                self.wlog("intent", d);
                intent_hash = self.wal.as_ref().and_then(|w| w.last_hash());
                self.wcrash(wal::CrashPoint::Logged, k);
            }
            let owner = grant::Owner {
                run: self.run_id.clone(),
                program: self.program.clone(),
                tool: name.to_string(),
                key: walled.map(|k| format!("k{k}")),
                intent: intent_hash,
                line: None,
            };
            let spend = self.grants.commit(&mut guard, &claims, owner);
            if let (Some(k), Some(h)) = (walled, &spend) {
                self.spend_of.insert(format!("k{k}"), h.clone());
                // o consumo está gravado; a âncora ainda não avançou
                self.wcrash(wal::CrashPoint::Spent, k);
            }
            // só depois de a âncora avançar o efeito pode sair: todo efeito enviado está ancorado
            if let Err(grant::SpendError::Ledger(m) | grant::SpendError::Taken(m)) = self.grants.seal(guard) {
                return Err(rt("R0633", m).into());
            }
            for &i in &claims {
                let g = &self.grants.grants[i];
                let mut row = json!({ "grant": g.id, "op": g.op, "args": g.args, "origin": g.origin, "run": g.run });
                if let Some(a) = self.grant_auth.get(i).and_then(|a| a.as_ref()) {
                    row["authority"] = json!(a);
                }
                auth_rows.push(row);
            }
        }
        if !auth_rows.is_empty() {
            self.journal.push(self.clock, "authorized", json!({ "tool": name, "by": auth_rows }));
        }
        if let Some(k) = walled {
            self.wcrash(wal::CrashPoint::Intent, k);
        }
        if let Some(k) = key_n {
            self.lc_final(k)?;
        }
        let t0 = self.clock;
        if let Some(k) = key_n {
            // (sem WAL, a intenção não foi gravada: o instante fica só na memória desta execução)
            self.stamp(name, k);
        }
        let hr = self.host.call(name, &args);
        if let Some(k) = key_n {
            self.wcrash(wal::CrashPoint::Sent, k);
        }
        let (out, lat, lat_ok) = match hr {
            // Latência não finita ou negativa vinda do host (quarta revisão da E4, BAIXA): o
            // relógio avança pelo contrato e a resposta é recusada depois de aplicada (R0701, o
            // `ack` do modelo), em vez de o NaN desligar o medidor ou o `await` não terminar
            Ok((out, lat)) if lat.is_finite() && lat >= 0.0 => (out, lat, true),
            Ok((out, _)) => (out, t.latency, false),
            // `Unreachable` na primeira tentativa: a requisição não saiu do processo, a operação
            // não aconteceu. A evidência registrada diz qual dos dois foi.
            Err(e @ (HostError::Failed(_) | HostError::Unreachable(_))) => {
                let via = if matches!(e, HostError::Unreachable(_)) { "unsent" } else { "reply" };
                let (HostError::Failed(m) | HostError::Unreachable(m)) = e else { unreachable!() };
                // Com chave, a recusa é um estado terminal da obrigação (`Failed`): fica no
                // journal, como `resolved` fica na reconciliação. Sem chave, nada muda.
                if let Some(k) = key_n {
                    self.wclose(k, "failed", via);
                    self.journal.push(
                        self.clock,
                        "tool_failed",
                        json!({ "tool": name, "key": format!("k{k}"), "error": m }),
                    );
                }
                return Err(rt("R0600", m).into());
            }
            Err(HostError::Timeout { elapsed }) => {
                // um `elapsed` não finito ou negativo do host conta como o contrato: NaN desligava
                // as reservas seguintes, e um valor negativo devolvia orçamento (quinta revisão)
                let elapsed = if elapsed.is_finite() && elapsed >= 0.0 { elapsed } else { t.latency };
                let q = self.advance(elapsed);
                self.meter.settle(0, t.usd, q);
                let Some(k) = key_n else {
                    // Sem chave não há consequência a reconciliar: o timeout é uma falha comum.
                    return Err(rt("R0601", format!("`{name}` sem resposta em {elapsed:.1} s")).into());
                };
                // Compensar é total sobre "aconteceu" e "não aconteceu": a operação em aberto entra na saga.
                if t.class == EffClass::Compensable {
                    self.push_op(t, &args, held);
                }
                let mut entry =
                    json!({ "tool": name, "key": format!("k{k}"), "provider": t.provider.name(), "elapsed": elapsed });
                if let Some(seen) = self.host.observed() {
                    entry["observed"] = seen;
                }
                self.journal.push(self.clock, "timeout_unknown", entry);
                self.events.push(Event {
                    t: t0,
                    dt: elapsed,
                    what: format!("{}{}({})", if committed { "commit " } else { "" }, name, shown.join(", ")),
                    detail: format!("sem resposta em {} s", format!("{elapsed:.1}").replace('.', ",")),
                    note: Some(format!("TimeoutUnknown: k{k} ↦ ? (o efeito pode ter acontecido)")),
                    verdict: None,
                });
                return self.on_timeout(t, args, k);
            }
        };
        // **RC5: o monitor do tipo na fronteira** (`lean/Aletheia/Boundary.lean`). O que o
        // provedor devolveu é conferido contra o tipo declarado da ferramenta; a contabilidade
        // do efeito (que aconteceu) segue normalmente, e o valor fora do tipo não entra no
        // programa: a chamada falha com a culpa atribuída ao provedor (`R0640`).
        let blame = self.monitor(t, &out, false);
        // RC5: o valor que o provedor devolveu vai para a fita antes de o desfecho ser fechado
        // no WAL: um `close done` sempre tem o seu valor
        // (com a culpa, se houver: a retomada que encontrar este desfecho falha como aqui)
        if let (Some(k), Some(v)) = (key_n, resume::enc(&out)) {
            self.tlog("value", json!({ "key": format!("k{k}"), "value": v, "blame": blame }));
        }
        let q = self.advance(lat);
        self.meter.settle(0, t.usd, q);
        if t.class == EffClass::Compensable {
            self.push_op(t, &args, held);
        }
        if let Some(k) = key_n {
            self.wclose(k, "done", "reply");
        }
        self.journal.push(
            self.clock,
            "tool",
            json!({
                "tool": name,
                "class": t.class.name(),
                "commit": committed,
                "key": key,
                "args": args.iter().map(|v| v.to_json()).collect::<Vec<_>>(),
                "result": out.to_json(),
                "latency": lat,
            }),
        );
        if let Some(why) = blame {
            self.journal.push(self.clock, "provider_blame", json!({ "tool": name, "key": key, "why": why }));
            self.line(
                format!("{name}({})", shown.join(", ")),
                format!("resultado fora do tipo `{}`", t.ret.unlabeled().sig()),
                lat,
                Some((false, format!("culpa do provedor: {why}"))),
            );
            // v1.0-RC9/RC10: o rótulo do servidor MCP que contradiz a declaração tem o seu código
            for code in ["R0649", "R0648"] {
                if let Some(m) = why.strip_prefix(&format!("{code}: ")) {
                    return Err(rt(code, format!("`{name}`: {m}; o valor não entrou no programa")).into());
                }
            }
            return Err(rt(
                "R0640",
                format!(
                    "`{name}`: o provedor devolveu um valor fora do tipo declarado `{}` ({why}); o valor não entrou no programa",
                    t.ret.unlabeled().sig()
                ),
            )
            .into());
        }
        let detail = match &out {
            Value::Text(s) if s.lines().count() > 1 => format!("{} linhas de texto", s.lines().count()),
            Value::Unit => "ok".into(),
            other => other.show(),
        };
        self.events.push(Event {
            t: t0,
            dt: lat,
            what: format!("{}{}({})", if committed { "commit " } else { "" }, name, shown.join(", ")),
            detail,
            note: None,
            verdict: None,
        });
        if !lat_ok || lat > t.latency + 1e-9 {
            self.journal.push(
                self.clock,
                "contract_breach",
                json!({ "tool": name, "declared": t.latency, "observed": if lat_ok { json!(lat) } else { json!("inválida") } }),
            );
            return Err(rt(
                "R0701",
                format!("ContractBreach: `{name}` levou {lat:.2} s; o contrato Δ declara {:.2} s", t.latency),
            )
            .into());
        }
        Ok(out)
    }

    /// Uma amostra do modelo: compila o tipo de saída em forma, reserva o pior custo sob Δ
    /// (com o teto de saída derivado do tipo), chama o provedor com essa forma, liquida o
    /// custo real e valida a saída contra o tipo. Saída fora do tipo vira amostra rejeitada.
    fn sample(&mut self, d: &Draft, attempt: u32) -> R<(Option<Value>, usize)> {
        let md = *self.models.get(d.model.as_str()).ok_or_else(|| rt("R0620", "modelo ausente"))?;
        let shape = ath_grammar::shape_of(self.m, &d.out_ty).map_err(|m| rt("R0622", m))?;
        let p = |k: &str| md.prop(k).unwrap_or(0.0);
        let max_out = p("max_out") as u64;
        let out_cap = ath_grammar::max_bytes(&shape).map_or(max_out, |b| b.min(max_out));
        // Modelos de raciocínio: o contrato Δ declara quantos tokens podem ir para o raciocínio.
        let reasoning = p("reasoning") as u64;
        let cap = out_cap + reasoning;
        // Entrada sob o contrato: prompt estimado + overhead declarado (template de chat e esquema).
        let overhead = p("overhead") as u64;
        let est_in = est_tokens(&d.prompt) + overhead;
        let cost = |tin: u64, tout: u64| tin as f64 * p("price_in") / 1e6 + tout as f64 * p("price_out") / 1e6;
        let time = |tout: u64| p("ttft") + tout as f64 * p("per_tok");
        let contract = json!({
            "id": md.meta("id"),
            "provider": md.meta("provider"),
            "version": md.meta("version"),
            "hash": self.contracts.get(&d.model),
            "overhead": overhead,
        });
        // **Sprint 1, a reserva sólida da entrada.** A estimativa de 4 caracteres por token não é
        // teto: texto adversário (Unicode raro, CJK) passa de um token por caractere. Um token
        // de um tokenizador de bytes cobre ao menos um byte, então os bytes do prompt são teto.
        // Com `strict_input`, a reserva é feita por eles: se o pior caso real não cabe no
        // saldo, a chamada não começa (`R0801`), em vez de o estouro ser descoberto na fatura.
        let res_in = if self.strict_input { (d.prompt.len() as u64 + overhead).max(est_in) } else { est_in };
        self.meter.reserve(res_in + cap, cost(res_in, cap), time(cap), &format!("infer {}", d.model))?;
        let req = Request { model: &d.model, prompt: &d.prompt, shape: &shape, max_tokens: out_cap, reasoning };
        let provider = self.provider.name();
        // RC5: a amostra é uma entrada do programa. Com WAL, é gravada quando chega; na
        // retomada, vem do WAL (conferida pelo modelo e pelo prompt) e o modelo não é chamado.
        self.infer_seq += 1;
        let nth = self.infer_seq;
        let ph = blake3::hash(d.prompt.as_bytes()).to_hex().to_string();
        if self.diverged.is_some() {
            return Err(rt("R0650", "retomada divergente: nenhuma chamada sai depois da divergência").into());
        }
        let rec = self.resume.as_ref().and_then(|rs| rs.inputs.get(&nth).cloned());
        let c = match rec {
            Some(rec) => {
                if rec["model"] != json!(d.model) || rec["prompt"] != json!(ph) {
                    return Err(self.diverge(format!(
                        "amostra {nth}: o WAL registra outro prompt para `{}`",
                        rec["model"].as_str().unwrap_or("?")
                    )));
                }
                if let Some(rs) = self.resume.as_mut() {
                    rs.replayed += 1;
                }
                let s = |k: &str| rec[k].as_str().map(String::from);
                Completion {
                    text: s("text").unwrap_or_default(),
                    tok_in: rec["tok_in"].as_u64(),
                    tok_out: rec["tok_out"].as_u64(),
                    tok_reasoning: rec["tok_reasoning"].as_u64(),
                    reasoning: s("reasoning"),
                    note: s("note"),
                    latency: rec["latency"].as_f64(),
                    queued: rec["queued"].as_f64().unwrap_or(0.0),
                    retries: rec["retries"].as_u64().unwrap_or(0) as u32,
                    request_id: s("request_id"),
                    finish_reason: s("finish_reason"),
                    served_model: s("served_model"),
                }
            }
            None => {
                let c = self.provider.complete(&req).map_err(|m| rt("R0621", m))?;
                if let Some(rs) = self.resume.as_mut() {
                    rs.live += 1;
                }
                self.tlog(
                    "input",
                    json!({ "n": nth, "model": d.model, "prompt": ph, "text": c.text, "tok_in": c.tok_in,
                            "tok_out": c.tok_out, "tok_reasoning": c.tok_reasoning, "reasoning": c.reasoning,
                            "note": c.note, "latency": c.latency, "queued": c.queued, "retries": c.retries,
                            "request_id": c.request_id, "finish_reason": c.finish_reason,
                            "served_model": c.served_model }),
                );
                c
            }
        };
        let tok_in = c.tok_in.unwrap_or(est_in);
        let mut text = c.text.clone();
        let mut tok_out = c.tok_out.unwrap_or_else(|| est_tokens(&text));
        if c.tok_out.is_none() && tok_out > out_cap {
            text = text.chars().take((out_cap * 4) as usize).collect();
            tok_out = out_cap;
        }
        // Contagens vêm do `usage` do servidor; sem ele (ex.: HTTP 400 `json_validate_failed`,
        // provedores locais), são estimadas a 4 caracteres por token, e o journal diz qual foi.
        let tok_source = if c.tok_in.is_some() && c.tok_out.is_some() { "server" } else { "estimate" };
        let usd = cost(tok_in, tok_out);
        let contract_wall = time(tok_out);
        // Tempo real quando o provedor é real (serviço + espera imposta por 429); contrato, quando simulado.
        let service = c.latency.unwrap_or(contract_wall);
        let wall = service + c.queued;
        let t0 = self.clock;
        // A chamada aconteceu: o consumo é liquidado antes de qualquer veredito sobre o contrato,
        // para que o `spent` do journal inclua também a amostra que o violou.
        let q = self.advance(wall);
        self.meter.settle(tok_in + tok_out, usd, q);
        // Deriva do contrato, em ordem: modelo servido ≠ contratado, tokens de saída acima do teto,
        // latência acima do contrato, entrada acima de prompt + overhead declarado.
        let served_drift = match (md.meta("id"), c.served_model.as_deref()) {
            (Some(want), Some(got)) if want != got => Some(got.to_string()),
            _ => None,
        };
        let breach = if let Some(got) = served_drift {
            Some((
                "R0704",
                format!(
                    "ContractBreach: o servidor serviu `{got}`; o contrato de `{}` é `{}`",
                    d.model,
                    md.contract_label().unwrap_or_default()
                ),
            ))
        } else if c.tok_out.is_some_and(|n| n > cap) {
            Some(("R0702", format!("ContractBreach: `{}` gerou {tok_out} tokens; o contrato admite {cap}", d.model)))
        } else if let Some(l) = c.latency.filter(|l| *l > contract_wall + 1e-9) {
            Some((
                "R0703",
                format!(
                    "ContractBreach: `{}` levou {l:.2} s para {tok_out} tokens; o contrato admite {contract_wall:.2} s",
                    d.model
                ),
            ))
        } else if (md.prop("overhead").is_some() || self.strict_input) && c.tok_in.is_some_and(|n| n > est_in) {
            Some((
                "R0705",
                format!(
                    "ContractBreach: `{}` recebeu {tok_in} tokens de entrada; o contrato admite {est_in} (prompt {} + overhead {overhead})",
                    d.model,
                    est_in - overhead
                ),
            ))
        } else {
            None
        };
        if let Some((code, msg)) = breach {
            self.journal.push(
                t0,
                "contract_breach",
                json!({
                    "code": code,
                    "model": d.model,
                    "contract": contract,
                    "served_model": c.served_model,
                    "tok_in_contract": est_in,
                    "attempt": attempt,
                    "declared_tokens": cap,
                    "observed_tokens": tok_out,
                    "tok_in": tok_in,
                    "tok_source": tok_source,
                    "declared_s": contract_wall,
                    "observed_s": c.latency,
                    "queued_s": c.queued,
                    "usd": usd,
                    "request_id": c.request_id,
                    "output": text,
                    "note": c.note,
                }),
            );
            return Err(rt(code, msg).into());
        }
        let parsed: Option<serde_json::Value> = serde_json::from_str(text.trim()).ok();
        let invalid = match &parsed {
            None if text.trim().is_empty() => {
                Some(format!("saída vazia (finish_reason: {})", c.finish_reason.as_deref().unwrap_or("?")))
            }
            None => Some("não é JSON".to_string()),
            Some(j) => ath_grammar::check(&shape, j).err(),
        };
        let decoded = match (&parsed, &invalid) {
            (Some(j), None) => Some(from_json(&shape, &j["value"])),
            _ => None,
        };
        let reasoning_text = c.reasoning.as_ref().map(|r| {
            let cut: String = r.chars().take(1200).collect();
            if r.chars().count() > 1200 {
                format!("{cut}…")
            } else {
                cut
            }
        });
        self.journal.push(
            self.clock,
            "infer",
            json!({
                "model": d.model,
                "provider": provider,
                "attempt": attempt,
                "prompt_hash": blake3::hash(d.prompt.as_bytes()).to_hex().to_string(),
                "contract": contract,
                "served_model": c.served_model,
                "tok_in_contract": est_in,
                "tok_in": tok_in,
                "tok_out": tok_out,
                "tok_reasoning": c.tok_reasoning,
                "tok_source": tok_source,
                "usd": usd,
                "latency_s": c.latency,
                "queued_s": c.queued,
                "retries": c.retries,
                "contract_s": contract_wall,
                "request_id": c.request_id,
                "finish_reason": c.finish_reason,
                "output": text,
                "reasoning": reasoning_text,
                "note": c.note,
                "invalid": invalid,
            }),
        );
        let shown = decoded.as_ref().map(|v| v.show()).unwrap_or_else(|| Value::Text(text.clone()).show());
        let measured = match c.latency {
            Some(l) => format!(", {} s medidos", format!("{l:.2}").replace('.', ",")),
            None => String::new(),
        };
        self.events.push(Event {
            t: t0,
            dt: wall,
            what: format!("infer {} · tentativa {attempt}", d.model),
            detail: format!(
                "→ {shown}  ({} tok{}, US$ {}{measured})",
                tok_in + tok_out,
                if tok_source == "estimate" { " estimados" } else { "" },
                format!("{usd:.4}").replace('.', ",")
            ),
            note: invalid.map(|m| format!("saída fora do tipo: {m}")).or(c.note),
            verdict: None,
        });
        Ok((decoded, self.events.len() - 1))
    }
}

/// **Ciclo 1, D9.** O texto citado (`quote(…)`) entra no prompt entre `<<<` e `>>>`. Os marcadores
/// estruturais do próprio runtime são trocados por sósias visuais dentro do dado: `<<<` → `‹‹‹`,
/// `>>>` → `›››` e, no início de linha, `###` (o marcador de seção do prompt) → `＃##`. Assim o dado
/// não fecha o bloco nem abre uma seção que imite o estado confiável. Cabeçalhos que o próprio
/// programa escreve dentro do texto citado (`## …`) não são tocados. Só a representação no prompt
/// muda; o valor usado pelo programa é o original. Idêntico a `_neutralize_quoted` (Python).
pub fn neutralize_quoted(val: &str) -> String {
    let val = val.replace("<<<", "‹‹‹").replace(">>>", "›››");
    val.split('\n')
        .map(|line| {
            let rest = line.trim_start_matches([' ', '\t']);
            match rest.strip_prefix("###") {
                Some(after) => format!("{}＃##{}", &line[..line.len() - rest.len()], after),
                None => line.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

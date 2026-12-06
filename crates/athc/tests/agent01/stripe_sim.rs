//! **Provedor local do Λgent-01 (fase A1): o contrato documentado da Stripe API v1, sem rede.**
//!
//! Não é a Stripe e não fala com ela. Reproduz, num processo de teste, os comportamentos da v1
//! que a fase A0 levantou na documentação (`docs/AGENT-01.md`), para que o agente seja exercitado
//! offline contra eles:
//!
//! * `Idempotency-Key` em todo `POST` (até 255 caracteres). A primeira resposta, código e corpo, é
//!   guardada **depois que a execução começa**, inclusive `402`, `400` de execução e `500`; o
//!   reenvio com a mesma chave a devolve com `Idempotent-Replayed: true`. Falha de validação, `429`
//!   e `409` não são guardados;
//! * parâmetros diferentes com a mesma chave: `400 idempotency_error`;
//! * a mesma chave com a primeira requisição ainda em execução: `409 idempotency_key_in_use`;
//! * um `500` guardado continua sendo a resposta de todo reenvio, tenha ou não havido efeito;
//! * a chave é retida por 24 h do relógio do provedor; depois é removida, e o reenvio **executa de
//!   novo**;
//! * não há consulta por chave. A listagem (`GET /v1/payment_intents?customer=`) reflete a escrita
//!   na hora, mas só filtra por cliente; a busca por metadados (`/search`) só enxerga o que foi
//!   escrito há mais de `search_lag` segundos;
//! * o identificador (`pi_…`, `re_…`) é gerado pelo provedor; o estorno exige esse identificador.
//!
//! **Dois modos.** `strict` é o contrato da v1: corpo `application/x-www-form-urlencoded`, com
//! `currency`, `confirm` e `payment_method` explícitos. O modo de ligação (padrão dos testes do
//! agente) aceita também JSON e completa esses três campos, porque o `bind` de hoje só envia JSON e
//! não envia constantes (lacuna L1). A idempotência, o `409`, o `500`, a janela e o estorno são os
//! mesmos nos dois modos.
//!
//! **Versão da API.** O provedor reproduz a documentação lida em 01/12/2026, sem versão fixada
//! (`ASSUMED`). Ele não conhece versão nenhuma: uma requisição com `Stripe-Version` é recusada
//! (`400 version_not_validated`). Passar nos testes daqui não valida versão alguma no sandbox.
//!
//! O relógio do provedor é do teste (`advance`): nada aqui espera 24 h de verdade. As falhas são
//! roteirizadas por rota e por número da chamada (`fault`).
//!
//! **Leituras por identificador (Λgent-01, A3).** `GET /v1/payment_intents/{id}`,
//! `GET /v1/charges/{id}` e `GET /v1/refunds/{id}` devolvem o objeto como está agora. A cobrança
//! concluída cria o objeto `charge` (`latest_charge`), com `amount_refunded` e `refunded`, que
//! os estornos atualizam (a documentação não diz se um estorno `pending` já conta em
//! `amount_refunded`; aqui conta desde a criação e sai se o estorno falhar). Os estados que mudam
//! depois (o cliente autentica, o estorno pendente conclui ou falha) são roteirizados pelo teste:
//! na hora (`set_status`) ou na `n`-ésima leitura do objeto (`status_on_read`). O campo
//! `amount_refunded` no objeto `payment_intent` é uma simplificação deste provedor (a v1 o tem só
//! na `charge`); o agente não o lê.
#![allow(dead_code)]

use serde_json::{json, Map, Value as Json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// O que os testes pressupõem do contrato: a fonte, e nenhuma versão da API.
pub const ASSUMED: (&str, Option<&str>) = ("documentação pública da Stripe API v1, lida em 2026-12-01", None);

/// A janela de retenção das chaves de idempotência da v1, em segundos.
pub const WINDOW: u64 = 24 * 3600;

/// Uma falha roteirizada: na `nth`-ésima chamada à rota (contada por rota, a partir de 1).
#[derive(Clone, Debug)]
pub enum Fault {
    /// a conexão cai antes de o provedor ler o pedido: nada executa, nada é guardado
    DropBefore,
    /// o provedor executa e guarda a resposta, e a conexão cai antes de respondê-la
    DropAfter,
    /// o provedor demora `ms` para começar a executar; nesse intervalo a chave está em execução
    /// (`409` para quem a reenviar); depois executa e guarda
    Slow(u64),
    /// o efeito acontece e a resposta guardada é `500`
    E500Applied,
    /// o efeito não acontece e a resposta guardada é `500`
    E500Clean,
    /// `503` antes de a execução começar: nada executa, nada é guardado
    Unavailable,
    /// `429`: nada executa, nada é guardado
    RateLimit,
    /// (estorno) o estorno é criado com `status: pending`
    Pending,
    /// uma recusa com este código antes de a execução começar (`401`, `403`, `409`): nada
    /// executa, nada é guardado
    Refuse(u16),
}

enum Idem {
    InFlight,
    Done { status: u16, body: String },
}

struct Entry {
    created: u64,
    print: String,
    state: Idem,
}

#[derive(Clone)]
struct Customer {
    description: String,
    /// `ok`, `decline` (402) ou `requires_action` (200, sem dinheiro movido)
    payment: String,
}

struct State {
    token: String,
    strict: bool,
    now: u64,
    seq: u64,
    customers: BTreeMap<String, Customer>,
    intents: BTreeMap<String, Json>,
    refunds: BTreeMap<String, Json>,
    /// (A3) as cobranças concluídas, pelo identificador `ch_…`
    charges: BTreeMap<String, Json>,
    /// (A3) quantas vezes cada objeto foi lido por identificador
    reads: BTreeMap<String, u64>,
    /// (A3) mudanças de estado roteirizadas: (objeto, na `n`-ésima leitura, estado novo)
    on_read: Vec<(String, u64, String)>,
    idem: BTreeMap<String, Entry>,
    faults: Vec<(String, u64, Fault)>,
    calls: BTreeMap<String, u64>,
    log: Vec<Json>,
    search_lag: u64,
    stock: BTreeMap<String, bool>,
}

/// O provedor de um teste: escuta em `addr` (loopback) e guarda o estado em memória.
#[derive(Clone)]
pub struct Sim {
    pub addr: String,
    st: Arc<Mutex<State>>,
}

struct Req {
    method: String,
    path: String,
    query: BTreeMap<String, String>,
    key: Option<String>,
    auth: Option<String>,
    ctype: String,
    body: Vec<u8>,
}

struct Resp {
    status: u16,
    body: Json,
    replayed: bool,
    /// a conexão cai sem resposta
    drop: bool,
}

fn resp(status: u16, body: Json) -> Resp {
    Resp { status, body, replayed: false, drop: false }
}

fn error(status: u16, kind: &str, code: &str, message: &str) -> Resp {
    resp(status, json!({ "error": { "type": kind, "code": code, "message": message } }))
}

fn pct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() && s.is_char_boundary(i + 1) && s.is_char_boundary(i + 3) => {
                match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Os pares de um corpo `application/x-www-form-urlencoded`, com as chaves como a v1 as escreve
/// (`metadata[order]`, `automatic_payment_methods[allow_redirects]`).
fn form(body: &[u8]) -> BTreeMap<String, String> {
    String::from_utf8_lossy(body)
        .split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| kv.split_once('=').unwrap_or((kv, "")))
        .map(|(k, v)| (pct(k), pct(v)))
        .collect()
}

/// Um corpo JSON achatado na mesma forma: `{"metadata": {"order": "x"}}` vira `metadata[order]`.
fn flat(prefix: &str, v: &Json, out: &mut BTreeMap<String, String>) {
    match v {
        Json::Object(o) => {
            for (k, x) in o {
                let name = if prefix.is_empty() { k.clone() } else { format!("{prefix}[{k}]") };
                flat(&name, x, out);
            }
        }
        Json::String(s) => {
            out.insert(prefix.into(), s.clone());
        }
        other => {
            out.insert(prefix.into(), other.to_string());
        }
    }
}

const INTENT_PARAMS: [&str; 9] = [
    "amount",
    "currency",
    "customer",
    "description",
    "confirm",
    "payment_method",
    "off_session",
    "automatic_payment_methods[enabled]",
    "automatic_payment_methods[allow_redirects]",
];
const REFUND_PARAMS: [&str; 4] = ["payment_intent", "charge", "amount", "reason"];

impl State {
    fn id(&mut self, prefix: &str) -> String {
        self.seq += 1;
        format!("{prefix}_sim_{:06}", self.seq)
    }

    /// A falha roteirizada para esta chamada da rota, se houver (cada uma dispara uma vez).
    fn take_fault(&mut self, route: &str) -> Option<Fault> {
        let n = self.calls.entry(route.into()).or_insert(0);
        *n += 1;
        let n = *n;
        let i = self.faults.iter().position(|(r, nth, _)| r == route && *nth == n)?;
        Some(self.faults.remove(i).2)
    }

    /// Os parâmetros de um `POST`, ou a recusa de validação (que não é guardada sob a chave).
    fn params(&self, r: &Req, known: &[&str]) -> Result<BTreeMap<String, String>, Resp> {
        let json_body = r.ctype.starts_with("application/json");
        let p = if json_body {
            if self.strict {
                return Err(error(
                    400,
                    "invalid_request_error",
                    "invalid_content_type",
                    "a v1 recebe application/x-www-form-urlencoded",
                ));
            }
            let mut out = BTreeMap::new();
            match serde_json::from_slice::<Json>(&r.body) {
                Ok(doc @ Json::Object(_)) => flat("", &doc, &mut out),
                _ => return Err(error(400, "invalid_request_error", "invalid_body", "corpo ilegível")),
            }
            out
        } else {
            form(&r.body)
        };
        for k in p.keys() {
            if !known.contains(&k.as_str()) && !k.starts_with("metadata[") {
                return Err(error(
                    400,
                    "invalid_request_error",
                    "parameter_unknown",
                    &format!("parâmetro desconhecido: {k}"),
                ));
            }
        }
        Ok(p)
    }

    fn create_intent(&mut self, p: &BTreeMap<String, String>, apply: bool) -> Resp {
        let amount = p["amount"].parse::<i64>().unwrap_or(0);
        let customer = p.get("customer").cloned().unwrap_or_default();
        let Some(c) = self.customers.get(&customer).cloned() else {
            return error(400, "invalid_request_error", "resource_missing", &format!("No such customer: '{customer}'"));
        };
        if !apply {
            return error(500, "api_error", "internal", "erro interno; o resultado é indeterminado");
        }
        let id = self.id("pi");
        let confirm = p.get("confirm").is_some_and(|v| v == "true");
        let metadata: Map<String, Json> = p
            .iter()
            .filter_map(|(k, v)| {
                k.strip_prefix("metadata[").and_then(|k| k.strip_suffix(']')).map(|k| (k.to_string(), json!(v)))
            })
            .collect();
        let mut pi = json!({
            "id": id, "object": "payment_intent", "amount": amount, "amount_refunded": 0,
            "currency": p["currency"], "customer": customer, "description": p.get("description"),
            "created": self.now, "metadata": metadata, "latest_charge": Json::Null,
            "status": "requires_confirmation",
        });
        let out = if !confirm {
            resp(200, pi.clone())
        } else {
            match c.payment.as_str() {
                "decline" => {
                    pi["status"] = json!("requires_payment_method");
                    resp(
                        402,
                        json!({ "error": { "type": "card_error", "code": "card_declined",
                            "message": "Your card was declined.", "payment_intent": pi.clone() } }),
                    )
                }
                "requires_action" => {
                    pi["status"] = json!("requires_action");
                    resp(200, pi.clone())
                }
                _ => {
                    pi["status"] = json!("succeeded");
                    let ch = self.id("ch");
                    self.new_charge(&ch, &pi);
                    pi["latest_charge"] = json!(ch);
                    resp(200, pi.clone())
                }
            }
        };
        self.intents.insert(id, pi);
        out
    }

    fn create_refund(&mut self, p: &BTreeMap<String, String>, apply: bool, pending: bool) -> Resp {
        let pid = match (p.get("payment_intent"), p.get("charge")) {
            (Some(pi), _) => Some(pi.clone()),
            (None, Some(ch)) => self
                .intents
                .values()
                .find(|i| i["latest_charge"] == json!(ch))
                .map(|i| i["id"].as_str().unwrap().to_string()),
            _ => None,
        };
        let Some(pi) = pid.as_ref().and_then(|id| self.intents.get(id)).cloned() else {
            return error(404, "invalid_request_error", "resource_missing", "No such payment_intent");
        };
        if pi["status"] != "succeeded" {
            return error(
                400,
                "invalid_request_error",
                "payment_intent_unexpected_state",
                "This PaymentIntent does not have a successful charge to refund.",
            );
        }
        let left = pi["amount"].as_i64().unwrap() - pi["amount_refunded"].as_i64().unwrap();
        if left == 0 {
            return error(
                400,
                "invalid_request_error",
                "charge_already_refunded",
                "The charge has already been refunded.",
            );
        }
        let amount = match p.get("amount") {
            Some(a) => a.parse::<i64>().unwrap_or(0),
            None => left,
        };
        if amount <= 0 || amount > left {
            return error(
                400,
                "invalid_request_error",
                "amount_too_large",
                "Refund amount is greater than the unrefunded amount.",
            );
        }
        if !apply {
            return error(500, "api_error", "internal", "erro interno; o resultado é indeterminado");
        }
        let id = self.id("re");
        let pid = pid.unwrap();
        let re = json!({
            "id": id, "object": "refund", "amount": amount, "payment_intent": pid,
            "charge": pi["latest_charge"], "created": self.now,
            "status": if pending { "pending" } else { "succeeded" },
        });
        self.intents.get_mut(&pid).unwrap()["amount_refunded"] =
            json!(pi["amount_refunded"].as_i64().unwrap() + amount);
        self.refund_on_charge(pi["latest_charge"].as_str().unwrap_or_default(), amount);
        self.refunds.insert(id, re.clone());
        resp(200, re)
    }

    /// (A3) O objeto `charge` de uma cobrança concluída.
    fn new_charge(&mut self, ch: &str, pi: &Json) {
        self.charges.insert(
            ch.to_string(),
            json!({
                "id": ch, "object": "charge", "amount": pi["amount"], "amount_refunded": 0, "refunded": false,
                "currency": pi["currency"], "customer": pi["customer"], "payment_intent": pi["id"],
                "status": "succeeded", "created": self.now,
            }),
        );
    }

    /// (A3) Um estorno de `amount` (positivo) ou a volta de um estorno que falhou (negativo).
    fn refund_on_charge(&mut self, ch: &str, amount: i64) {
        if let Some(c) = self.charges.get_mut(ch) {
            let total = c["amount_refunded"].as_i64().unwrap_or(0) + amount;
            c["amount_refunded"] = json!(total);
            c["refunded"] = json!(total == c["amount"].as_i64().unwrap_or(-1));
        }
    }

    /// (A3) O estado de um objeto muda depois da criação, como no provedor: o cliente autentica
    /// (`requires_action` → `succeeded`, e nasce a `charge`) ou desiste (`canceled`); o estorno
    /// pendente conclui (`succeeded`) ou falha (`failed`, e o valor volta a contar como cobrado).
    fn apply_status(&mut self, id: &str, status: &str) {
        if let Some(pi) = self.intents.get(id).cloned() {
            let mut pi = pi;
            if status == "succeeded" && pi["status"] != "succeeded" {
                let ch = self.id("ch");
                self.new_charge(&ch, &pi);
                pi["latest_charge"] = json!(ch);
            }
            pi["status"] = json!(status);
            self.intents.insert(id.to_string(), pi);
        } else if let Some(re) = self.refunds.get(id).cloned() {
            let mut re = re;
            if status == "failed" && re["status"] != "failed" {
                let amount = re["amount"].as_i64().unwrap_or(0);
                let pid = re["payment_intent"].as_str().unwrap_or_default().to_string();
                if let Some(pi) = self.intents.get_mut(&pid) {
                    pi["amount_refunded"] = json!(pi["amount_refunded"].as_i64().unwrap_or(0) - amount);
                }
                self.refund_on_charge(re["charge"].as_str().unwrap_or_default(), -amount);
            }
            re["status"] = json!(status);
            self.refunds.insert(id.to_string(), re);
        } else {
            panic!("set_status: objeto desconhecido {id}");
        }
    }

    /// (A3) Conta a leitura de `id` e aplica a mudança roteirizada para esta leitura, se houver.
    fn count_read(&mut self, id: &str) {
        let n = self.reads.entry(id.to_string()).or_insert(0);
        *n += 1;
        let n = *n;
        let due: Vec<String> =
            self.on_read.iter().filter(|(o, k, _)| o == id && *k == n).map(|(_, _, s)| s.clone()).collect();
        self.on_read.retain(|(o, k, _)| !(o == id && *k == n));
        for s in due {
            self.apply_status(id, &s);
        }
    }

    fn read(&mut self, r: &Req) -> Resp {
        let segs: Vec<&str> = r.path.trim_matches('/').split('/').collect();
        if let ["v1", "payment_intents" | "refunds" | "charges", id] = segs.as_slice() {
            if !matches!(*id, "search") {
                self.count_read(id);
            }
        }
        match segs.as_slice() {
            ["v1", "customers", id] => match self.customers.get(&pct(id)) {
                Some(c) => resp(200, json!({ "id": pct(id), "object": "customer", "description": c.description })),
                None => error(404, "invalid_request_error", "resource_missing", "No such customer"),
            },
            // a busca: consistência eventual (só o que foi escrito há mais de `search_lag` s)
            ["v1", "payment_intents", "search"] => {
                let q = r.query.get("query").cloned().unwrap_or_default();
                let Some((k, v)) = q
                    .strip_prefix("metadata['")
                    .and_then(|x| x.split_once("']:'"))
                    .map(|(k, v)| (k, v.trim_end_matches('\'')))
                else {
                    return error(
                        400,
                        "invalid_request_error",
                        "search_query_invalid",
                        "consulta não suportada pelo provedor local",
                    );
                };
                let data: Vec<Json> = self
                    .intents
                    .values()
                    .filter(|i| {
                        i["metadata"][k] == json!(v) && i["created"].as_u64().unwrap() + self.search_lag <= self.now
                    })
                    .cloned()
                    .collect();
                resp(200, json!({ "object": "search_result", "data": data, "has_more": false }))
            }
            // a listagem: reflete a escrita na hora, mas só filtra por cliente
            ["v1", "payment_intents"] => {
                let c = r.query.get("customer");
                let mut data: Vec<Json> =
                    self.intents.values().filter(|i| c.is_none_or(|c| i["customer"] == json!(c))).cloned().collect();
                data.reverse();
                resp(200, json!({ "object": "list", "data": data, "has_more": false }))
            }
            ["v1", "payment_intents", id] => match self.intents.get(*id) {
                Some(i) => resp(200, i.clone()),
                None => error(404, "invalid_request_error", "resource_missing", "No such payment_intent"),
            },
            ["v1", "refunds"] => {
                let pi = r.query.get("payment_intent");
                let data: Vec<Json> = self
                    .refunds
                    .values()
                    .filter(|x| pi.is_none_or(|p| x["payment_intent"] == json!(p)))
                    .cloned()
                    .collect();
                resp(200, json!({ "object": "list", "data": data, "has_more": false }))
            }
            ["v1", "refunds", id] => match self.refunds.get(*id) {
                Some(x) => resp(200, x.clone()),
                None => error(404, "invalid_request_error", "resource_missing", "No such refund"),
            },
            ["v1", "charges", id] => match self.charges.get(*id) {
                Some(x) => resp(200, x.clone()),
                None => error(404, "invalid_request_error", "resource_missing", "No such charge"),
            },
            _ => error(404, "invalid_request_error", "url_invalid", "rota desconhecida"),
        }
    }
}

/// Um `POST` com efeito: a validação, a idempotência, a falha roteirizada e a execução.
fn write(st: &Mutex<State>, r: &Req, route: &str) -> (Resp, Option<String>, Json) {
    let mut s = st.lock().unwrap();
    let fault = s.take_fault(route);
    let tag = fault.as_ref().map(|f| format!("{f:?}"));
    if matches!(fault, Some(Fault::DropBefore)) {
        return (Resp { drop: true, ..resp(0, Json::Null) }, tag, Json::Null);
    }
    if r.key.as_ref().is_some_and(|k| k.len() > 255) {
        return (
            error(400, "invalid_request_error", "idempotency_key_too_long", "chave com mais de 255 caracteres"),
            tag,
            Json::Null,
        );
    }
    if matches!(fault, Some(Fault::RateLimit)) {
        return (error(429, "rate_limit_error", "rate_limit", "Too many requests"), tag, Json::Null);
    }
    if let Some(Fault::Refuse(code)) = fault {
        return (error(code, "invalid_request_error", "refused", "recusada antes de executar"), tag, Json::Null);
    }
    if matches!(fault, Some(Fault::Unavailable)) {
        return (
            error(503, "api_error", "unavailable", "serviço indisponível; a execução não começou"),
            tag,
            Json::Null,
        );
    }
    let intent = route == "POST /v1/payment_intents";
    let mut p = match s.params(r, if intent { &INTENT_PARAMS } else { &REFUND_PARAMS }) {
        Ok(p) => p,
        Err(e) => return (e, tag, Json::Null),
    };
    let shown = json!(p);
    // validação: não é execução, não é guardada sob a chave
    if intent {
        if !s.strict {
            // o modo de ligação completa o que o `bind` de hoje não envia (lacuna L1)
            p.entry("currency".into()).or_insert("brl".into());
            p.entry("confirm".into()).or_insert("true".into());
            p.entry("payment_method".into()).or_insert("pm_card_visa".into());
        }
        let bad = if p.get("amount").and_then(|a| a.parse::<i64>().ok()).is_none_or(|a| a < 50) {
            Some("amount")
        } else if !p.contains_key("currency") {
            Some("currency")
        } else if p.get("confirm").is_some_and(|c| c == "true") && !p.contains_key("payment_method") {
            Some("payment_method")
        } else {
            None
        };
        if let Some(param) = bad {
            return (
                error(
                    400,
                    "invalid_request_error",
                    "parameter_missing",
                    &format!("parâmetro ausente ou inválido: {param}"),
                ),
                tag,
                shown,
            );
        }
    } else if !p.contains_key("payment_intent") && !p.contains_key("charge") {
        return (
            error(400, "invalid_request_error", "parameter_missing", "informe payment_intent ou charge"),
            tag,
            shown,
        );
    }
    let print = format!("{route} {}", json!(p));
    if let Some(k) = &r.key {
        // a chave é retida por 24 h; depois, é como se nunca tivesse existido
        if s.idem.get(k).is_some_and(|e| s.now.saturating_sub(e.created) >= WINDOW) {
            s.idem.remove(k);
        }
        match s.idem.get(k) {
            Some(Entry { state: Idem::InFlight, .. }) => {
                return (
                    error(
                        409,
                        "idempotency_error",
                        "idempotency_key_in_use",
                        "outra requisição com esta chave está em execução",
                    ),
                    tag,
                    shown,
                );
            }
            Some(e) if e.print != print => {
                return (
                    error(
                        400,
                        "idempotency_error",
                        "idempotency_key_reused",
                        "a chave foi usada com outros parâmetros",
                    ),
                    tag,
                    shown,
                );
            }
            Some(Entry { state: Idem::Done { status, body }, .. }) => {
                let out = Resp { replayed: true, ..resp(*status, serde_json::from_str(body).unwrap()) };
                return (out, tag, shown);
            }
            None => {
                let now = s.now;
                s.idem.insert(k.clone(), Entry { created: now, print, state: Idem::InFlight });
            }
        }
    }
    if let Some(Fault::Slow(ms)) = fault {
        drop(s);
        std::thread::sleep(Duration::from_millis(ms));
        s = st.lock().unwrap();
    }
    let apply = !matches!(fault, Some(Fault::E500Clean));
    let mut out = if intent {
        s.create_intent(&p, apply)
    } else {
        s.create_refund(&p, apply, matches!(fault, Some(Fault::Pending)))
    };
    if matches!(fault, Some(Fault::E500Applied)) && out.status == 200 {
        out = error(500, "api_error", "internal", "erro interno; o resultado é indeterminado");
    }
    if let Some(e) = r.key.as_ref().and_then(|k| s.idem.get_mut(k)) {
        e.state = Idem::Done { status: out.status, body: out.body.to_string() };
    }
    out.drop = matches!(fault, Some(Fault::DropAfter));
    (out, tag, shown)
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        401 => "Unauthorized",
        402 => "Payment Required",
        404 => "Not Found",
        409 => "Conflict",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

fn serve(st: &Mutex<State>, stream: TcpStream) {
    let Ok(clone) = stream.try_clone() else { return };
    let mut rd = BufReader::new(clone);
    let mut stream = stream;
    let mut first = String::new();
    if rd.read_line(&mut first).is_err() {
        return;
    }
    let mut parts = first.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else { return };
    let (mut len, mut key, mut auth, mut ctype) = (0usize, None, None, String::new());
    let mut version: Option<String> = None;
    loop {
        let mut h = String::new();
        if rd.read_line(&mut h).is_err() || h.trim().is_empty() {
            break;
        }
        if let Some((n, v)) = h.split_once(':') {
            match n.trim().to_ascii_lowercase().as_str() {
                "content-length" => len = v.trim().parse().unwrap_or(0),
                "idempotency-key" => key = Some(v.trim().to_string()),
                "authorization" => auth = Some(v.trim().to_string()),
                "content-type" => ctype = v.trim().to_ascii_lowercase(),
                "stripe-version" => version = Some(v.trim().to_string()),
                _ => {}
            }
        }
    }
    let mut body = vec![0u8; len.min(1 << 20)];
    if rd.read_exact(&mut body).is_err() {
        return;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (pct(k), pct(v))).collect();
    let r = Req { method: method.into(), path: path.into(), query, key, auth, ctype, body };
    let route = format!("{} {}", r.method, r.path);
    // a loja (o estoque) não é a Stripe: outro serviço, sem credencial, no mesmo processo de teste
    if let Some(item) = r.path.strip_prefix("/stock/") {
        let ok = st.lock().unwrap().stock.get(&pct(item)).copied().unwrap_or(true);
        let b = json!({ "available": ok }).to_string();
        let _ = stream.write_all(
            format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len()).as_bytes(),
        );
        return;
    }
    let authorized = { r.auth.as_deref() == Some(&format!("Bearer {}", st.lock().unwrap().token)) };
    let (out, fault, params) = if !authorized {
        (error(401, "invalid_request_error", "api_key_invalid", "Invalid API Key provided"), None, Json::Null)
    } else if let Some(v) = &version {
        // o provedor local não conhece versão nenhuma da API: uma requisição que fixa uma versão
        // é recusada, para que nenhuma execução contra ele passe por validação daquela versão
        (
            error(
                400,
                "invalid_request_error",
                "version_not_validated",
                &format!("o provedor local não valida a versão {v}"),
            ),
            None,
            Json::Null,
        )
    } else if r.method == "POST" && matches!(r.path.as_str(), "/v1/payment_intents" | "/v1/refunds") {
        write(st, &r, &route)
    } else if r.method == "GET" {
        let mut s = st.lock().unwrap();
        (s.read(&r), None, Json::Null)
    } else {
        (error(404, "invalid_request_error", "url_invalid", "rota desconhecida"), None, Json::Null)
    };
    {
        let mut s = st.lock().unwrap();
        let (seq, now) = (s.log.len() + 1, s.now);
        let encoding = if r.ctype.starts_with("application/json") {
            "json"
        } else if r.ctype.contains("x-www-form-urlencoded") {
            "form"
        } else {
            "none"
        };
        s.log.push(json!({
            "seq": seq, "t": now, "method": r.method, "path": r.path, "key": r.key, "encoding": encoding,
            "params": params, "fault": fault,
            "status": if out.drop { Json::Null } else { json!(out.status) },
            "replayed": out.replayed,
            "id": out.body["id"].as_str().or(out.body["error"]["payment_intent"]["id"].as_str()),
            "code": out.body["error"]["code"],
        }));
    }
    if out.drop {
        // a conexão cai sem resposta
        let _ = stream.shutdown(std::net::Shutdown::Both);
        return;
    }
    let b = out.body.to_string();
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        out.status,
        reason(out.status),
        b.len()
    );
    if out.replayed {
        head.push_str("Idempotent-Replayed: true\r\n");
    }
    if out.status == 409 {
        head.push_str("Stripe-Should-Retry: true\r\n");
    }
    let _ = stream.write_all(format!("{head}\r\n{b}").as_bytes());
}

impl Sim {
    /// Sobe o provedor numa porta livre do loopback, com o cadastro de clientes de `seed`
    /// (`{"customers": {"cus_…": {"description": "…", "payment": "ok|decline|requires_action"}}}`).
    pub fn start(token: &str, seed: &Json) -> Sim {
        let customers = seed["customers"]
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, v)| {
                        let c = Customer {
                            description: v["description"].as_str().unwrap_or_default().into(),
                            payment: v["payment"].as_str().unwrap_or("ok").into(),
                        };
                        (k.clone(), c)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let st = Arc::new(Mutex::new(State {
            token: token.into(),
            strict: false,
            now: 1_800_000_000,
            seq: 0,
            customers,
            intents: BTreeMap::new(),
            refunds: BTreeMap::new(),
            charges: BTreeMap::new(),
            reads: BTreeMap::new(),
            on_read: Vec::new(),
            idem: BTreeMap::new(),
            faults: Vec::new(),
            calls: BTreeMap::new(),
            log: Vec::new(),
            search_lag: 60,
            stock: BTreeMap::new(),
        }));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let shared = st.clone();
        std::thread::spawn(move || {
            for stream in l.incoming().flatten() {
                let st = shared.clone();
                std::thread::spawn(move || serve(&st, stream));
            }
        });
        Sim { addr, st }
    }
    /// O contrato da v1 (`true`) ou o modo de ligação (`false`, o padrão).
    pub fn strict(&self, on: bool) {
        self.st.lock().unwrap().strict = on;
    }
    /// Avança o relógio do provedor.
    pub fn advance(&self, secs: u64) {
        self.st.lock().unwrap().now += secs;
    }
    /// A `nth`-ésima chamada à rota (`"POST /v1/payment_intents"`) sofre `f`.
    pub fn fault(&self, route: &str, nth: u64, f: Fault) {
        self.st.lock().unwrap().faults.push((route.into(), nth, f));
    }
    pub fn stock(&self, item: &str, available: bool) {
        self.st.lock().unwrap().stock.insert(item.into(), available);
    }
    pub fn note(&self, customer: &str, description: &str) {
        self.st.lock().unwrap().customers.get_mut(customer).unwrap().description = description.into();
    }
    pub fn intents(&self) -> Vec<Json> {
        self.st.lock().unwrap().intents.values().cloned().collect()
    }
    pub fn refunds(&self) -> Vec<Json> {
        self.st.lock().unwrap().refunds.values().cloned().collect()
    }
    /// (A3) As cobranças concluídas (objetos `charge`).
    pub fn charges(&self) -> Vec<Json> {
        self.st.lock().unwrap().charges.values().cloned().collect()
    }
    /// (A3) O estado de um `payment_intent` ou de um estorno muda agora.
    pub fn set_status(&self, id: &str, status: &str) {
        self.st.lock().unwrap().apply_status(id, status);
    }
    /// (A3) O estado muda na `nth`-ésima leitura do objeto por identificador (contada desde o
    /// início do provedor), antes de a resposta ser montada.
    pub fn status_on_read(&self, id: &str, nth: u64, status: &str) {
        self.st.lock().unwrap().on_read.push((id.into(), nth, status.into()));
    }
    /// (A3) Quantas vezes o objeto foi lido por identificador.
    pub fn reads_of(&self, id: &str) -> u64 {
        self.st.lock().unwrap().reads.get(id).copied().unwrap_or(0)
    }
    pub fn log(&self) -> Vec<Json> {
        self.st.lock().unwrap().log.clone()
    }
    /// As requisições de escrita (`POST`) que o provedor recebeu.
    pub fn posts(&self) -> Vec<Json> {
        self.log().into_iter().filter(|e| e["method"] == "POST").collect()
    }
    /// O dinheiro que saiu de `customer`: cobranças concluídas menos estornos, em centavos.
    pub fn net(&self, customer: &str) -> i64 {
        self.intents()
            .iter()
            .filter(|i| i["customer"] == json!(customer) && i["status"] == "succeeded")
            .map(|i| i["amount"].as_i64().unwrap() - i["amount_refunded"].as_i64().unwrap())
            .sum()
    }
    /// As cobranças concluídas de `customer`.
    pub fn charged(&self, customer: &str) -> usize {
        self.intents().iter().filter(|i| i["customer"] == json!(customer) && i["status"] == "succeeded").count()
    }
}

/// Uma resposta HTTP lida por um cliente de teste.
pub struct Reply {
    pub status: u16,
    pub replayed: bool,
    pub body: Json,
}

/// Um cliente HTTP mínimo, para os testes do contrato do provedor. `None`: a conexão caiu sem
/// resposta.
pub fn send(addr: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Option<Reply> {
    let mut s = TcpStream::connect(addr).ok()?;
    let mut req =
        format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (n, v) in headers {
        req.push_str(&format!("{n}: {v}\r\n"));
    }
    s.write_all(format!("{req}\r\n{body}").as_bytes()).ok()?;
    let mut all = String::new();
    let _ = s.read_to_string(&mut all);
    let (head, body) = all.split_once("\r\n\r\n")?;
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    Some(Reply {
        status,
        replayed: head.to_ascii_lowercase().contains("idempotent-replayed: true"),
        body: serde_json::from_str(body).unwrap_or(Json::Null),
    })
}

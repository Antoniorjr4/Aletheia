//! A **âncora** do registro de consumo (v1.0-RC3): um estado monotônico fora do disco do executor.
//!
//! Uma cadeia de hashes detecta alteração e perda **no meio** do registro; não detecta o
//! retrocesso integral (um prefixo íntegro é uma cadeia íntegra). Para isso é preciso um ponto
//! fixo que quem escreve no disco do executor não consiga fazer voltar. A âncora guarda, por
//! escopo (programa e execução), a **marca** do registro: quantos consumos existem e o hash do
//! último. Ela só sabe fazer duas coisas:
//!
//! * `read`: a marca atual;
//! * `advance(de, para)`: troca a marca **se** a atual é `de` (compare-and-swap). Nunca volta.
//!
//! O protocolo (`arx::grant`): o consumo é gravado no registro, depois a âncora avança, e só
//! então o efeito é enviado. Logo, **todo efeito enviado tem o seu consumo ancorado**, e um
//! registro que não chega à marca da âncora foi retrocedido (`L0002`); um que não passa por
//! ela foi bifurcado (`L0003`). O registro pode estar **um** consumo à frente da âncora (queda
//! entre a gravação e o avanço): esse consumo ainda não enviou nada, e a âncora é adiantada.
//!
//! **Modelo de confiança.** O adversário escreve no disco do executor (registro, WAL,
//! concessões, cópias de segurança restauradas). Não controla a âncora, nem a chave privada da
//! autoridade. A âncora é confiada para ser monotônica e durável; não é confiada para conceder:
//! ela não vê concessões, só hashes.

use serde_json::{json, Value as Json};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

pub const ZERO: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// A marca do registro: o número de consumos e o hash do último (`ZERO` para o registro vazio).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub seq: u64,
    pub head: String,
}

impl Mark {
    pub fn zero() -> Mark {
        Mark { seq: 0, head: ZERO.to_string() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnchorError {
    /// a âncora não respondeu: sem ela não se consome (falha fechado)
    Unreachable(String),
    /// a marca atual não é a esperada: outro executor avançou, ou o registro local não é o real
    Conflict(Mark),
}

impl std::fmt::Display for AnchorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnchorError::Unreachable(m) => write!(f, "a âncora não respondeu: {m}"),
            AnchorError::Conflict(m) => {
                write!(f, "a âncora está em {} consumo(s), cabeça #{}", m.seq, &m.head[..12.min(m.head.len())])
            }
        }
    }
}

pub trait Anchor: std::fmt::Debug {
    fn read(&mut self, scope: &str) -> Result<Mark, AnchorError>;
    /// Avança de `from` para `to`. Repetir um avanço já feito (resposta perdida) é sucesso.
    fn advance(&mut self, scope: &str, from: &Mark, to: &Mark) -> Result<(), AnchorError>;
}

/// O escopo de uma âncora: o programa (Codex) e a execução a que as concessões estão ligadas.
pub fn scope(program: &str, run: &str) -> String {
    blake3::hash(format!("aletheia/v1/anchor\n{program}\n{run}").as_bytes()).to_hex().to_string()
}

/// A âncora em memória: para testes de unidade e para o modelo (`Aletheia/Anchor.lean`).
#[derive(Debug, Default, Clone)]
pub struct MemAnchor {
    pub marks: std::collections::BTreeMap<String, Mark>,
    /// `Some(n)`: as próximas `n` chamadas falham como inalcançável
    pub down: u32,
}

impl Anchor for MemAnchor {
    fn read(&mut self, scope: &str) -> Result<Mark, AnchorError> {
        if self.down > 0 {
            self.down -= 1;
            return Err(AnchorError::Unreachable("fora do ar".into()));
        }
        Ok(self.marks.get(scope).cloned().unwrap_or_else(Mark::zero))
    }

    fn advance(&mut self, scope: &str, from: &Mark, to: &Mark) -> Result<(), AnchorError> {
        let cur = self.read(scope)?;
        if &cur == to {
            return Ok(());
        }
        if &cur != from || to.seq != from.seq + 1 {
            return Err(AnchorError::Conflict(cur));
        }
        self.marks.insert(scope.to_string(), to.clone());
        Ok(())
    }
}

/// **A resposta da âncora é de quem diz ser, para este pedido** (Sprint 1). O executor manda um
/// `nonce` aleatório; a âncora assina (`Ed25519`, tipo `anchor-reply`) o BLAKE3 do pedido inteiro
/// e da resposta. Um intermediário não fabrica um `ok`, e uma resposta antiga (de outro pedido,
/// de outra marca) não serve: o nonce não é o dela.
pub fn seal_payload(req: &Json, reply: &Json) -> String {
    blake3::hash(format!("{req}\n{reply}").as_bytes()).to_hex().to_string()
}

/// O selo que o serviço acrescenta à resposta (`seal`), se o pedido traz `nonce`.
pub fn seal(secret: &[u8; 32], req: &Json, reply: &mut Json) {
    if req["nonce"].is_string() && reply.is_object() {
        let sig = crate::sign::sign(secret, "anchor-reply", &seal_payload(req, reply));
        reply["seal"] = json!(sig);
    }
}

fn nonce() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).map_err(|e| format!("sem fonte de aleatoriedade: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Um pedido de uma linha à âncora. Com `key` (a chave pública da âncora), o pedido leva um
/// nonce e a resposta só é aceita com o selo dela sobre o par (`L0011`).
pub fn sealed_call(
    addr: &SocketAddr,
    timeout: Duration,
    mut req: Json,
    key: Option<&[u8; 32]>,
) -> Result<Json, String> {
    if key.is_some() {
        req["nonce"] = json!(nonce()?);
    }
    let un = |e: std::io::Error| e.to_string();
    let mut s = TcpStream::connect_timeout(addr, timeout).map_err(un)?;
    s.set_read_timeout(Some(timeout)).map_err(un)?;
    s.set_write_timeout(Some(timeout)).map_err(un)?;
    s.write_all(format!("{req}\n").as_bytes()).map_err(un)?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(un)?;
    let mut j: Json = serde_json::from_str(&line).map_err(|e| format!("resposta ilegível: {e}"))?;
    if let Some(k) = key {
        let sig = j.as_object_mut().and_then(|o| o.remove("seal"));
        let ok = sig
            .as_ref()
            .and_then(|v| v.as_str())
            .is_some_and(|sig| crate::sign::verify(k, "anchor-reply", &seal_payload(&req, &j), sig));
        if !ok {
            return Err("L0011: a resposta não tem o selo da âncora para este pedido".into());
        }
    }
    Ok(j)
}

/// **A testemunha de um recibo** (`arx::receipt`): uma leitura selada da marca do escopo, pedida
/// com o nonce dado, devolvida inteira (pedido, resposta, selo) para ser conferida depois, sem
/// rede. Com `key`, o selo é conferido já.
pub fn witness(addr: &str, timeout: f64, scope: &str, nonce: &str, key: Option<&[u8; 32]>) -> Result<Json, String> {
    let a = TcpAnchor::new(addr, timeout)?;
    let req = json!({ "op": "anchor", "do": "read", "scope": scope, "nonce": nonce });
    let un = |e: std::io::Error| format!("a âncora não respondeu: {e}");
    let mut s = TcpStream::connect_timeout(&a.addr, a.timeout).map_err(un)?;
    s.set_read_timeout(Some(a.timeout)).map_err(un)?;
    s.set_write_timeout(Some(a.timeout)).map_err(un)?;
    s.write_all(format!("{req}\n").as_bytes()).map_err(un)?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(un)?;
    let mut reply: Json = serde_json::from_str(&line).map_err(|e| format!("resposta ilegível: {e}"))?;
    let seal = reply
        .as_object_mut()
        .and_then(|o| o.remove("seal"))
        .filter(|v| v.is_string())
        .ok_or("L0011: a âncora não sela as respostas (inicie-a com uma chave)")?;
    if let Some(k) = key {
        if !crate::sign::verify(k, "anchor-reply", &seal_payload(&req, &reply), seal.as_str().unwrap_or_default()) {
            return Err("L0011: a resposta não tem o selo da âncora para este pedido".into());
        }
    }
    Ok(json!({ "req": req, "reply": reply, "seal": seal }))
}

/// A âncora num serviço (`ath-world serve`, operação `anchor`): uma linha JSON por conexão.
#[derive(Debug)]
pub struct TcpAnchor {
    addr: SocketAddr,
    timeout: Duration,
    key: Option<[u8; 32]>,
}

impl TcpAnchor {
    pub fn new(addr: &str, timeout: f64) -> Result<TcpAnchor, String> {
        let addr = addr
            .to_socket_addrs()
            .map_err(|e| format!("âncora `{addr}`: {e}"))?
            .next()
            .ok_or_else(|| format!("âncora `{addr}`: endereço sem destino"))?;
        Ok(TcpAnchor { addr, timeout: Duration::from_secs_f64(timeout.max(0.05)), key: None })
    }

    /// Exige o selo da âncora (a chave pública dela) em toda resposta.
    pub fn with_key(mut self, key: Option<[u8; 32]>) -> TcpAnchor {
        self.key = key;
        self
    }

    fn call(&self, req: Json) -> Result<Json, AnchorError> {
        let j = sealed_call(&self.addr, self.timeout, req, self.key.as_ref()).map_err(AnchorError::Unreachable)?;
        if j["ok"] == true || j["conflict"] == true {
            Ok(j)
        } else {
            Err(AnchorError::Unreachable(j["error"].as_str().unwrap_or("resposta sem `ok`").to_string()))
        }
    }
}

fn mark_of(j: &Json) -> Result<Mark, AnchorError> {
    match (j["seq"].as_u64(), j["head"].as_str()) {
        (Some(seq), Some(head)) => Ok(Mark { seq, head: head.to_string() }),
        _ => Err(AnchorError::Unreachable("resposta sem marca".into())),
    }
}

impl Anchor for TcpAnchor {
    fn read(&mut self, scope: &str) -> Result<Mark, AnchorError> {
        mark_of(&self.call(json!({ "op": "anchor", "do": "read", "scope": scope }))?)
    }

    fn advance(&mut self, scope: &str, from: &Mark, to: &Mark) -> Result<(), AnchorError> {
        let j = self.call(json!({ "op": "anchor", "do": "advance", "scope": scope,
                                  "from": { "seq": from.seq, "head": from.head },
                                  "to": { "seq": to.seq, "head": to.head } }))?;
        if j["conflict"] == true {
            return Err(AnchorError::Conflict(mark_of(&j)?));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_anchor_only_moves_forward_one_step_from_the_expected_mark() {
        let mut a = MemAnchor::default();
        let (m1, m2) = (Mark { seq: 1, head: "a".into() }, Mark { seq: 2, head: "b".into() });
        assert_eq!(a.read("s").unwrap(), Mark::zero());
        a.advance("s", &Mark::zero(), &m1).unwrap();
        // repetir é sucesso; voltar, pular ou partir de outra marca é conflito
        a.advance("s", &Mark::zero(), &m1).unwrap();
        assert_eq!(a.advance("s", &m1, &Mark::zero()), Err(AnchorError::Conflict(m1.clone())));
        assert_eq!(a.advance("s", &Mark::zero(), &m2), Err(AnchorError::Conflict(m1.clone())));
        assert_eq!(a.advance("s", &m1, &Mark { seq: 3, head: "c".into() }), Err(AnchorError::Conflict(m1.clone())));
        a.advance("s", &m1, &m2).unwrap();
        assert_eq!(a.read("s").unwrap(), m2);
        assert_eq!(a.read("outro").unwrap(), Mark::zero());
        assert_ne!(scope("p", "r1"), scope("p", "r2"));
        assert_ne!(scope("p1", "r"), scope("p2", "r"));
    }
    /// Um serviço de uma linha: responde a cada conexão com o que `f` devolve para o pedido.
    fn one_line_server(f: impl Fn(&Json) -> Json + Send + 'static) -> SocketAddr {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut line = String::new();
                BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
                let req: Json = serde_json::from_str(&line).unwrap();
                let mut s = s;
                let _ = s.write_all(format!("{}\n", f(&req)).as_bytes());
            }
        });
        addr
    }

    const SECRET: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";

    fn keys() -> ([u8; 32], [u8; 32]) {
        let sk = crate::sign::parse_secret(SECRET).unwrap();
        (sk, crate::sign::parse_public(&crate::sign::public_of(&sk)).unwrap())
    }

    /// A âncora que sela é aceita; quem responde `ok` sem a chave dela não é (o intermediário).
    #[test]
    fn a_reply_without_the_anchors_seal_is_refused() {
        let (sk, pk) = keys();
        let honest = one_line_server(move |req| {
            let mut j = json!({ "ok": true, "seq": 0, "head": ZERO });
            seal(&sk, req, &mut j);
            j
        });
        let mitm = one_line_server(|_| json!({ "ok": true, "seq": 0, "head": ZERO }));
        let other = crate::sign::parse_secret(&"11".repeat(32)).unwrap();
        let forged = one_line_server(move |req| {
            let mut j = json!({ "ok": true, "seq": 0, "head": ZERO });
            seal(&other, req, &mut j);
            j
        });
        let a = |addr: SocketAddr| TcpAnchor { addr, timeout: Duration::from_secs(2), key: Some(pk) };
        assert_eq!({ a(honest) }.read("s").unwrap(), Mark::zero());
        for bad in [mitm, forged] {
            match a(bad).read("s") {
                Err(AnchorError::Unreachable(m)) => assert!(m.starts_with("L0011"), "{m}"),
                x => panic!("aceitou uma resposta sem selo: {x:?}"),
            }
        }
        // sem chave configurada (perfil padrão), o protocolo é o da RC3
        let plain = TcpAnchor { addr: mitm, timeout: Duration::from_secs(2), key: None };
        let mut plain = plain;
        assert_eq!(plain.read("s").unwrap(), Mark::zero());
    }

    /// Uma resposta selada antiga (de quando a marca era zero) não serve para outro pedido: o
    /// nonce do pedido novo não é o dela. É o retrocesso por repetição.
    #[test]
    fn a_replayed_sealed_reply_is_refused() {
        let (sk, pk) = keys();
        let old_req = json!({ "op": "anchor", "do": "read", "scope": "s", "nonce": "00".repeat(16) });
        let mut old = json!({ "ok": true, "seq": 0, "head": ZERO });
        seal(&sk, &old_req, &mut old);
        assert!(old["seal"].is_string());
        let replay = one_line_server(move |_| old.clone());
        let mut a = TcpAnchor { addr: replay, timeout: Duration::from_secs(2), key: Some(pk) };
        match a.read("s") {
            Err(AnchorError::Unreachable(m)) => assert!(m.starts_with("L0011"), "{m}"),
            x => panic!("aceitou uma resposta repetida: {x:?}"),
        }
        // e o selo cobre a resposta: trocar a marca invalida
        let tamper = one_line_server(move |req| {
            let mut j = json!({ "ok": true, "seq": 3, "head": "a".repeat(64) });
            seal(&sk, req, &mut j);
            j["seq"] = json!(0);
            j
        });
        let mut a = TcpAnchor { addr: tamper, timeout: Duration::from_secs(2), key: Some(pk) };
        assert!(a.read("s").is_err());
    }
}

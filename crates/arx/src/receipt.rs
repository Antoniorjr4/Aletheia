//! **O recibo de execução** (Sprint 1): o que uma execução fez, assinado por quem a executou.
//!
//! A cadeia de hashes do journal detecta corrupção e alteração no meio; não é autenticada. Quem
//! escreve no disco do executor reescreve o journal inteiro, do começo, com uma cadeia íntegra.
//! O recibo fecha isso: fixa o programa (raiz do Codex), a execução, a cabeça e o tamanho do
//! journal e a lista dos efeitos, e é assinado (`Ed25519`, tipo `exec-receipt`) pela chave do
//! executor. Quem tem o recibo e a chave pública confere, sem rede, que o journal que tem na mão
//! é o daquela execução (`athc verify-receipt`).
//!
//! **A testemunha da âncora.** Com uma âncora que sela as respostas (`arx::anchor::seal`), o
//! recibo leva também uma leitura selada da marca do registro de consumo, pedida com um nonce
//! que é o resumo do corpo do recibo. A âncora não vê o recibo; mas o selo dela sobre esse nonce
//! mostra que ele existia quando ela respondeu, e qual era a marca do registro naquele instante.
//!
//! **O que o recibo não é.** Não é prova de que o executor é honesto: um executor com a chave
//! assina o que quiser. Ele liga um journal a uma chave e a um instante da âncora; a correção do
//! que o journal conta é das outras camadas (WAL, concessões, recibos do provedor).

use crate::anchor::seal_payload;
use crate::journal::Journal;
use crate::sign;
use serde_json::{json, Value as Json};

pub const KIND: &str = "exec-receipt";

/// Os efeitos de um journal: cada chamada de ferramenta, na ordem, com a chave se há.
pub fn effects(entries: &[Json]) -> Vec<Json> {
    entries
        .iter()
        .filter(|e| e["kind"] == "tool")
        .map(|e| {
            let d = &e["detail"];
            json!({ "seq": e["seq"], "tool": d["tool"], "key": d["key"] })
        })
        .collect()
}

/// O corpo do recibo de uma execução (ainda sem testemunha e sem assinatura).
pub fn body(program: &str, run: &str, journal: &Journal, wal_head: Option<&str>, version: &str) -> Json {
    json!({
        "v": 1,
        "program": program,
        "run": run,
        "journal": { "head": journal.head, "entries": journal.entries.len() },
        "wal": wal_head,
        "effects": effects(&journal.entries),
        "athc": version,
    })
}

/// O resumo de um corpo: o que a assinatura cobre e de onde sai o nonce da testemunha.
pub fn digest(body: &Json) -> String {
    blake3::hash(body.to_string().as_bytes()).to_hex().to_string()
}

/// O nonce com que a âncora é consultada: os 128 primeiros bits do resumo do corpo.
pub fn witness_nonce(body: &Json) -> String {
    digest(body)[..32].to_string()
}

/// Assina o recibo: o corpo e, se há, a testemunha da âncora.
pub fn sign(secret: &[u8; 32], body: Json, witness: Option<Json>) -> Json {
    let mut r = json!({ "body": body, "by": sign::public_of(secret) });
    if let Some(w) = witness {
        r["anchor"] = w;
    }
    let sig = sign::sign(secret, KIND, &digest(&json!({ "body": r["body"], "anchor": r["anchor"] })));
    r["sig"] = json!(sig);
    r
}

/// O que a conferência de um recibo estabeleceu.
#[derive(Debug, PartialEq, Eq)]
pub struct Verified {
    pub program: String,
    pub run: String,
    pub entries: usize,
    pub effects: usize,
    /// a marca do registro de consumo que a âncora atestou: `None` se o recibo não tem
    /// testemunha, `Some(None)` se tem e não foi conferida (sem a chave da âncora)
    pub anchored: Option<Option<u64>>,
}

/// Confere um recibo contra o journal, **sem rede**.
///
/// * a cadeia do journal é íntegra, e a cabeça, o tamanho e os efeitos são os do recibo;
/// * a assinatura é da chave `executor` sobre o corpo e a testemunha;
/// * com `anchor` (a chave pública da âncora), a testemunha é exigida: o selo é dela, o pedido
///   é uma leitura do escopo deste programa e desta execução, e o nonce é o resumo do corpo.
pub fn verify(
    receipt: &Json,
    entries: &[Json],
    executor: &[u8; 32],
    anchor: Option<&[u8; 32]>,
) -> Result<Verified, String> {
    let b = &receipt["body"];
    if b["v"] != 1 {
        return Err("versão de recibo desconhecida".into());
    }
    let sig = receipt["sig"].as_str().ok_or("recibo sem assinatura")?;
    let signed = digest(&json!({ "body": b, "anchor": receipt["anchor"] }));
    if !sign::verify(executor, KIND, &signed, sig) {
        return Err("a assinatura não é desta chave sobre este recibo".into());
    }
    if let Err(i) = Journal::verify(entries) {
        return Err(format!("o journal tem a cadeia quebrada na entrada {i}"));
    }
    let head = entries.last().and_then(|e| e["hash"].as_str()).unwrap_or(crate::journal::GENESIS);
    if b["journal"]["head"].as_str() != Some(head) || b["journal"]["entries"].as_u64() != Some(entries.len() as u64) {
        return Err("o journal não é o do recibo (cabeça ou tamanho diferentes)".into());
    }
    let fx = effects(entries);
    if b["effects"].as_array() != Some(&fx) {
        return Err("os efeitos do journal não são os do recibo".into());
    }
    let (program, run) = (b["program"].as_str().unwrap_or_default(), b["run"].as_str().unwrap_or_default());
    let w = &receipt["anchor"];
    let anchored = match (w.is_null(), anchor) {
        (true, Some(_)) => return Err("o recibo não tem a testemunha da âncora".into()),
        (true, None) => None,
        (false, None) => Some(None),
        (false, Some(k)) => {
            let (req, reply) = (&w["req"], &w["reply"]);
            let seal = w["seal"].as_str().ok_or("testemunha sem selo")?;
            if !sign::verify(k, "anchor-reply", &seal_payload(req, reply), seal) {
                return Err("o selo da testemunha não é desta âncora".into());
            }
            if req["nonce"].as_str() != Some(&witness_nonce(b)) {
                return Err("a testemunha da âncora é de outro recibo".into());
            }
            if req["op"] != "anchor"
                || req["do"] != "read"
                || req["scope"].as_str() != Some(&crate::anchor::scope(program, run))
                || reply["ok"] != true
            {
                return Err("a testemunha não é uma leitura da âncora para esta execução".into());
            }
            Some(Some(reply["seq"].as_u64().ok_or("testemunha sem marca")?))
        }
    };
    Ok(Verified { program: program.into(), run: run.into(), entries: entries.len(), effects: fx.len(), anchored })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";

    fn journal() -> Journal {
        let mut j = Journal::default();
        j.push(0.0, "start", json!({ "args": [] }));
        j.push(0.1, "tool", json!({ "tool": "pay", "key": "k1", "args": ["A", "10"] }));
        j.push(0.2, "end", json!({ "result": 1 }));
        j
    }

    fn pk(sk: &[u8; 32]) -> [u8; 32] {
        sign::parse_public(&sign::public_of(sk)).unwrap()
    }

    #[test]
    fn a_receipt_binds_the_journal_to_the_executors_key() {
        let sk = sign::parse_secret(SECRET).unwrap();
        let j = journal();
        let r = sign(&sk, body("p", "r1", &j, None, "t"), None);
        let v = verify(&r, &j.entries, &pk(&sk), None).unwrap();
        assert_eq!((v.entries, v.effects, v.anchored), (3, 1, None));
        // outra chave não confere
        let other = sign::parse_secret(&"11".repeat(32)).unwrap();
        assert!(verify(&r, &j.entries, &pk(&other), None).is_err());
        // um corpo alterado não confere
        let mut t = r.clone();
        t["body"]["run"] = json!("r2");
        assert!(verify(&t, &j.entries, &pk(&sk), None).is_err());
    }

    /// O ataque que a cadeia sozinha não vê: o journal reescrito do começo, com cadeia íntegra.
    #[test]
    fn a_consistently_rewritten_journal_does_not_match_the_receipt() {
        let sk = sign::parse_secret(SECRET).unwrap();
        let j = journal();
        let r = sign(&sk, body("p", "r1", &j, None, "t"), None);
        let mut forged = Journal::default();
        forged.push(0.0, "start", json!({ "args": [] }));
        forged.push(0.1, "tool", json!({ "tool": "pay", "key": "k1", "args": ["A", "1"] }));
        forged.push(0.2, "end", json!({ "result": 1 }));
        assert!(Journal::verify(&forged.entries).is_ok(), "a cadeia do journal forjado é íntegra");
        let e = verify(&r, &forged.entries, &pk(&sk), None).unwrap_err();
        assert!(e.contains("não é o do recibo"), "{e}");
        // e um journal truncado também não
        assert!(verify(&r, &j.entries[..2], &pk(&sk), None).is_err());
    }

    #[test]
    fn the_anchors_witness_is_bound_to_this_receipt_and_this_run() {
        let (sk, ak) = (sign::parse_secret(SECRET).unwrap(), sign::parse_secret(&"22".repeat(32)).unwrap());
        let j = journal();
        let b = body("p", "r1", &j, None, "t");
        let witness = |scope: String, nonce: String, key: &[u8; 32]| {
            let req = json!({ "op": "anchor", "do": "read", "scope": scope, "nonce": nonce });
            let mut reply = json!({ "ok": true, "seq": 2, "head": "a".repeat(64) });
            crate::anchor::seal(key, &req, &mut reply);
            let seal = reply.as_object_mut().unwrap().remove("seal").unwrap();
            json!({ "req": req, "reply": reply, "seal": seal })
        };
        let scope = crate::anchor::scope("p", "r1");
        let good = sign(&sk, b.clone(), Some(witness(scope.clone(), witness_nonce(&b), &ak)));
        let v = verify(&good, &j.entries, &pk(&sk), Some(&pk(&ak))).unwrap();
        assert_eq!(v.anchored, Some(Some(2)));
        assert_eq!(verify(&good, &j.entries, &pk(&sk), None).unwrap().anchored, Some(None));
        // a testemunha de outro recibo, de outra execução, ou selada por outra chave
        for w in [
            witness(scope.clone(), "00".repeat(16), &ak),
            witness(crate::anchor::scope("p", "r2"), witness_nonce(&b), &ak),
            witness(scope.clone(), witness_nonce(&b), &sk),
        ] {
            let r = sign(&sk, b.clone(), Some(w));
            assert!(verify(&r, &j.entries, &pk(&sk), Some(&pk(&ak))).is_err());
        }
        // exigida e ausente
        let bare = sign(&sk, b, None);
        assert!(verify(&bare, &j.entries, &pk(&sk), Some(&pk(&ak))).is_err());
    }
}

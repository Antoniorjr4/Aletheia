//! Utilidades dos testes: documentos canônicos a partir de JSON, a chave de **teste** do operador
//! (semente pública, sem valor de segredo) e o manifesto de referência assinado com ela.
#![allow(dead_code)]

use ath_cee::canonico::{self, Valor, ROTULO_MANIFESTO, ROTULO_REVOGACAO};
use ath_cee::catalogo::{Catalogo, TabelaPi};
use ath_cee::manifesto::{mensagem, Manifesto};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};

pub const RAIZ: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
pub const AGORA: i64 = 1_796_000_000;

pub fn valor(v: &Value) -> Valor {
    match v {
        Value::Bool(b) => Valor::Bool(*b),
        Value::Number(n) => Valor::Int(n.as_i64().expect("inteiro")),
        Value::String(s) => Valor::Texto(s.clone()),
        Value::Array(a) => Valor::Lista(a.iter().map(valor).collect()),
        Value::Object(o) => Valor::Objeto(o.iter().map(|(k, v)| (k.clone(), valor(v))).collect()),
        Value::Null => panic!("null"),
    }
}

pub fn bytes(v: &Value) -> Vec<u8> {
    canonico::serializa(&valor(v)).into_bytes()
}

/// A chave de teste do operador: semente fixa e pública.
pub fn operador(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}

pub fn publica(sk: &SigningKey) -> [u8; 32] {
    sk.verifying_key().to_bytes()
}

pub fn envelope(rotulo: &str, doc: &Value, sk: &SigningKey) -> Vec<u8> {
    let corpo = bytes(doc);
    let sig = sk.sign(&mensagem(rotulo, &corpo));
    let env = Valor::Objeto(vec![
        ("assinatura".into(), Valor::Texto(canonico::hex(&sig.to_bytes()))),
        ("documento".into(), valor(doc)),
    ]);
    canonico::serializa(&env).into_bytes()
}

pub fn k_ref() -> (Vec<u8>, Catalogo) {
    let b = std::fs::read(format!("{RAIZ}/cee/referencia/K.json")).unwrap();
    let k = Catalogo::le(&b).unwrap();
    (b, k)
}

pub fn pi_ref() -> (Vec<u8>, TabelaPi) {
    let b = std::fs::read(format!("{RAIZ}/cee/referencia/Pi.json")).unwrap();
    let p = TabelaPi::le(&b).unwrap();
    (b, p)
}

/// O documento de um manifesto sobre `k` e `pi`, com as ligações dadas.
pub fn doc_manifesto(
    k: &Catalogo,
    pi: &TabelaPi,
    sk: &SigningKey,
    seq: i64,
    ligacoes: Value,
    dominios: Value,
    modelos: Value,
) -> Value {
    json!({
        "fmt": ROTULO_MANIFESTO,
        "implantacao": "referencia-e7-2b",
        "seq": seq,
        "emitido_em": AGORA - 1000,
        "valido_ate": AGORA + 1000,
        "k": k.hash,
        "pi": pi.hash,
        "execucao": "certificado",
        "dominios": dominios,
        "ligacoes": ligacoes,
        "modelos": modelos,
        "chave": canonico::hex(&publica(sk)),
    })
}

pub fn dominios_ref() -> Value {
    json!({
        "stripe": "https://api.stripe.com:443",
        "shop": "https://shop.invalid:443",
        "bank": "https://bank.invalid:443",
        "github": "https://api.github.com:443",
    })
}

pub fn modelos_ref() -> Value {
    json!({
        "scripted:roteiro/local@agent01-a1": "https://modelo.invalid:443",
        "scripted:roteiro/local@rc1": "https://modelo.invalid:443",
        "scripted:roteiro/local@rc6": "https://modelo.invalid:443",
    })
}

/// O manifesto de referência de cada família de programas históricos.
pub fn ligacoes_ref(familia: &str) -> Value {
    match familia {
        "agent01" => json!({
            "stripe": {"dominio": "stripe", "credencial": "STRIPE_KEY"},
            "shop": {"dominio": "shop"},
        }),
        "rc5" => json!({ "bank_api": {"dominio": "bank", "credencial": "BANK_TOKEN"} }),
        "github" => json!({
            "github": {"dominio": "github", "credencial": "GH_TOKEN", "prefixo": "/repos/Antoniorjr4/aletheia-sandbox"},
        }),
        "github-probe" => json!({ "github": {"dominio": "github", "credencial": "GH_TOKEN"} }),
        _ => json!({}),
    }
}

pub fn manifesto(familia: &str) -> Manifesto {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let sk = operador(7);
    let d = doc_manifesto(&k, &pi, &sk, 1, ligacoes_ref(familia), dominios_ref(), modelos_ref());
    Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d, &sk), &publica(&sk), &k, &pi, AGORA).unwrap()
}

pub fn revogacao(sk: &SigningKey, n: i64, anterior: &str, revoga: &[&str], seq_min: i64) -> Vec<u8> {
    let d = json!({
        "fmt": ROTULO_REVOGACAO,
        "implantacao": "referencia-e7-2b",
        "n": n,
        "anterior": anterior,
        "revoga": revoga,
        "seq_min": seq_min,
        "chave": canonico::hex(&publica(sk)),
    });
    envelope(ROTULO_REVOGACAO, &d, sk)
}

/// Lê e confere um programa pelo verificador convencional; o juízo CEE-S só vem depois.
pub fn modulo(src: &str) -> ath_syntax::ast::Module {
    let m = ath_syntax::parse_module_all(src)
        .unwrap_or_else(|e| panic!("parse: {:?}", e.iter().map(|x| &x.msg).collect::<Vec<_>>()));
    let c = ath_check::check_module(&m);
    assert!(c.ok(), "o verificador convencional recusa: {:?}", c.diags.iter().map(|d| &d.code).collect::<Vec<_>>());
    m
}

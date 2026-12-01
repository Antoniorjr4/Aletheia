//! **A identidade externa das chaves de idempotência** (Ciclo 2, endurecimento da E2).
//!
//! Dentro do runtime, uma chave é o contador da cunhagem (`k{n}`): é o que o journal, o WAL e a
//! fita registram, e isso não muda. O que muda aqui é o que **sai para o provedor**.
//!
//! * [`KeyIds::Legacy`]: `{run}:k{n}`, para a operação e para a sua compensação. É o formato de
//!   toda execução anterior e continua sendo o padrão.
//! * [`KeyIds::Hmac`] (versão 1): `HMAC-SHA-256(s, m)` em hexadecimal, com `s` um segredo de 32
//!   bytes da execução e `m` a codificação canônica abaixo. O provedor não vê a execução nem o
//!   contador, e a compensação tem identidade própria.
//!
//! Codificação canônica de `m` (versão 1), sem ambiguidade de concatenação:
//!
//! ```text
//! "aletheia/keyid/v1" 0x00  papel 0x00  len(run) em u32 big-endian  run (UTF-8)  n em u64 big-endian
//! ```
//!
//! com `papel` = `op` (a operação, os seus reenvios e a sua consulta) ou `comp` (a compensação
//! dessa operação). A derivação é determinística: o reenvio, a consulta e a retomada depois de
//! queda recalculam a mesma identidade a partir do segredo, que fica no cabeçalho do WAL.
//!
//! **O que isto não é:** uma prova. Que o provedor não aprende o contador a partir da identidade
//! é uma hipótese operacional (o HMAC-SHA-256 é pseudoaleatório e o provedor não conhece o
//! segredo), fora da prova em Lean (`docs/CICLO-2.md`, seção 4).

use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};

/// A versão da derivação registrada no WAL.
pub const VERSION: u64 = 1;
const DOMAIN: &[u8] = b"aletheia/keyid/v1";

/// A quem a identidade pertence: à operação ou à compensação dela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Op,
    Comp,
}

impl Role {
    fn tag(self) -> &'static [u8] {
        match self {
            Role::Op => b"op",
            Role::Comp => b"comp",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum KeyIds {
    Legacy { run: String },
    Hmac { run: String, secret: [u8; 32] },
}

/// O segredo não aparece em `{:?}`.
impl std::fmt::Debug for KeyIds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyIds::Legacy { run } => write!(f, "Legacy {{ run: {run:?} }}"),
            KeyIds::Hmac { run, .. } => write!(f, "Hmac {{ run: {run:?}, secret: ‹oculto› }}"),
        }
    }
}

/// HMAC-SHA-256 (RFC 2104), conferido com os vetores da RFC 4231 nos testes.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// A mensagem canônica da versão 1.
pub fn message(run: &str, n: u64, role: Role) -> Vec<u8> {
    let mut m = Vec::with_capacity(DOMAIN.len() + run.len() + 24);
    m.extend_from_slice(DOMAIN);
    m.push(0);
    m.extend_from_slice(role.tag());
    m.push(0);
    m.extend_from_slice(&(run.len() as u32).to_be_bytes());
    m.extend_from_slice(run.as_bytes());
    m.extend_from_slice(&n.to_be_bytes());
    m
}

/// **Onde a derivação nova não vale** (decisão de 30/11): o motivo da recusa, ou `None`.
///
/// * `K0008`, autoridade temporal (o ciclo de vida ancorado da RC4): a âncora confere o recibo
///   assinado do provedor contra `{run}:{key}`, que ela calcula sozinha. Com a identidade
///   derivada ela não teria como calcular, e qualquer regra substituta mudaria essa garantia.
///   O bloqueio fica; a compatibilidade é uma etapa independente, e `lifecycle.rs` não muda.
/// * `K0009`, ferramentas ligadas por MCP: o caminho do marcador por MCP não tem validação
///   própria com a derivação nova, e a compensação por MCP não tem como citar a operação.
///
/// Quem inicia, retoma ou recupera uma execução confere isto **antes** de montar o host (ligar um
/// `bind` MCP já inicia o servidor) e antes de falar com a âncora.
pub fn refusal(m: &ath_syntax::ast::Module) -> Option<String> {
    use ath_syntax::ast::{Guarantee, Item};
    if m.items.iter().any(|i| matches!(i, Item::Authority(d) if d.guarantee() == Guarantee::Temporal)) {
        return Some(
            "K0008: a derivação `hmac` das identidades das chaves ainda não vale com o ciclo de vida ancorado \
             (autoridade temporal, RC4): a âncora confere o recibo contra `execução:kN`. Use a derivação legada; \
             nada foi enviado"
                .into(),
        );
    }
    if m.items.iter().any(|i| matches!(i, Item::Bind(b) if b.mcp.is_some())) {
        return Some(
            "K0009: a derivação `hmac` das identidades das chaves ainda não foi validada com ferramentas ligadas \
             por MCP; use a derivação legada. Nada foi enviado"
                .into(),
        );
    }
    None
}

/// O comprimento da execução entra na mensagem em 32 bits: um identificador de execução fora de
/// qualquer uso razoável é recusado, em vez de truncado.
pub const MAX_RUN: usize = 4096;

fn run_fits(run: &str) -> Result<(), String> {
    if run.len() > MAX_RUN {
        return Err(format!("K0007: identidade de execução com {} bytes (o limite é {MAX_RUN})", run.len()));
    }
    Ok(())
}

impl KeyIds {
    pub fn legacy(run: &str) -> KeyIds {
        KeyIds::Legacy { run: run.to_string() }
    }

    /// Uma derivação nova, com 32 bytes do gerador do sistema operacional. Se o gerador falha,
    /// não há execução: nenhum segredo fraco substitui o que faltou.
    pub fn fresh(run: &str) -> Result<KeyIds, String> {
        run_fits(run)?;
        let mut secret = [0u8; 32];
        getrandom::getrandom(&mut secret)
            .map_err(|e| format!("K0001: o gerador de aleatoriedade do sistema falhou ({e}); nada foi enviado"))?;
        Ok(KeyIds::Hmac { run: run.to_string(), secret })
    }

    pub fn with_secret(run: &str, secret: [u8; 32]) -> KeyIds {
        KeyIds::Hmac { run: run.to_string(), secret }
    }

    /// A derivação que o cabeçalho de um WAL registra. **Sem o campo `keyids`, é a legada**: uma
    /// execução começada antes do endurecimento continua com as identidades com que começou.
    /// Uma versão desconhecida, ou um segredo malformado, interrompe a retomada: recalcular com
    /// outra regra trocaria a identidade de uma operação pendente.
    pub fn from_head(head: &Json, run: &str) -> Result<KeyIds, String> {
        let k = &head["keyids"];
        if k.is_null() {
            return Ok(KeyIds::legacy(run));
        }
        match k["v"].as_u64() {
            Some(VERSION) => {}
            v => {
                return Err(format!(
                    "K0002: o WAL registra a derivação de chaves na versão {} e este executor conhece a {VERSION}; nada foi enviado",
                    v.map_or("ausente".into(), |v| v.to_string())
                ))
            }
        }
        run_fits(run)?;
        let secret = k["secret"].as_str().and_then(unhex).ok_or(
            "K0003: o segredo da derivação de chaves no WAL está ausente ou malformado; nada foi enviado".to_string(),
        )?;
        Ok(KeyIds::Hmac { run: run.to_string(), secret })
    }

    /// O que vai ao cabeçalho do WAL (`None` na legada: o cabeçalho fica byte a byte o de antes).
    pub fn head(&self) -> Option<Json> {
        match self {
            KeyIds::Legacy { .. } => None,
            KeyIds::Hmac { secret, .. } => Some(json!({ "v": VERSION, "secret": hex(secret) })),
        }
    }

    pub fn hardened(&self) -> bool {
        matches!(self, KeyIds::Hmac { .. })
    }

    /// A identidade de `k{n}` no fio. Na legada, a compensação usa a da operação, como sempre.
    pub fn wire(&self, n: u64, role: Role) -> String {
        match self {
            KeyIds::Legacy { run } => format!("{run}:k{n}"),
            KeyIds::Hmac { run, secret } => hex(&hmac_sha256(secret, &message(run, n, role))),
        }
    }

    /// A referência à operação que uma compensação leva ao provedor: só na derivação nova, em
    /// que a identidade da compensação já não é a da operação.
    pub fn compensates(&self, n: u64) -> Option<String> {
        self.hardened().then(|| self.wire(n, Role::Op))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    /// RFC 4231, casos 1, 2, 3, 4, 6 e 7 (o 6 e o 7 têm chave maior que o bloco).
    #[test]
    fn hmac_sha256_confere_com_a_rfc_4231() {
        let cases: [(Vec<u8>, Vec<u8>, &str); 6] = [
            (vec![0x0b; 20], b"Hi There".to_vec(), "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"),
            (
                b"Jefe".to_vec(),
                b"what do ya want for nothing?".to_vec(),
                "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
            ),
            (vec![0xaa; 20], vec![0xdd; 50], "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"),
            (
                h("0102030405060708090a0b0c0d0e0f10111213141516171819"),
                vec![0xcd; 50],
                "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
            ),
            (
                vec![0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
                "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
            ),
            (
                vec![0xaa; 131],
                b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.".to_vec(),
                "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
            ),
        ];
        for (k, m, want) in cases {
            assert_eq!(hex(&hmac_sha256(&k, &m)), want);
        }
    }

    #[test]
    fn a_legada_e_a_de_sempre() {
        let l = KeyIds::legacy("r");
        assert_eq!(l.wire(3, Role::Op), "r:k3");
        assert_eq!(l.wire(3, Role::Comp), "r:k3");
        assert_eq!(l.head(), None);
        assert_eq!(l.compensates(3), None);
        assert_eq!(KeyIds::from_head(&json!({ "run": "r" }), "r").unwrap(), l);
    }

    #[test]
    fn a_derivada_e_estavel_e_separa_os_dominios() {
        let a = KeyIds::with_secret("r", [7; 32]);
        let op = a.wire(1, Role::Op);
        assert_eq!(op, a.wire(1, Role::Op));
        assert_eq!(op.len(), 64);
        assert_ne!(op, a.wire(1, Role::Comp));
        assert_ne!(op, a.wire(2, Role::Op));
        assert_ne!(op, KeyIds::with_secret("s", [7; 32]).wire(1, Role::Op));
        assert_ne!(op, KeyIds::with_secret("r", [8; 32]).wire(1, Role::Op));
        assert!(!op.contains(':') && !op.contains('r') && !op.contains('k'));
        assert_eq!(a.compensates(1), Some(op));
    }

    /// Os mesmos vetores de `runtimes/python/tests/test_keyid.py`: as duas implementações são a
    /// mesma função.
    #[test]
    fn os_vetores_fixos_sao_os_do_python() {
        let mut s = [0u8; 32];
        for (i, b) in s.iter_mut().enumerate() {
            *b = i as u8;
        }
        let k = KeyIds::with_secret("exec-1", s);
        assert_eq!(k.wire(1, Role::Op), "e5d3025521a6c9980c40df98ab0bdadeeff5d9e7901ff3388eb2456e4f569cbc");
        assert_eq!(k.wire(1, Role::Comp), "33cc35072b2f66bba588474d5f20421dddec6c25d766fede3ee666cfd4924478");
        assert_eq!(
            KeyIds::with_secret("execução ✓", [0xff; 32]).wire(u64::MAX, Role::Comp),
            "8fb934c753410ffe4a31b45ace97bb1299304d3c158ebb101e959469ce61159c"
        );
    }

    #[test]
    fn o_cabecalho_volta_igual_e_o_malformado_para() {
        let a = KeyIds::fresh("r").unwrap();
        let head = json!({ "run": "r", "keyids": a.head().unwrap() });
        assert_eq!(KeyIds::from_head(&head, "r").unwrap(), a);
        assert!(!format!("{a:?}").contains(head["keyids"]["secret"].as_str().unwrap()));
        for bad in [
            json!({ "keyids": { "v": 2, "secret": "00".repeat(32) } }),
            json!({ "keyids": { "secret": "00".repeat(32) } }),
            json!({ "keyids": { "v": 1 } }),
            json!({ "keyids": { "v": 1, "secret": "zz" } }),
            json!({ "keyids": { "v": 1, "secret": "AA".repeat(32) } }),
            json!({ "keyids": "hmac" }),
        ] {
            assert!(KeyIds::from_head(&bad, "r").is_err(), "{bad}");
        }
        assert_ne!(KeyIds::fresh("r").unwrap(), a);
        assert!(KeyIds::fresh(&"x".repeat(MAX_RUN + 1)).is_err_and(|e| e.contains("K0007")));
    }
}

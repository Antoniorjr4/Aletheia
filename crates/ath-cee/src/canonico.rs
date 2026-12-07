//! JSON canônico restrito (RFC 8785, subconjunto) e hash com separação de domínio.
//!
//! O subconjunto aceito: objetos, listas, cadeias, inteiros e booleanos. Recusados: `null`,
//! números com fração ou expoente, inteiros fora de ±(2⁵³−1), chaves duplicadas, espaço fora das
//! cadeias e qualquer forma que não seja a canônica. A regra final é a do desenho: a
//! re-serialização canônica tem de ser **byte a byte** a entrada. Assim um documento tem uma única
//! representação, e o hash de um documento é o hash de seu conteúdo.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Os rótulos de domínio: um hash de um tipo de documento nunca vale como hash de outro.
pub const ROTULO_K: &str = "aletheia/cee/K/v1";
pub const ROTULO_PI: &str = "aletheia/cee/Pi/v1";
pub const ROTULO_MANIFESTO: &str = "aletheia/cee/manifesto/v1";
pub const ROTULO_REVOGACAO: &str = "aletheia/cee/revogacao/v1";
pub const ROTULO_DECISAO: &str = "aletheia/cee/decisao/v1";
/// E7.2c: o catálogo com descritor fechado de cada operação (campos, tipos, obrigatórios).
pub const ROTULO_K_V2: &str = "aletheia/cee/K/v2";
/// E7.2c: o manifesto com a política de execução (frescor da revogação, transporte, binário do
/// fluxo) e a autoridade de inferência por operação e modelo.
pub const ROTULO_MANIFESTO_V2: &str = "aletheia/cee/manifesto/v2";
/// E7.2c: a revogação com instante de emissão e próxima atualização (frescor).
pub const ROTULO_REVOGACAO_V2: &str = "aletheia/cee/revogacao/v2";
/// E7.2c: o resumo do registro canônico de uma requisição decidida pelo monitor.
pub const ROTULO_REQUISICAO: &str = "aletheia/cee/requisicao/v1";
/// E7.2c: o contexto de uma execução governada (execução, D, manifesto).
pub const ROTULO_CONTEXTO: &str = "aletheia/cee/contexto/v1";
/// E7.2c: o encadeamento do diário de decisões do monitor.
pub const ROTULO_DIARIO: &str = "aletheia/cee/diario/v1";
/// E7.2c: a soma de conferência do estado persistido do executor.
pub const ROTULO_ESTADO: &str = "aletheia/cee/estado/v1";

/// O maior inteiro representável sem perda num número IEEE 754 (o domínio do RFC 8785).
pub const INT_MAX: i64 = (1 << 53) - 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Valor {
    Bool(bool),
    Int(i64),
    Texto(String),
    Lista(Vec<Valor>),
    /// Chaves em ordem canônica (unidades UTF-16; ver `ordem_jcs`).
    Objeto(Vec<(String, Valor)>),
}

impl Valor {
    pub fn texto(&self) -> Option<&str> {
        match self {
            Valor::Texto(s) => Some(s),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        match self {
            Valor::Int(n) => Some(*n),
            _ => None,
        }
    }
    pub fn lista(&self) -> Option<&[Valor]> {
        match self {
            Valor::Lista(l) => Some(l),
            _ => None,
        }
    }
    pub fn objeto(&self) -> Option<&[(String, Valor)]> {
        match self {
            Valor::Objeto(o) => Some(o),
            _ => None,
        }
    }
    pub fn campo(&self, k: &str) -> Option<&Valor> {
        self.objeto()?.iter().find(|(c, _)| c == k).map(|(_, v)| v)
    }
}

/// A ordem do RFC 8785: comparação das chaves como sequências de unidades UTF-16.
pub fn ordem_jcs(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// A serialização canônica.
pub fn serializa(v: &Valor) -> String {
    let mut s = String::new();
    escreve(v, &mut s);
    s
}

fn escreve(v: &Valor, s: &mut String) {
    match v {
        Valor::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
        Valor::Int(n) => s.push_str(&n.to_string()),
        Valor::Texto(t) => escreve_texto(t, s),
        Valor::Lista(l) => {
            s.push('[');
            for (i, x) in l.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                escreve(x, s);
            }
            s.push(']');
        }
        Valor::Objeto(o) => {
            let mut o: Vec<&(String, Valor)> = o.iter().collect();
            o.sort_by(|a, b| ordem_jcs(&a.0, &b.0));
            s.push('{');
            for (i, (k, x)) in o.into_iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                escreve_texto(k, s);
                s.push(':');
                escreve(x, s);
            }
            s.push('}');
        }
    }
}

fn escreve_texto(t: &str, s: &mut String) {
    s.push('"');
    for c in t.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\u{08}' => s.push_str("\\b"),
            '\u{09}' => s.push_str("\\t"),
            '\u{0a}' => s.push_str("\\n"),
            '\u{0c}' => s.push_str("\\f"),
            '\u{0d}' => s.push_str("\\r"),
            c if (c as u32) < 0x20 => s.push_str(&format!("\\u{:04x}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
}

/// Lê um documento no subconjunto e exige que ele já esteja na forma canônica.
pub fn le(bytes: &[u8]) -> Result<Valor, String> {
    let txt = std::str::from_utf8(bytes).map_err(|_| "documento não é UTF-8".to_string())?;
    let mut p = Leitor { b: txt.as_bytes(), i: 0, prof: 0 };
    let v = p.valor()?;
    if p.i != p.b.len() {
        return Err(format!("conteúdo após o documento (byte {})", p.i));
    }
    if serializa(&v).as_bytes() != bytes {
        return Err("documento fora da forma canônica (RFC 8785 restrito)".into());
    }
    Ok(v)
}

struct Leitor<'a> {
    b: &'a [u8],
    i: usize,
    prof: usize,
}

const PROF_MAX: usize = 32;

impl Leitor<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn espera(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("esperado `{}` no byte {}", c as char, self.i))
        }
    }
    fn valor(&mut self) -> Result<Valor, String> {
        match self.peek() {
            Some(b'{') => self.objeto(),
            Some(b'[') => self.lista(),
            Some(b'"') => Ok(Valor::Texto(self.texto()?)),
            Some(b't') => self.palavra("true", Valor::Bool(true)),
            Some(b'f') => self.palavra("false", Valor::Bool(false)),
            Some(b'n') => Err("`null` não é aceito".into()),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.numero(),
            Some(c) => Err(format!("byte inesperado `{}` em {}", c as char, self.i)),
            None => Err("documento incompleto".into()),
        }
    }
    fn palavra(&mut self, w: &str, v: Valor) -> Result<Valor, String> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            Err(format!("literal inválido no byte {}", self.i))
        }
    }
    fn numero(&mut self) -> Result<Valor, String> {
        let ini = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let dig = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.i == dig {
            return Err(format!("número inválido no byte {ini}"));
        }
        if matches!(self.peek(), Some(b'.' | b'e' | b'E')) {
            return Err("números com fração ou expoente não são aceitos".into());
        }
        let t = std::str::from_utf8(&self.b[ini..self.i]).unwrap();
        let n: i64 = t.parse().map_err(|_| format!("inteiro fora do domínio: {t}"))?;
        if !(-INT_MAX..=INT_MAX).contains(&n) {
            return Err(format!("inteiro fora de ±(2^53−1): {t}"));
        }
        Ok(Valor::Int(n))
    }
    fn texto(&mut self) -> Result<String, String> {
        self.espera(b'"')?;
        let mut out = String::new();
        loop {
            let rest = std::str::from_utf8(&self.b[self.i..]).map_err(|_| "UTF-8 inválido".to_string())?;
            let mut it = rest.char_indices();
            let Some((_, c)) = it.next() else { return Err("cadeia não terminada".into()) };
            self.i += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let e = self.peek().ok_or("escape incompleto")?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let h = self.b.get(self.i..self.i + 4).ok_or("escape \\u incompleto")?;
                            let h = std::str::from_utf8(h).map_err(|_| "escape \\u inválido")?;
                            let n = u32::from_str_radix(h, 16).map_err(|_| "escape \\u inválido")?;
                            self.i += 4;
                            // substitutos isolados não formam texto: recusados
                            let c = char::from_u32(n).ok_or("escape \\u de substituto (surrogate) recusado")?;
                            out.push(c);
                        }
                        _ => return Err("escape desconhecido".into()),
                    }
                }
                c if (c as u32) < 0x20 => return Err("caractere de controle sem escape".into()),
                c => out.push(c),
            }
        }
    }
    fn lista(&mut self) -> Result<Valor, String> {
        self.entra()?;
        self.espera(b'[')?;
        let mut l = Vec::new();
        if self.peek() == Some(b']') {
            self.i += 1;
            self.prof -= 1;
            return Ok(Valor::Lista(l));
        }
        loop {
            l.push(self.valor()?);
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    self.prof -= 1;
                    return Ok(Valor::Lista(l));
                }
                _ => return Err(format!("lista malformada no byte {}", self.i)),
            }
        }
    }
    fn objeto(&mut self) -> Result<Valor, String> {
        self.entra()?;
        self.espera(b'{')?;
        let mut o: Vec<(String, Valor)> = Vec::new();
        let mut vistos = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.i += 1;
            self.prof -= 1;
            return Ok(Valor::Objeto(o));
        }
        loop {
            let k = self.texto()?;
            if vistos.insert(k.clone(), ()).is_some() {
                return Err(format!("chave duplicada `{k}`"));
            }
            self.espera(b':')?;
            let v = self.valor()?;
            o.push((k, v));
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    self.prof -= 1;
                    return Ok(Valor::Objeto(o));
                }
                _ => return Err(format!("objeto malformado no byte {}", self.i)),
            }
        }
    }
    fn entra(&mut self) -> Result<(), String> {
        self.prof += 1;
        if self.prof > PROF_MAX {
            return Err("documento aninhado demais".into());
        }
        Ok(())
    }
}

/// `H(rótulo ‖ 0x00 ‖ bytes)` com SHA-256, em hexadecimal minúsculo.
pub fn hash_dominio(rotulo: &str, bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(rotulo.as_bytes());
    h.update([0u8]);
    h.update(bytes);
    hex(&h.finalize())
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn de_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Confere que um objeto tem exatamente as chaves dadas (nem a mais, nem a menos).
pub fn chaves_exatas(v: &Valor, obrigatorias: &[&str], opcionais: &[&str], onde: &str) -> Result<(), String> {
    let o = v.objeto().ok_or_else(|| format!("{onde}: esperado um objeto"))?;
    for (k, _) in o {
        if !obrigatorias.contains(&k.as_str()) && !opcionais.contains(&k.as_str()) {
            return Err(format!("{onde}: chave desconhecida `{k}`"));
        }
    }
    for k in obrigatorias {
        if !o.iter().any(|(c, _)| c == k) {
            return Err(format!("{onde}: falta a chave `{k}`"));
        }
    }
    Ok(())
}

//! O manifesto do operador (assinado, Ed25519), a revogação encadeada e as regras puras de
//! admissão (E7.2a v2, seção 5, com o ajuste 4.2 da 3ª diretriz).
//!
//! **Escopo da E7.2b:** só as regras puras. Onde e como o estado é persistido, e a recuperação
//! com autoridade original e vigente, são da E7.2c. Limite documentado: a restauração de um estado
//! antigo inteiro (o arquivo de estado trocado por uma cópia anterior) não é detectável por estas
//! regras; elas só garantem que, **dado** o estado, nada mais velho que ele é admitido.

use crate::canonico::{
    self, chaves_exatas, de_hex, Valor, ROTULO_DECISAO, ROTULO_MANIFESTO, ROTULO_MANIFESTO_V2, ROTULO_REVOGACAO,
    ROTULO_REVOGACAO_V2,
};
use crate::catalogo::{Catalogo, TabelaPi};
use ed25519_dalek::{Signature, VerifyingKey};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// O perfil de execução que o manifesto exige. Sem rebaixamento automático: `compat` e `aviso`
/// não são perfis de manifesto (não alegam certificação).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Execucao {
    Certificado,
    CertificadoSc,
}

impl Execucao {
    pub fn le(s: &str) -> Result<Execucao, String> {
        match s {
            "certificado" => Ok(Execucao::Certificado),
            "certificado+sc" => Ok(Execucao::CertificadoSc),
            _ => Err(format!("perfil de execução inválido `{s}` (certificado | certificado+sc)")),
        }
    }
}

/// `esquema://host:porta`, host em minúsculas, porta explícita.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Origem {
    pub esquema: String,
    pub host: String,
    pub porta: u16,
}

impl Origem {
    pub fn le(s: &str) -> Result<Origem, String> {
        let (esq, resto) = s.split_once("://").ok_or_else(|| format!("origem inválida `{s}`"))?;
        if esq != "https" && esq != "http" {
            return Err(format!("origem com esquema não aceito `{s}`"));
        }
        let (host, porta) = resto.rsplit_once(':').ok_or_else(|| format!("origem sem porta explícita `{s}`"))?;
        let porta: u16 = porta.parse().map_err(|_| format!("porta inválida em `{s}`"))?;
        let rotulo_ok = |l: &str| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        };
        if porta == 0 || !host.split('.').all(rotulo_ok) {
            return Err(format!("origem inválida `{s}` (host em minúsculas, sem caminho)"));
        }
        Ok(Origem { esquema: esq.into(), host: host.into(), porta })
    }
}

impl fmt::Display for Origem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}://{}:{}", self.esquema, self.host, self.porta)
    }
}

#[derive(Clone, Debug)]
pub struct Ligacao {
    pub dominio: String,
    /// o caminho-base da url da ligação (`/repos/dono/repo`), em segmentos; vazio se a url é só a
    /// origem. Toda rota da ligação é resolvida e decidida sob este prefixo.
    pub prefixo: Vec<String>,
    /// o nome da variável que guarda a credencial desta autoridade (nunca o valor, nem seu hash)
    pub credencial: Option<String>,
}

/// E7.2c (manifesto v2): a política de execução que o operador fixa. Redirecionamento e proxy não
/// são escolha: o formato só aceita `nunca` e `nenhum`, e o campo existe para que a política fique
/// escrita e assinada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Politica {
    /// por quanto tempo (segundos) uma revogação vale a partir de sua emissão, no máximo
    pub revogacao_max: i64,
    /// SHA-256 (hex) do binário `ath-flow` que decide o fluxo na partida certificada
    pub ath_flow: String,
}

/// E7.2c (manifesto v2): a autoridade de inferência de um contrato de modelo: a operação do
/// catálogo (método, caminho, descritor) e o identificador do modelo que pode ir no corpo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoridadeModelo {
    pub dominio: String,
    pub operacao: String,
    pub modelo: String,
}

#[derive(Clone, Debug)]
pub struct Manifesto {
    pub implantacao: String,
    pub seq: i64,
    pub emitido_em: i64,
    pub valido_ate: i64,
    pub k: String,
    pub pi: String,
    pub execucao: Execucao,
    /// domínio → origem
    pub dominios: BTreeMap<String, Origem>,
    /// nome do `bind` → domínio e credencial
    pub ligacoes: BTreeMap<String, Ligacao>,
    /// contrato do modelo (`provedor:id@versão`) → origem do canal de inferência
    pub modelos: BTreeMap<String, Origem>,
    /// E7.2c: só no manifesto v2 (o v1 serve ao juízo estático, não a uma execução certificada)
    pub politica: Option<Politica>,
    /// E7.2c: contrato → operação e modelo (v2)
    pub inferencia: BTreeMap<String, AutoridadeModelo>,
    pub chave: [u8; 32],
    /// `H(rótulo_manifesto ‖ 0 ‖ bytes do manifesto)`
    pub hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecusaManifesto {
    Formato(String),
    Assinatura,
    ChaveNaoConfiavel,
    HashK,
    HashPi,
    ForaDaValidade,
}

impl fmt::Display for RecusaManifesto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecusaManifesto::Formato(m) => write!(f, "manifesto malformado: {m}"),
            RecusaManifesto::Assinatura => write!(f, "assinatura do manifesto inválida"),
            RecusaManifesto::ChaveNaoConfiavel => write!(f, "manifesto assinado por chave que não é a do operador"),
            RecusaManifesto::HashK => write!(f, "o manifesto fixa outro catálogo K"),
            RecusaManifesto::HashPi => write!(f, "o manifesto fixa outra tabela Π"),
            RecusaManifesto::ForaDaValidade => write!(f, "manifesto fora do período de validade"),
        }
    }
}

fn texto<'a>(v: &'a Valor, k: &str) -> Result<&'a str, RecusaManifesto> {
    v.campo(k).and_then(Valor::texto).ok_or_else(|| RecusaManifesto::Formato(format!("`{k}` deve ser texto")))
}
fn inteiro(v: &Valor, k: &str) -> Result<i64, RecusaManifesto> {
    v.campo(k).and_then(Valor::int).ok_or_else(|| RecusaManifesto::Formato(format!("`{k}` deve ser inteiro")))
}
fn chave32(s: &str) -> Option<[u8; 32]> {
    de_hex(s)?.try_into().ok()
}

/// Lê um envelope `{"assinatura": hex, "documento": {...}}` assinado sob `rotulo`, confere a
/// assinatura contra `confiavel` e devolve o documento e seu hash de domínio.
fn abre_envelope(bytes: &[u8], rotulo: &str, confiavel: &[u8; 32]) -> Result<(Valor, String), RecusaManifesto> {
    let f = RecusaManifesto::Formato;
    let env = canonico::le(bytes).map_err(f)?;
    chaves_exatas(&env, &["assinatura", "documento"], &[], "envelope").map_err(RecusaManifesto::Formato)?;
    let doc = env.campo("documento").unwrap().clone();
    if doc.objeto().is_none() {
        return Err(RecusaManifesto::Formato("o documento deve ser um objeto".into()));
    }
    let corpo = canonico::serializa(&doc);
    if texto(&doc, "fmt")? != rotulo {
        return Err(RecusaManifesto::Formato(format!("formato incompatível (esperado `{rotulo}`)")));
    }
    let chave = chave32(texto(&doc, "chave")?).ok_or_else(|| RecusaManifesto::Formato("`chave` inválida".into()))?;
    if &chave != confiavel {
        return Err(RecusaManifesto::ChaveNaoConfiavel);
    }
    let sig = de_hex(texto(&env, "assinatura")?)
        .and_then(|b| <[u8; 64]>::try_from(b).ok())
        .ok_or(RecusaManifesto::Assinatura)?;
    let vk = VerifyingKey::from_bytes(&chave).map_err(|_| RecusaManifesto::Assinatura)?;
    vk.verify_strict(&mensagem(rotulo, corpo.as_bytes()), &Signature::from_bytes(&sig))
        .map_err(|_| RecusaManifesto::Assinatura)?;
    let h = canonico::hash_dominio(rotulo, corpo.as_bytes());
    Ok((doc, h))
}

/// A mensagem assinada: `rótulo ‖ 0x00 ‖ bytes canônicos do documento`.
pub fn mensagem(rotulo: &str, corpo: &[u8]) -> Vec<u8> {
    let mut m = rotulo.as_bytes().to_vec();
    m.push(0);
    m.extend_from_slice(corpo);
    m
}

impl Manifesto {
    /// Abre e confere um manifesto: forma canônica, chave do operador, assinatura, vínculo com
    /// `K` e `Π` inteiros, validade em `agora` (segundos Unix).
    pub fn abre(
        bytes: &[u8],
        operador: &[u8; 32],
        k: &Catalogo,
        pi: &TabelaPi,
        agora: i64,
    ) -> Result<Manifesto, RecusaManifesto> {
        let v2 = rotulo_de(bytes) == Some(ROTULO_MANIFESTO_V2);
        let (d, hash) = abre_envelope(bytes, if v2 { ROTULO_MANIFESTO_V2 } else { ROTULO_MANIFESTO }, operador)?;
        let f = RecusaManifesto::Formato;
        chaves_exatas(
            &d,
            &[
                "fmt",
                "implantacao",
                "seq",
                "emitido_em",
                "valido_ate",
                "k",
                "pi",
                "execucao",
                "dominios",
                "ligacoes",
                "modelos",
                "chave",
            ],
            &[],
            "manifesto",
        )
        .map_err(f)?;
        let dominios = origens(d.campo("dominios"), "dominios")?;
        let (execucao, politica, modelos, inferencia) = if v2 {
            let (e, p) = politica(d.campo("execucao"))?;
            let inf = modelos_v2(d.campo("modelos"), k, &dominios)?;
            let orig = inf.iter().map(|(c, a)| (c.clone(), dominios[&a.dominio].clone())).collect();
            (e, Some(p), orig, inf)
        } else {
            (
                Execucao::le(texto(&d, "execucao")?).map_err(RecusaManifesto::Formato)?,
                None,
                origens(d.campo("modelos"), "modelos")?,
                BTreeMap::new(),
            )
        };
        let m = Manifesto {
            implantacao: texto(&d, "implantacao")?.to_string(),
            seq: inteiro(&d, "seq")?,
            emitido_em: inteiro(&d, "emitido_em")?,
            valido_ate: inteiro(&d, "valido_ate")?,
            k: texto(&d, "k")?.to_string(),
            pi: texto(&d, "pi")?.to_string(),
            execucao,
            dominios,
            ligacoes: ligacoes(d.campo("ligacoes"))?,
            modelos,
            politica,
            inferencia,
            chave: *operador,
            hash,
        };
        if m.implantacao.is_empty() || m.seq < 1 || m.emitido_em >= m.valido_ate {
            return Err(RecusaManifesto::Formato("implantação vazia, seq < 1 ou validade vazia".into()));
        }
        for (b, l) in &m.ligacoes {
            if !m.dominios.contains_key(&l.dominio) {
                return Err(RecusaManifesto::Formato(format!("a ligação `{b}` aponta para domínio sem origem")));
            }
        }
        if m.k != k.hash {
            return Err(RecusaManifesto::HashK);
        }
        if m.pi != pi.hash {
            return Err(RecusaManifesto::HashPi);
        }
        if agora < m.emitido_em || agora > m.valido_ate {
            return Err(RecusaManifesto::ForaDaValidade);
        }
        Ok(m)
    }
}

/// O rótulo (`fmt`) que um envelope declara, sem conferir nada (só para escolher a versão).
fn rotulo_de(bytes: &[u8]) -> Option<&'static str> {
    let v = canonico::le(bytes).ok()?;
    let f = v.campo("documento")?.campo("fmt")?.texto()?;
    [ROTULO_MANIFESTO, ROTULO_MANIFESTO_V2, ROTULO_REVOGACAO, ROTULO_REVOGACAO_V2].into_iter().find(|r| *r == f)
}

/// `execucao` do manifesto v2.
fn politica(v: Option<&Valor>) -> Result<(Execucao, Politica), RecusaManifesto> {
    let f = RecusaManifesto::Formato;
    let v = v.ok_or_else(|| f("`execucao` ausente".into()))?;
    chaves_exatas(v, &["perfil", "revogacao_max", "ath_flow", "redirecionamento", "proxy"], &[], "execucao")
        .map_err(f)?;
    let e = Execucao::le(texto(v, "perfil")?).map_err(f)?;
    if texto(v, "redirecionamento")? != "nunca" || texto(v, "proxy")? != "nenhum" {
        return Err(f("`execucao`: redirecionamento só `nunca` e proxy só `nenhum`".into()));
    }
    let revogacao_max = inteiro(v, "revogacao_max")?;
    let ath_flow = texto(v, "ath_flow")?.to_string();
    if revogacao_max < 1 || ath_flow.len() != 64 || de_hex(&ath_flow).is_none() || ath_flow != ath_flow.to_lowercase() {
        return Err(f("`execucao`: revogacao_max < 1 ou ath_flow que não é SHA-256 hexadecimal".into()));
    }
    Ok((e, Politica { revogacao_max, ath_flow }))
}

/// `modelos` do manifesto v2: cada contrato aponta para uma operação de `K` no domínio dado.
fn modelos_v2(
    v: Option<&Valor>,
    k: &Catalogo,
    dominios: &BTreeMap<String, Origem>,
) -> Result<BTreeMap<String, AutoridadeModelo>, RecusaManifesto> {
    let f = RecusaManifesto::Formato;
    let o = v.and_then(Valor::objeto).ok_or_else(|| f("`modelos` deve ser um objeto".into()))?;
    let mut out = BTreeMap::new();
    for (c, x) in o {
        chaves_exatas(x, &["dominio", "operacao", "modelo"], &[], &format!("modelos.{c}")).map_err(f)?;
        let a = AutoridadeModelo {
            dominio: texto(x, "dominio")?.to_string(),
            operacao: texto(x, "operacao")?.to_string(),
            modelo: texto(x, "modelo")?.to_string(),
        };
        if !dominios.contains_key(&a.dominio) || a.modelo.is_empty() {
            return Err(f(format!("modelos.{c}: domínio sem origem ou modelo vazio")));
        }
        match k.op(&a.operacao) {
            Some(op) if op.dominio == a.dominio && op.metodo == "POST" && op.descritor.is_some() => {}
            _ => return Err(f(format!("modelos.{c}: a operação não está em K, com descritor, POST, no domínio"))),
        }
        out.insert(c.clone(), a);
    }
    Ok(out)
}

fn origens(v: Option<&Valor>, onde: &str) -> Result<BTreeMap<String, Origem>, RecusaManifesto> {
    let o =
        v.and_then(Valor::objeto).ok_or_else(|| RecusaManifesto::Formato(format!("`{onde}` deve ser um objeto")))?;
    o.iter()
        .map(|(k, x)| {
            let s = x.texto().ok_or_else(|| RecusaManifesto::Formato(format!("{onde}.{k}: origem deve ser texto")))?;
            Ok((k.clone(), Origem::le(s).map_err(RecusaManifesto::Formato)?))
        })
        .collect()
}

fn ligacoes(v: Option<&Valor>) -> Result<BTreeMap<String, Ligacao>, RecusaManifesto> {
    let o =
        v.and_then(Valor::objeto).ok_or_else(|| RecusaManifesto::Formato("`ligacoes` deve ser um objeto".into()))?;
    o.iter()
        .map(|(b, x)| {
            chaves_exatas(x, &["dominio"], &["credencial", "prefixo"], &format!("ligacoes.{b}"))
                .map_err(RecusaManifesto::Formato)?;
            let prefixo = match x.campo("prefixo") {
                None => vec![],
                Some(p) => {
                    let p = p
                        .texto()
                        .ok_or_else(|| RecusaManifesto::Formato(format!("ligacoes.{b}.prefixo deve ser texto")))?;
                    crate::catalogo::le_caminho(p)
                        .map_err(RecusaManifesto::Formato)?
                        .into_iter()
                        .map(|s| match s {
                            crate::catalogo::Seg::Lit(s) => Ok(s),
                            crate::catalogo::Seg::Var => {
                                Err(RecusaManifesto::Formato(format!("ligacoes.{b}.prefixo com variável")))
                            }
                        })
                        .collect::<Result<Vec<_>, _>>()?
                }
            };
            Ok((
                b.clone(),
                Ligacao {
                    dominio: texto(x, "dominio")?.to_string(),
                    prefixo,
                    credencial: match x.campo("credencial") {
                        None => None,
                        Some(c) => Some(
                            c.texto()
                                .ok_or_else(|| {
                                    RecusaManifesto::Formato(format!("ligacoes.{b}.credencial deve ser texto"))
                                })?
                                .to_string(),
                        ),
                    },
                },
            ))
        })
        .collect()
}

/// Uma revogação: o elo `n` da cadeia do domínio de persistência (implantação, chave).
#[derive(Clone, Debug)]
pub struct Revogacao {
    pub implantacao: String,
    pub n: i64,
    pub anterior: String,
    pub revoga: BTreeSet<String>,
    pub seq_min: i64,
    /// E7.2c (revogação v2): quando foi emitida e até quando, no máximo, vale (frescor)
    pub emitida_em: Option<i64>,
    pub proxima: Option<i64>,
    pub hash: String,
}

pub const ELO_ZERO: &str = "0000000000000000000000000000000000000000000000000000000000000000";

impl Revogacao {
    pub fn abre(bytes: &[u8], operador: &[u8; 32]) -> Result<Revogacao, RecusaManifesto> {
        let v2 = rotulo_de(bytes) == Some(ROTULO_REVOGACAO_V2);
        let (d, hash) = abre_envelope(bytes, if v2 { ROTULO_REVOGACAO_V2 } else { ROTULO_REVOGACAO }, operador)?;
        let base = ["fmt", "implantacao", "n", "anterior", "revoga", "seq_min", "chave"];
        let mut obrig: Vec<&str> = base.to_vec();
        if v2 {
            obrig.extend(["emitida_em", "proxima"]);
        }
        chaves_exatas(&d, &obrig, &[], "revogação").map_err(RecusaManifesto::Formato)?;
        let revoga = d
            .campo("revoga")
            .and_then(Valor::lista)
            .ok_or_else(|| RecusaManifesto::Formato("`revoga` deve ser uma lista".into()))?
            .iter()
            .map(|x| {
                x.texto()
                    .map(str::to_string)
                    .ok_or_else(|| RecusaManifesto::Formato("hash revogado deve ser texto".into()))
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        let r = Revogacao {
            implantacao: texto(&d, "implantacao")?.to_string(),
            n: inteiro(&d, "n")?,
            anterior: texto(&d, "anterior")?.to_string(),
            revoga,
            seq_min: inteiro(&d, "seq_min")?,
            emitida_em: if v2 { Some(inteiro(&d, "emitida_em")?) } else { None },
            proxima: if v2 { Some(inteiro(&d, "proxima")?) } else { None },
            hash,
        };
        if r.emitida_em.zip(r.proxima).is_some_and(|(e, p)| e >= p) {
            return Err(RecusaManifesto::Formato("revogação com `proxima` antes de `emitida_em`".into()));
        }
        let h64 = |s: &str| s.len() == 64 && de_hex(s).is_some();
        if r.n < 1 || r.seq_min < 0 || !h64(&r.anterior) || !r.revoga.iter().all(|h| h64(h)) {
            return Err(RecusaManifesto::Formato(
                "elo `n` < 1, seq_min negativo ou hash que não é SHA-256 hexadecimal".into(),
            ));
        }
        Ok(r)
    }
}

/// O estado persistido por domínio de persistência `(implantação, chave do operador)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Estado {
    pub implantacao: String,
    pub chave: [u8; 32],
    pub seq_max: i64,
    pub vigente: String,
    /// revogação acumulada: número do último elo, seu hash, hashes revogados e o seq mínimo
    pub elo: i64,
    pub cabeca: String,
    pub revogados: BTreeSet<String>,
    pub seq_min: i64,
}

/// Como o processo parte: o operador declara o primeiro provisionamento; qualquer outra partida
/// espera encontrar estado. Perder o estado não é o mesmo que nunca ter tido estado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Partida {
    Provisionamento,
    Retomada,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecusaEstado {
    /// retomada sem estado: perda de estado, nunca tratada como primeiro uso
    EstadoPerdido,
    /// provisionamento sobre estado existente (permitiria voltar atrás)
    JaProvisionado,
    OutroDominio,
    Revogado,
    Obsoleto {
        seq: i64,
        seq_max: i64,
    },
    /// mesmo `seq`, conteúdo diferente
    Equivoco,
    RevogacaoAntiga,
    RevogacaoLacuna,
    RevogacaoEncadeamento,
    RevogacaoRecua,
}

impl fmt::Display for RecusaEstado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecusaEstado::EstadoPerdido => {
                write!(f, "retomada sem estado persistido (perda de estado, não primeiro uso)")
            }
            RecusaEstado::JaProvisionado => write!(f, "provisionamento sobre estado existente"),
            RecusaEstado::OutroDominio => write!(f, "manifesto de outra implantação ou chave"),
            RecusaEstado::Revogado => write!(f, "manifesto revogado"),
            RecusaEstado::Obsoleto { seq, seq_max } => write!(f, "manifesto obsoleto (seq {seq} < {seq_max})"),
            RecusaEstado::Equivoco => write!(f, "dois manifestos diferentes com o mesmo seq"),
            RecusaEstado::RevogacaoAntiga => write!(f, "revogação já superada"),
            RecusaEstado::RevogacaoLacuna => write!(f, "revogação fora de ordem (falta um elo)"),
            RecusaEstado::RevogacaoEncadeamento => write!(f, "revogação não encadeia com o último elo"),
            RecusaEstado::RevogacaoRecua => write!(f, "revogação diminuiria o seq mínimo"),
        }
    }
}

/// Admite (ou não) um manifesto já conferido, dado o estado persistido.
pub fn admite_manifesto(estado: Option<&Estado>, partida: Partida, m: &Manifesto) -> Result<Estado, RecusaEstado> {
    let e = match (estado, partida) {
        (None, Partida::Retomada) => return Err(RecusaEstado::EstadoPerdido),
        (Some(_), Partida::Provisionamento) => return Err(RecusaEstado::JaProvisionado),
        (None, Partida::Provisionamento) => {
            return Ok(Estado {
                implantacao: m.implantacao.clone(),
                chave: m.chave,
                seq_max: m.seq,
                vigente: m.hash.clone(),
                elo: 0,
                cabeca: ELO_ZERO.into(),
                revogados: BTreeSet::new(),
                seq_min: 0,
            })
        }
        (Some(e), Partida::Retomada) => e,
    };
    if e.implantacao != m.implantacao || e.chave != m.chave {
        return Err(RecusaEstado::OutroDominio);
    }
    if e.revogados.contains(&m.hash) || m.seq < e.seq_min {
        return Err(RecusaEstado::Revogado);
    }
    if m.seq < e.seq_max {
        return Err(RecusaEstado::Obsoleto { seq: m.seq, seq_max: e.seq_max });
    }
    if m.seq == e.seq_max && m.hash != e.vigente {
        return Err(RecusaEstado::Equivoco);
    }
    let mut n = e.clone();
    n.seq_max = m.seq;
    n.vigente = m.hash.clone();
    Ok(n)
}

/// Aplica uma revogação: só o próximo elo da cadeia; acumula (nunca desfaz uma revogação).
pub fn admite_revogacao(e: &Estado, r: &Revogacao, chave: &[u8; 32]) -> Result<Estado, RecusaEstado> {
    if e.implantacao != r.implantacao || &e.chave != chave {
        return Err(RecusaEstado::OutroDominio);
    }
    if r.n <= e.elo {
        if r.n == e.elo && r.hash == e.cabeca {
            return Ok(e.clone());
        }
        return Err(RecusaEstado::RevogacaoAntiga);
    }
    if r.n > e.elo + 1 {
        return Err(RecusaEstado::RevogacaoLacuna);
    }
    if r.anterior != e.cabeca {
        return Err(RecusaEstado::RevogacaoEncadeamento);
    }
    if r.seq_min < e.seq_min {
        return Err(RecusaEstado::RevogacaoRecua);
    }
    let mut n = e.clone();
    n.elo = r.n;
    n.cabeca = r.hash.clone();
    n.revogados.extend(r.revoga.iter().cloned());
    n.seq_min = r.seq_min;
    Ok(n)
}

/// O manifesto vigente do estado continua admissível depois das revogações?
pub fn vigente_valido(e: &Estado) -> bool {
    !e.revogados.contains(&e.vigente) && e.seq_max >= e.seq_min
}

/// O registro de decisão `D = H(rótulo_decisao ‖ 0 ‖ [raiz do Codex, H(M), versão, R])`, fora da
/// raiz do Codex.
pub fn decisao(raiz_codex: &str, h_manifesto: &str, versao: &str, residuo: &Valor) -> String {
    let v = Valor::Lista(vec![
        Valor::Texto(raiz_codex.into()),
        Valor::Texto(h_manifesto.into()),
        Valor::Texto(versao.into()),
        residuo.clone(),
    ]);
    canonico::hash_dominio(ROTULO_DECISAO, canonico::serializa(&v).as_bytes())
}

/// E7.2c: a revogação está fresca em `agora`? Só a v2 tem instantes; vale de `emitida_em` até o
/// menor entre `proxima` e `emitida_em + revogacao_max`. Uma v1 nunca está fresca (não diz quando).
pub fn revogacao_fresca(r: &Revogacao, p: &Politica, agora: i64) -> bool {
    match (r.emitida_em, r.proxima) {
        (Some(e), Some(prox)) => e <= agora && agora <= prox.min(e.saturating_add(p.revogacao_max)),
        _ => false,
    }
}

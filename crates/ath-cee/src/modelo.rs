//! O modelo de recursos, padrões, escopos, átomos e contenção (E7.2a v2, seção 3).
//!
//! * Padrão `ρ`: `p` (exato) ou `p.*` (`p` e tudo abaixo de `p`), comparados segmento a segmento.
//! * Contenção `ρ ⊑ ρ′`, exatamente três regras: `p ⊑ p`; `p ⊑ p′.*` e `p.* ⊑ p′.*` se `p′` é
//!   prefixo (em segmentos) de `p`. Lema 1 (Lean, `Cee.contido_iff`): `ρ ⊑ ρ′ ⟺ ⟦ρ⟧ ⊆ ⟦ρ′⟧`.
//! * Escopo `φ`: conjunção de igualdades `campo = valor` sobre campos da requisição, sem duas
//!   igualdades no mesmo campo (um escopo contraditório é recusado na leitura). `φ ⇒ φ′` é
//!   decidido por inclusão: `φ′ ⊆ φ`.
//! * Átomo `⟨m, d, ρ, φ⟩`; `a ⊑ a′`: mesmo modo, mesmo domínio, `ρ ⊑ ρ′` e `φ ⇒ φ′`.

use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Padrao {
    pub segs: Vec<String>,
    pub curinga: bool,
}

fn segmento_valido(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}

impl Padrao {
    /// `a.b.c`, `a.b.*` ou `*` (todo recurso do domínio).
    pub fn le(s: &str) -> Result<Padrao, String> {
        if s == "*" {
            return Ok(Padrao { segs: vec![], curinga: true });
        }
        let (corpo, curinga) = match s.strip_suffix(".*") {
            Some(c) => (c, true),
            None => (s, false),
        };
        let segs: Vec<String> = corpo.split('.').map(str::to_string).collect();
        if segs.iter().any(|x| !segmento_valido(x)) {
            return Err(format!("padrão de recurso inválido `{s}`"));
        }
        Ok(Padrao { segs, curinga })
    }

    /// `⟦ρ⟧ ∋ q`.
    pub fn casa(&self, q: &[String]) -> bool {
        if self.curinga {
            q.starts_with(&self.segs)
        } else {
            q == self.segs.as_slice()
        }
    }

    /// `self ⊑ outro` pelas três regras.
    pub fn contido(&self, outro: &Padrao) -> bool {
        match (self.curinga, outro.curinga) {
            (false, false) => self.segs == outro.segs,
            (_, true) => self.segs.starts_with(&outro.segs),
            (true, false) => false,
        }
    }
}

impl fmt::Display for Padrao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.segs.is_empty(), self.curinga) {
            (true, true) => write!(f, "*"),
            (_, true) => write!(f, "{}.*", self.segs.join(".")),
            _ => write!(f, "{}", self.segs.join(".")),
        }
    }
}

/// Um campo da requisição sobre o qual um escopo pode falar.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Campo {
    Consulta(String),
    Corpo(String),
    Cabecalho(String),
    /// Um fato do mundo (saldo, dono do recurso…): **não avaliável** sobre a requisição.
    Mundo(String),
}

impl Campo {
    pub fn le(s: &str) -> Result<Campo, String> {
        let (k, n) = s.split_once('.').ok_or_else(|| format!("campo de escopo inválido `{s}`"))?;
        if n.is_empty() {
            return Err(format!("campo de escopo inválido `{s}`"));
        }
        Ok(match k {
            "consulta" => Campo::Consulta(n.into()),
            "corpo" => Campo::Corpo(n.into()),
            "cabecalho" => Campo::Cabecalho(n.to_ascii_lowercase()),
            "mundo" => Campo::Mundo(n.into()),
            _ => return Err(format!("campo de escopo inválido `{s}`")),
        })
    }
    pub fn avaliavel(&self) -> bool {
        !matches!(self, Campo::Mundo(_))
    }
}

impl fmt::Display for Campo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Campo::Consulta(n) => write!(f, "consulta.{n}"),
            Campo::Corpo(n) => write!(f, "corpo.{n}"),
            Campo::Cabecalho(n) => write!(f, "cabecalho.{n}"),
            Campo::Mundo(n) => write!(f, "mundo.{n}"),
        }
    }
}

/// Conjunção de igualdades; o mapa garante no máximo uma por campo (sem contradição interna).
pub type Escopo = BTreeMap<Campo, String>;

/// `φ ⇒ φ′` (decidido por inclusão; correto e, para escopos satisfazíveis, completo).
pub fn implica(phi: &Escopo, phi2: &Escopo) -> bool {
    phi2.iter().all(|(c, v)| phi.get(c) == Some(v))
}

/// Dois escopos que dão valores diferentes ao mesmo campo nunca valem juntos.
pub fn contradiz(a: &Escopo, b: &Escopo) -> bool {
    a.iter().any(|(c, v)| b.get(c).is_some_and(|w| w != v))
}

/// A união de dois escopos compatíveis (`None` se contraditórios).
pub fn une(a: &Escopo, b: &Escopo) -> Option<Escopo> {
    if contradiz(a, b) {
        return None;
    }
    let mut u = a.clone();
    u.extend(b.iter().map(|(c, v)| (c.clone(), v.clone())));
    Some(u)
}

/// Os campos observados numa requisição concreta. `r ⊨ φ`: todo campo de `φ` é avaliável e tem
/// na requisição exatamente o valor exigido. Um campo `mundo.*` nunca é satisfeito aqui.
pub fn satisfaz(r: &BTreeMap<Campo, String>, phi: &Escopo) -> bool {
    phi.iter().all(|(c, v)| c.avaliavel() && r.get(c) == Some(v))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Modo {
    Observa,
    Altera,
}

impl Modo {
    pub fn le(s: &str) -> Result<Modo, String> {
        match s {
            "observe" => Ok(Modo::Observa),
            "alter" => Ok(Modo::Altera),
            _ => Err(format!("modo desconhecido `{s}` (observe | alter)")),
        }
    }
    pub fn nome(self) -> &'static str {
        match self {
            Modo::Observa => "observe",
            Modo::Altera => "alter",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Atomo {
    pub modo: Modo,
    pub dominio: String,
    pub recurso: Padrao,
    pub escopo: Escopo,
}

impl Atomo {
    /// `self ⊑ outro`.
    pub fn contido(&self, outro: &Atomo) -> bool {
        self.modo == outro.modo
            && self.dominio == outro.dominio
            && self.recurso.contido(&outro.recurso)
            && implica(&self.escopo, &outro.escopo)
    }
}

impl fmt::Display for Atomo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "⟨{}, {}, {}", self.modo.nome(), self.dominio, self.recurso)?;
        if !self.escopo.is_empty() {
            let e: Vec<String> = self.escopo.iter().map(|(c, v)| format!("{c}={v}")).collect();
            write!(f, ", {}", e.join(" ∧ "))?;
        }
        write!(f, "⟩")
    }
}

/// Contenção de conjuntos: cada átomo de `a` tem **uma única** testemunha em `b` que o contém
/// (sem decompor um átomo entre várias testemunhas).
pub fn conjunto_contido(a: &[Atomo], b: &[Atomo]) -> bool {
    a.iter().all(|x| b.iter().any(|y| x.contido(y)))
}

/// A obrigação que sobra, para um átomo de `K(o)`, depois do juízo estático.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Obrigacao {
    /// `Γ ⇒ φ_b` para algum candidato `b`: nada a conferir além de `r ⊨ Γ`.
    Descarregada,
    /// `r ⊨ Γ` e `r ⊨ φ_1 ∨ … ∨ φ_n` (só campos avaliáveis), conferido na requisição.
    Residual(Vec<Escopo>),
}

/// Por que a contenção residual recusa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecusaContencao {
    /// Nenhum átomo de Π com o mesmo modo e domínio contém o recurso: `C(a) = ∅`.
    SemCandidato(Atomo),
    /// `Γ` (escopo do átomo junto com as constantes da rota) é contraditório.
    EscopoContraditorio(Atomo),
    /// Os candidatos restantes só falam de campos não avaliáveis.
    NaoAvaliavel(Atomo),
}

impl fmt::Display for RecusaContencao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecusaContencao::SemCandidato(a) => write!(f, "nenhuma entrada de Π contém {a}"),
            RecusaContencao::EscopoContraditorio(a) => write!(f, "escopo contraditório em {a}"),
            RecusaContencao::NaoAvaliavel(a) => write!(f, "o resíduo de {a} não é avaliável na requisição"),
        }
    }
}

/// `K(o) ⊑ Π(E) ▷ R` (contenção residual). Para cada átomo `a` de `K(o)`:
///
/// 1. `Γ = φ_a ∧ γ` (`γ`: o que a rota fixa, como constantes da consulta); contraditório ou com
///    campo não avaliável → recusa;
/// 2. candidatos `C(a)`: átomos `b` de Π com o mesmo modo e domínio, `ρ_a ⊑ ρ_b`, e `φ_b` não
///    contraditório com `Γ`. Vazio → recusa;
/// 3. se algum `φ_b ⊆ Γ`: descarregada;
/// 4. senão, o resíduo é a disjunção dos `φ_b ∖ Γ` cujos campos são todos avaliáveis (os demais
///    disjuntos são descartados, o que só torna a conferência mais estrita). Vazio → recusa.
///
/// Nunca há aproximação permissiva: o "não sei" vira resíduo ou recusa.
pub fn contencao_residual(
    k: &[Atomo],
    pi: &[Atomo],
    gamma: &Escopo,
) -> Result<Vec<(Escopo, Obrigacao)>, RecusaContencao> {
    let mut out = Vec::new();
    for a in k {
        let g = une(&a.escopo, gamma).ok_or_else(|| RecusaContencao::EscopoContraditorio(a.clone()))?;
        // `r ⊨ Γ` é premissa do lema 3 e é conferida na requisição: Γ não avaliável nunca autoriza
        if !g.keys().all(Campo::avaliavel) {
            return Err(RecusaContencao::NaoAvaliavel(a.clone()));
        }
        let cand: Vec<&Atomo> = pi
            .iter()
            .filter(|b| {
                b.modo == a.modo && b.dominio == a.dominio && a.recurso.contido(&b.recurso) && !contradiz(&b.escopo, &g)
            })
            .collect();
        if cand.is_empty() {
            return Err(RecusaContencao::SemCandidato(a.clone()));
        }
        if cand.iter().any(|b| implica(&g, &b.escopo)) {
            out.push((g, Obrigacao::Descarregada));
            continue;
        }
        let mut phi: Vec<Escopo> = Vec::new();
        for b in cand {
            let resto: Escopo =
                b.escopo.iter().filter(|(c, _)| !g.contains_key(*c)).map(|(c, v)| (c.clone(), v.clone())).collect();
            if resto.keys().all(Campo::avaliavel) && !phi.contains(&resto) {
                phi.push(resto);
            }
        }
        if phi.is_empty() {
            return Err(RecusaContencao::NaoAvaliavel(a.clone()));
        }
        out.push((g, Obrigacao::Residual(phi)));
    }
    Ok(out)
}

/// A conferência, na requisição concreta, do que o juízo estático deixou: `r ⊨ Γ ∧ R`.
pub fn confere_obrigacao(r: &BTreeMap<Campo, String>, gamma: &Escopo, o: &Obrigacao) -> bool {
    satisfaz(r, gamma)
        && match o {
            Obrigacao::Descarregada => true,
            Obrigacao::Residual(phi) => phi.iter().any(|p| satisfaz(r, p)),
        }
}

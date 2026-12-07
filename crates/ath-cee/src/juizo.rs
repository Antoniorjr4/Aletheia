//! CEE-S: o juízo estático. Para cada emissão possível do programa (rota principal de cada
//! ferramenta ligada, consulta `status`, busca `.find`, compensação), resolve a operação única do
//! catálogo, confere a contenção residual `K(o) ⊑ Π(ε(t)) ▷ R` e a compatibilidade da classe com o
//! fato de desfazimento.
//!
//! As obrigações dizem respeito à operação resolvida estaticamente; os valores dos parâmetros de
//! caminho só existem na requisição. Por isso o monitor (E7.2c) decide cada requisição concreta
//! pelo decisor de [`crate::matcher`], que **resolve de novo** a operação pelo caminho concreto, e
//! nunca só por `Γ` e `R`.
//!
//! **CEE-S não é certificação de execução.** Ela diz que, se o monitor (E7.2c) decidir cada
//! requisição por estas obrigações, as requisições emitidas ficam dentro de Π. Roda depois do
//! verificador convencional, sobre o mesmo AST, e nunca o substitui (ajuste 4.4).

use crate::catalogo::{le_caminho, Catalogo, Desfaz, Operacao, Resolucao, Seg, TabelaPi};
use crate::manifesto::{Manifesto, Origem};
use crate::modelo::{contencao_residual, Atomo, Campo, Escopo, Obrigacao, RecusaContencao};
use ath_syntax::ast::{BindDecl, BindUrl, EffClass, ExprKind, Item, Module, Route, ToolDecl};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Papel {
    Principal,
    Status,
    Busca,
    /// a emissão de `compensate`: a rota do compensador, em nome da ferramenta compensável
    Compensacao {
        de: String,
    },
}

impl fmt::Display for Papel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Papel::Principal => write!(f, "principal"),
            Papel::Status => write!(f, "status"),
            Papel::Busca => write!(f, "busca"),
            Papel::Compensacao { de } => write!(f, "compensação de `{de}`"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Motivo {
    Mcp,
    SemDominio,
    CredencialDivergente {
        declarada: Option<String>,
        manifesto: Option<String>,
    },
    OrigemDivergente(String),
    RotaInvalida(String),
    ResolucaoAusente,
    ResolucaoParcial(String),
    ResolucaoAmbigua(Vec<String>),
    Contencao(RecusaContencao),
    Classe {
        classe: &'static str,
        desfaz: String,
    },
    /// `t compensable by c` sem `u(o_t) = desfaz por o_c`
    Par {
        esperado: String,
        declarado: String,
    },
    CompensadorSemLigacao(String),
    CompensadorOutroDominio(String),
    /// `status` e `.find` só observam e não têm efeito persistente
    AdministrativaComEfeito(String),
    SemLigacaoHttp,
    ModeloNaoAutorizado(String),
}

impl fmt::Display for Motivo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Motivo::Mcp => write!(f, "ligação MCP: só confinamento de mensagens, fora da CEE-S"),
            Motivo::SemDominio => write!(f, "o manifesto não dá domínio a esta ligação"),
            Motivo::CredencialDivergente { declarada, manifesto } => write!(
                f,
                "credencial `{}` difere da do manifesto `{}`",
                declarada.as_deref().unwrap_or("—"),
                manifesto.as_deref().unwrap_or("—")
            ),
            Motivo::OrigemDivergente(u) => write!(f, "a url `{u}` não é a origem do domínio no manifesto"),
            Motivo::RotaInvalida(m) => write!(f, "rota inválida: {m}"),
            Motivo::ResolucaoAusente => write!(f, "nenhuma operação do catálogo resolve a rota"),
            Motivo::ResolucaoParcial(o) => write!(f, "a rota só cai em `{o}` para alguns valores"),
            Motivo::ResolucaoAmbigua(os) => write!(f, "resolução ambígua: {}", os.join(", ")),
            Motivo::Contencao(r) => write!(f, "{r}"),
            Motivo::Classe { classe, desfaz } => write!(f, "classe `{classe}` incompatível com `{desfaz}`"),
            Motivo::Par { esperado, declarado } => {
                write!(f, "par operação/compensação: o catálogo declara `{declarado}`, a ligação exige `{esperado}`")
            }
            Motivo::CompensadorSemLigacao(c) => write!(f, "o compensador `{c}` não tem rota HTTP"),
            Motivo::CompensadorOutroDominio(c) => write!(f, "o compensador `{c}` está em outro domínio"),
            Motivo::AdministrativaComEfeito(o) => {
                write!(f, "a operação `{o}` altera o mundo, mas o papel é só de consulta")
            }
            Motivo::SemLigacaoHttp => write!(f, "ferramenta sem rota HTTP (provedor local: fora da CEE)"),
            Motivo::ModeloNaoAutorizado(m) => write!(f, "o contrato `{m}` não está nos modelos do manifesto"),
        }
    }
}

/// Por átomo de `K(o)`: o átomo, `Γ` e a obrigação que sobrou.
pub type Obrigacoes = Vec<(Atomo, Escopo, Obrigacao)>;

/// O que sobrou para a requisição conferir: por átomo de `K(o)`, `Γ` e a obrigação.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitida {
    pub operacao: String,
    pub dominio: String,
    pub obrigacoes: Obrigacoes,
    /// a classe não foi julgada neste papel (compensador chamado só como compensador)
    pub classe_julgada: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emissao {
    pub ligacao: Option<String>,
    pub ferramenta: String,
    pub papel: Papel,
    pub rota: Option<String>,
    pub resultado: Result<Admitida, Motivo>,
}

#[derive(Clone, Debug)]
pub struct Juizo {
    pub emissoes: Vec<Emissao>,
    pub modelos: Vec<(String, Result<(), Motivo>)>,
    /// obrigações de partida (E7.2c): a variável de ambiente da url tem de resolver para a origem
    pub partida: Vec<(String, String, Origem, Vec<String>)>,
}

impl Juizo {
    pub fn certificado(&self) -> bool {
        self.emissoes.iter().all(|e| e.resultado.is_ok()) && self.modelos.iter().all(|(_, r)| r.is_ok())
    }
    pub fn recusas(&self) -> usize {
        self.emissoes.iter().filter(|e| e.resultado.is_err()).count()
            + self.modelos.iter().filter(|(_, r)| r.is_err()).count()
    }
}

/// A rota de uma ligação lida para a resolução: caminho e o que ela fixa (`γ`).
pub fn rota_estatica(
    r: &Route,
    params: &BTreeSet<String>,
    envia: &[(String, String)],
) -> Result<(Vec<Seg>, Escopo), String> {
    let (p, q) = r.path.split_once('?').unwrap_or((&r.path, ""));
    let segs = le_caminho(p)?;
    let mut g = Escopo::new();
    if !q.is_empty() {
        for par in q.split('&') {
            let (k, v) = par.split_once('=').ok_or_else(|| format!("consulta sem valor em `{}`", r.path))?;
            if g.insert(Campo::Consulta(k.into()), v.into()).is_some() {
                return Err(format!("chave de consulta repetida `{k}`"));
            }
        }
    }
    for (k, v) in envia {
        // um parâmetro da ferramenta com o mesmo nome concorre com a constante: nada fixado
        if params.contains(k) {
            continue;
        }
        if g.insert(Campo::Corpo(k.clone()), v.clone()).is_some() {
            return Err(format!("campo constante repetido `{k}`"));
        }
    }
    Ok((segs, g))
}

/// A origem (com a porta padrão explícita) e o caminho-base de uma url literal. Url com consulta,
/// fragmento, credenciais ou segmento inválido: `None`.
pub fn origem_de_url(u: &str) -> Option<(Origem, Vec<String>)> {
    let auth = ath_syntax::ast::url_authority(u)?;
    let esq = if u.starts_with("https://") { "https" } else { "http" };
    let resto = u[esq.len() + 3 + auth.len()..].trim_end_matches('/');
    if resto.contains(['?', '#', '%']) {
        return None;
    }
    let base = if resto.is_empty() {
        vec![]
    } else {
        le_caminho(resto)
            .ok()?
            .into_iter()
            .map(|s| match s {
                Seg::Lit(s) => Some(s),
                Seg::Var => None,
            })
            .collect::<Option<Vec<_>>>()?
    };
    let (h, p) = match auth.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (auth, if esq == "https" { 443 } else { 80 }),
    };
    Some((Origem::le(&format!("{esq}://{}:{p}", h.to_ascii_lowercase())).ok()?, base))
}

/// As ferramentas chamadas diretamente em algum lugar do programa.
pub fn chamadas_diretas(m: &Module) -> BTreeSet<String> {
    let mut m = m.clone();
    let mut out = BTreeSet::new();
    let mut f = |e: &mut ath_syntax::ast::Expr| {
        if let ExprKind::Call { callee, .. } = &e.kind {
            out.insert(callee.name.clone());
        }
    };
    for i in &mut m.items {
        match i {
            Item::Agent(a) => {
                for h in &mut a.handlers {
                    h.body.walk_mut(&mut f);
                }
                for h in &mut a.handles {
                    h.body.walk_mut(&mut f);
                }
            }
            Item::Policy(p) => p.body.walk_mut(&mut f),
            _ => {}
        }
    }
    out
}

struct Ctx<'a> {
    k: &'a Catalogo,
    pi: &'a TabelaPi,
    ferramentas: BTreeMap<&'a str, &'a ToolDecl>,
    /// ferramenta → (ligação, domínio, rota)
    rotas: BTreeMap<String, (&'a BindDecl, String, &'a Route)>,
    /// ligação → caminho-base
    prefixos: BTreeMap<String, Vec<String>>,
    diretas: BTreeSet<String>,
    compensadores: BTreeSet<String>,
}

fn efeitos(t: &ToolDecl) -> Vec<String> {
    t.effects.iter().map(|e| e.name.clone()).collect()
}

fn params(t: &ToolDecl) -> BTreeSet<String> {
    t.params.iter().map(|p| p.name.name.clone()).collect()
}

fn envia<'a>(b: &'a BindDecl, t: &str) -> &'a [(String, String)] {
    b.sends.iter().find(|(n, _)| n.name == t).map(|(_, v)| v.as_slice()).unwrap_or(&[])
}

impl<'a> Ctx<'a> {
    /// Resolve e confere a contenção de uma rota em nome da ferramenta `t`.
    fn julga_rota(
        &self,
        b: &BindDecl,
        dominio: &str,
        r: &Route,
        t: &ToolDecl,
        envia: &[(String, String)],
    ) -> Result<(&'a Operacao, Obrigacoes), Motivo> {
        let (rel, g) = rota_estatica(r, &params(t), envia).map_err(Motivo::RotaInvalida)?;
        let mut segs: Vec<Seg> =
            self.prefixos.get(&b.name.name).into_iter().flatten().map(|s| Seg::Lit(s.clone())).collect();
        segs.extend(rel);
        let o = match self.k.resolve(dominio, &r.method, &segs) {
            Resolucao::Unica(o) => o,
            Resolucao::Ausente => return Err(Motivo::ResolucaoAusente),
            Resolucao::Parcial(o) => return Err(Motivo::ResolucaoParcial(o)),
            Resolucao::Ambigua(os) => return Err(Motivo::ResolucaoAmbigua(os)),
        };
        let pi = self.pi.de(&efeitos(t));
        let ob = contencao_residual(&o.efeitos, &pi, &g).map_err(Motivo::Contencao)?;
        Ok((o, o.efeitos.iter().cloned().zip(ob).map(|(a, (g, ob))| (a, g, ob)).collect()))
    }

    fn principal(&self, t: &ToolDecl) -> Emissao {
        let (b, d, r) = &self.rotas[&t.name.name];
        let so_compensador = self.compensadores.contains(&t.name.name) && !self.diretas.contains(&t.name.name);
        let resultado = self.julga_rota(b, d, r, t, envia(b, &t.name.name)).and_then(|(o, ob)| {
            if !so_compensador {
                classe(t, o)?;
            }
            Ok(Admitida { operacao: o.id.clone(), dominio: d.clone(), obrigacoes: ob, classe_julgada: !so_compensador })
        });
        Emissao {
            ligacao: Some(b.name.name.clone()),
            ferramenta: t.name.name.clone(),
            papel: Papel::Principal,
            rota: Some(format!("{} {}", r.method, r.path)),
            resultado,
        }
    }

    fn administrativa(&self, b: &BindDecl, d: &str, t: &ToolDecl, r: &Route, papel: Papel) -> Emissao {
        let resultado = self.julga_rota(b, d, r, t, &[]).and_then(|(o, ob)| {
            if !o.so_observa() || o.desfaz != Desfaz::SemEfeito {
                return Err(Motivo::AdministrativaComEfeito(o.id.clone()));
            }
            Ok(Admitida { operacao: o.id.clone(), dominio: d.into(), obrigacoes: ob, classe_julgada: true })
        });
        Emissao {
            ligacao: Some(b.name.name.clone()),
            ferramenta: t.name.name.clone(),
            papel,
            rota: Some(format!("{} {}", r.method, r.path)),
            resultado,
        }
    }

    /// `t compensable by c`: a regra do par (decisão do Antonio, 06/12/2026, 21:19).
    fn compensacao(&self, t: &ToolDecl, c: &str) -> Emissao {
        let (b, d, _) = &self.rotas[&t.name.name];
        let mut e = Emissao {
            ligacao: Some(b.name.name.clone()),
            ferramenta: c.to_string(),
            papel: Papel::Compensacao { de: t.name.name.clone() },
            rota: None,
            resultado: Err(Motivo::CompensadorSemLigacao(c.into())),
        };
        let (Some(tc), Some((bc, dc, rc))) = (self.ferramentas.get(c), self.rotas.get(c)) else { return e };
        e.rota = Some(format!("{} {}", rc.method, rc.path));
        if dc != d {
            e.resultado = Err(Motivo::CompensadorOutroDominio(c.into()));
            return e;
        }
        let (bt, _, rt) = &self.rotas[&t.name.name];
        e.resultado = (|| {
            let (ot, _) = self.julga_rota(bt, d, rt, t, envia(bt, &t.name.name))?;
            let (oc, ob) = self.julga_rota(bc, dc, rc, tc, envia(bc, c))?;
            if ot.desfaz != Desfaz::Por(oc.id.clone()) {
                return Err(Motivo::Par { esperado: format!("desfaz por {}", oc.id), declarado: ot.desfaz.nome() });
            }
            Ok(Admitida { operacao: oc.id.clone(), dominio: dc.clone(), obrigacoes: ob, classe_julgada: false })
        })();
        e
    }
}

/// A tabela de classes: reversible ↔ sem efeito persistente; compensable ↔ desfaz por o_c (o par
/// é conferido na emissão de compensação); irrevocable aceita os três.
pub fn classe(t: &ToolDecl, o: &Operacao) -> Result<(), Motivo> {
    let ok = match t.class {
        EffClass::Reversible => o.desfaz == Desfaz::SemEfeito,
        EffClass::Compensable => matches!(o.desfaz, Desfaz::Por(_)),
        EffClass::Irrevocable => true,
    };
    if ok {
        Ok(())
    } else {
        Err(Motivo::Classe { classe: t.class.name(), desfaz: o.desfaz.nome() })
    }
}

/// O juízo CEE-S de um módulo **já aceito pelo verificador convencional**.
pub fn julga(m: &Module, k: &Catalogo, pi: &TabelaPi, man: &Manifesto) -> Juizo {
    let mut j = Juizo { emissoes: vec![], modelos: vec![], partida: vec![] };
    let ferramentas: BTreeMap<&str, &ToolDecl> = m
        .items
        .iter()
        .filter_map(|i| if let Item::Tool(t) = i { Some((t.name.name.as_str(), t)) } else { None })
        .collect();
    let mut rotas = BTreeMap::new();
    let mut prefixos = BTreeMap::new();
    let mut ligadas = BTreeSet::new();
    let mut binds = Vec::new();

    for i in &m.items {
        match i {
            Item::Model(md) => {
                let r = match md.contract_label() {
                    Some(l) if man.modelos.contains_key(&l) => Ok(()),
                    Some(l) => Err(Motivo::ModeloNaoAutorizado(l)),
                    None => Err(Motivo::ModeloNaoAutorizado(format!("{} (sem identidade de contrato)", md.name.name))),
                };
                j.modelos.push((md.name.name.clone(), r));
            }
            Item::Bind(b) => binds.push(b),
            _ => {}
        }
    }

    for b in &binds {
        let nomes: Vec<String> =
            b.routes.iter().map(|(t, _)| t.name.clone()).chain(b.calls.iter().map(|(t, _)| t.name.clone())).collect();
        ligadas.extend(nomes.iter().cloned());
        let falha = |motivo: Motivo| -> Vec<Emissao> {
            nomes
                .iter()
                .map(|t| Emissao {
                    ligacao: Some(b.name.name.clone()),
                    ferramenta: t.clone(),
                    papel: Papel::Principal,
                    rota: None,
                    resultado: Err(motivo.clone()),
                })
                .collect()
        };
        if b.mcp.is_some() {
            j.emissoes.extend(falha(Motivo::Mcp));
            continue;
        }
        let Some(lig) = man.ligacoes.get(&b.name.name) else {
            j.emissoes.extend(falha(Motivo::SemDominio));
            continue;
        };
        if lig.credencial != b.auth {
            j.emissoes.extend(falha(Motivo::CredencialDivergente {
                declarada: b.auth.clone(),
                manifesto: lig.credencial.clone(),
            }));
            continue;
        }
        let origem = &man.dominios[&lig.dominio];
        match &b.url {
            BindUrl::Lit(u) => {
                if origem_de_url(u) != Some((origem.clone(), lig.prefixo.clone())) {
                    j.emissoes.extend(falha(Motivo::OrigemDivergente(u.clone())));
                    continue;
                }
            }
            BindUrl::Env(v) => j.partida.push((b.name.name.clone(), v.clone(), origem.clone(), lig.prefixo.clone())),
        }
        prefixos.insert(b.name.name.clone(), lig.prefixo.clone());
        for (t, r) in &b.routes {
            rotas.insert(t.name.clone(), (*b, lig.dominio.clone(), r));
        }
    }

    let compensadores: BTreeSet<String> =
        ferramentas.values().filter_map(|t| t.compensator.as_ref().map(|c| c.name.clone())).collect();
    let cx =
        Ctx { k, pi, ferramentas: ferramentas.clone(), rotas, prefixos, diretas: chamadas_diretas(m), compensadores };

    for t in ferramentas.values() {
        if !ligadas.contains(&t.name.name) {
            j.emissoes.push(Emissao {
                ligacao: None,
                ferramenta: t.name.name.clone(),
                papel: Papel::Principal,
                rota: None,
                resultado: Err(Motivo::SemLigacaoHttp),
            });
            continue;
        }
        let Some((b, d, _)) = cx.rotas.get(&t.name.name).map(|(b, d, r)| (*b, d.clone(), *r)) else { continue };
        j.emissoes.push(cx.principal(t));
        if let Some((_, f)) = b.finds.iter().find(|(n, _)| n.name == t.name.name) {
            j.emissoes.push(cx.administrativa(b, &d, t, f, Papel::Busca));
        }
        // a recuperação consulta `status` por chave mesmo quando há `.find` (revisão independente,
        // achado 1): toda ferramenta com chave numa ligação com `status` tem essa emissão
        if let (Some(s), true) = (&b.status, t.keyed()) {
            j.emissoes.push(cx.administrativa(b, &d, t, s, Papel::Status));
        }
        if let Some(c) = &t.compensator {
            j.emissoes.push(cx.compensacao(t, &c.name));
        }
    }
    j
}

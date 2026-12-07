//! O catálogo `K` (o que cada operação do provedor faz) e a tabela `Π` (o que cada rótulo de
//! efeito autoriza), lidos de documentos canônicos; e a resolução única de operação.

use crate::canonico::{self, chaves_exatas, Valor, ROTULO_K, ROTULO_K_V2, ROTULO_PI};
use crate::modelo::{Atomo, Campo, Escopo, Modo, Padrao};
use std::collections::{BTreeMap, BTreeSet};

/// O fato de desfazimento `u(o)` declarado pelo catálogo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Desfaz {
    SemEfeito,
    Por(String),
    Definitivo,
}

impl Desfaz {
    fn le(s: &str) -> Result<Desfaz, String> {
        match s {
            "sem-efeito" => Ok(Desfaz::SemEfeito),
            "definitivo" => Ok(Desfaz::Definitivo),
            _ => match s.strip_prefix("por:") {
                Some(o) if !o.is_empty() => Ok(Desfaz::Por(o.into())),
                _ => Err(format!("fato de desfazimento inválido `{s}` (sem-efeito | por:<operação> | definitivo)")),
            },
        }
    }
    pub fn nome(&self) -> String {
        match self {
            Desfaz::SemEfeito => "sem efeito persistente".into(),
            Desfaz::Por(o) => format!("desfaz por {o}"),
            Desfaz::Definitivo => "definitivo".into(),
        }
    }
}

/// Um segmento de caminho: literal ou variável (`{nome}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    Lit(String),
    Var,
}

/// Lê `/a/{x}/b`. Segmentos vazios, `.` e `..` são recusados.
pub fn le_caminho(p: &str) -> Result<Vec<Seg>, String> {
    let r = p.strip_prefix('/').ok_or_else(|| format!("caminho sem `/` inicial: `{p}`"))?;
    if r.is_empty() {
        return Ok(vec![]);
    }
    r.split('/')
        .map(|s| {
            if s.is_empty() || s == "." || s == ".." {
                Err(format!("segmento de caminho inválido em `{p}`"))
            } else if s.starts_with('{') && s.ends_with('}') {
                Ok(Seg::Var)
            } else if s.contains('{') || s.contains('}') {
                Err(format!("segmento parcialmente variável em `{p}`"))
            } else {
                Ok(Seg::Lit(s.into()))
            }
        })
        .collect()
}

pub const METODOS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

/// E7.2c: onde um campo do descritor fica na requisição.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Local {
    Caminho,
    Consulta,
    Corpo,
}

/// E7.2c: o tipo de valor de um campo do descritor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Texto,
    Inteiro,
    Booleano,
    Lista,
    Objeto,
}

impl Tipo {
    fn le(s: &str) -> Result<Tipo, String> {
        Ok(match s {
            "texto" => Tipo::Texto,
            "inteiro" => Tipo::Inteiro,
            "booleano" => Tipo::Booleano,
            "lista" => Tipo::Lista,
            "objeto" => Tipo::Objeto,
            _ => return Err(format!("tipo de campo desconhecido `{s}` (texto | inteiro | booleano | lista | objeto)")),
        })
    }
}

/// E7.2c: um campo do descritor fechado `δ(o)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampoDescrito {
    pub local: Local,
    pub tipo: Tipo,
    pub obrigatorio: bool,
    /// limites de um inteiro (inclusive), conferidos no valor concreto
    pub min: Option<i64>,
    pub max: Option<i64>,
    /// prefixo exigido de um texto (por exemplo `pi_` num identificador do provedor)
    pub prefixo: Option<String>,
}

/// E7.2c: o descritor fechado da operação: os campos permitidos, com local, tipo e obrigatoriedade.
/// Um campo fora da lista, um obrigatório ausente ou um valor do tipo errado é recusa no monitor.
pub type Descritor = BTreeMap<String, CampoDescrito>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operacao {
    pub id: String,
    pub dominio: String,
    pub metodo: String,
    pub caminho: Vec<Seg>,
    pub caminho_txt: String,
    pub efeitos: Vec<Atomo>,
    pub desfaz: Desfaz,
    /// E7.2c: os nomes das variáveis do caminho, na ordem (`{id}` → `id`)
    pub variaveis: Vec<String>,
    /// E7.2c: o descritor fechado (só em `K/v2`; `K/v1` não tem e não serve ao monitor)
    pub descritor: Option<Descritor>,
}

impl Operacao {
    pub fn so_observa(&self) -> bool {
        self.efeitos.iter().all(|a| a.modo == Modo::Observa)
    }
}

#[derive(Clone, Debug)]
pub struct Catalogo {
    pub operacoes: Vec<Operacao>,
    /// `H(rótulo_K ‖ 0 ‖ bytes)`: o que o manifesto fixa.
    pub hash: String,
}

fn le_escopo(v: &Valor, onde: &str) -> Result<Escopo, String> {
    let o = v.objeto().ok_or_else(|| format!("{onde}: escopo deve ser um objeto"))?;
    let mut e = Escopo::new();
    for (k, x) in o {
        let c = Campo::le(k)?;
        let x = x.texto().ok_or_else(|| format!("{onde}: valor do escopo `{k}` deve ser texto"))?;
        if e.insert(c, x.to_string()).is_some() {
            return Err(format!("{onde}: campo repetido no escopo `{k}`"));
        }
    }
    Ok(e)
}

fn texto<'a>(v: &'a Valor, k: &str, onde: &str) -> Result<&'a str, String> {
    v.campo(k).and_then(Valor::texto).ok_or_else(|| format!("{onde}: `{k}` deve ser texto"))
}

fn le_atomo(v: &Valor, dominio: Option<&str>, onde: &str) -> Result<Atomo, String> {
    let obrig: &[&str] =
        if dominio.is_some() { &["modo", "recurso", "escopo"] } else { &["modo", "dominio", "recurso", "escopo"] };
    chaves_exatas(v, obrig, &[], onde)?;
    let dom = match dominio {
        Some(d) => d.to_string(),
        None => texto(v, "dominio", onde)?.to_string(),
    };
    Ok(Atomo {
        modo: Modo::le(texto(v, "modo", onde)?)?,
        dominio: dom,
        recurso: Padrao::le(texto(v, "recurso", onde)?)?,
        escopo: le_escopo(v.campo("escopo").unwrap(), onde)?,
    })
}

/// Lê `campos` de uma operação de `K/v2`. Cada variável do caminho tem de estar descrita, com
/// local `caminho` e tipo texto (um segmento é sempre texto); nenhum outro campo pode ser de caminho.
fn le_descritor(v: &Valor, variaveis: &[String], onde: &str) -> Result<Descritor, String> {
    let o = v.objeto().ok_or_else(|| format!("{onde}: `campos` deve ser um objeto"))?;
    let mut d = Descritor::new();
    for (nome, c) in o {
        let w = format!("{onde}.campos.{nome}");
        chaves_exatas(c, &["local", "tipo", "obrigatorio"], &["min", "max", "prefixo"], &w)?;
        let local = match texto(c, "local", &w)? {
            "caminho" => Local::Caminho,
            "consulta" => Local::Consulta,
            "corpo" => Local::Corpo,
            x => return Err(format!("{w}: local desconhecido `{x}` (caminho | consulta | corpo)")),
        };
        let tipo = Tipo::le(texto(c, "tipo", &w)?)?;
        let obrigatorio = match c.campo("obrigatorio") {
            Some(Valor::Bool(b)) => *b,
            _ => return Err(format!("{w}: `obrigatorio` deve ser booleano")),
        };
        let int = |k: &str| -> Result<Option<i64>, String> {
            match c.campo(k) {
                None => Ok(None),
                Some(x) => x.int().map(Some).ok_or_else(|| format!("{w}: `{k}` deve ser inteiro")),
            }
        };
        let (min, max) = (int("min")?, int("max")?);
        let prefixo = match c.campo("prefixo") {
            None => None,
            Some(x) => Some(x.texto().ok_or_else(|| format!("{w}: `prefixo` deve ser texto"))?.to_string()),
        };
        if (min.is_some() || max.is_some()) && tipo != Tipo::Inteiro {
            return Err(format!("{w}: limites só para inteiro"));
        }
        if min.zip(max).is_some_and(|(a, b)| a > b) {
            return Err(format!("{w}: limite mínimo acima do máximo"));
        }
        if prefixo.is_some() && tipo != Tipo::Texto {
            return Err(format!("{w}: prefixo só para texto"));
        }
        let eh_var = variaveis.contains(nome);
        if eh_var != (local == Local::Caminho) {
            return Err(format!("{w}: só as variáveis do caminho têm local `caminho`, e toda variável o tem"));
        }
        if local == Local::Caminho && (tipo != Tipo::Texto || !obrigatorio) {
            return Err(format!("{w}: variável de caminho é texto obrigatório"));
        }
        if local == Local::Consulta && !matches!(tipo, Tipo::Texto | Tipo::Inteiro | Tipo::Booleano) {
            return Err(format!("{w}: campo de consulta é texto, inteiro ou booleano"));
        }
        d.insert(nome.clone(), CampoDescrito { local, tipo, obrigatorio, min, max, prefixo });
    }
    if let Some(x) = variaveis.iter().find(|x| !d.contains_key(*x)) {
        return Err(format!("{onde}: variável de caminho `{x}` sem descrição em `campos`"));
    }
    Ok(d)
}

impl Catalogo {
    /// Todo o catálogo tem descritor fechado (`K/v2`): a condição do monitor.
    pub fn descrito(&self) -> bool {
        self.operacoes.iter().all(|o| o.descritor.is_some())
    }

    pub fn le(bytes: &[u8]) -> Result<Catalogo, String> {
        let v = canonico::le(bytes)?;
        chaves_exatas(&v, &["fmt", "operacoes"], &[], "K")?;
        let fmt = texto(&v, "fmt", "K")?;
        let v2 = fmt == ROTULO_K_V2;
        if fmt != ROTULO_K && !v2 {
            return Err(format!("K: formato incompatível (esperado `{ROTULO_K}` ou `{ROTULO_K_V2}`)"));
        }
        let mut ops = Vec::new();
        let mut ids = BTreeSet::new();
        for (i, o) in
            v.campo("operacoes").and_then(Valor::lista).ok_or("K: `operacoes` deve ser uma lista")?.iter().enumerate()
        {
            let onde = format!("K.operacoes[{i}]");
            if v2 {
                chaves_exatas(o, &["id", "dominio", "metodo", "caminho", "efeitos", "desfaz", "campos"], &[], &onde)?;
            } else {
                chaves_exatas(o, &["id", "dominio", "metodo", "caminho", "efeitos", "desfaz"], &[], &onde)?;
            }
            let id = texto(o, "id", &onde)?.to_string();
            if !ids.insert(id.clone()) {
                return Err(format!("{onde}: operação repetida `{id}`"));
            }
            let dominio = texto(o, "dominio", &onde)?.to_string();
            let metodo = texto(o, "metodo", &onde)?.to_string();
            if !METODOS.contains(&metodo.as_str()) {
                return Err(format!("{onde}: método desconhecido `{metodo}`"));
            }
            let caminho_txt = texto(o, "caminho", &onde)?.to_string();
            let caminho = le_caminho(&caminho_txt)?;
            let efeitos = o
                .campo("efeitos")
                .and_then(Valor::lista)
                .ok_or_else(|| format!("{onde}: `efeitos` deve ser uma lista"))?
                .iter()
                .map(|a| le_atomo(a, Some(&dominio), &onde))
                .collect::<Result<Vec<_>, _>>()?;
            if efeitos.is_empty() {
                return Err(format!("{onde}: operação sem efeito declarado (use um átomo observe)"));
            }
            let desfaz = Desfaz::le(texto(o, "desfaz", &onde)?)?;
            let altera = efeitos.iter().any(|a| a.modo == Modo::Altera);
            if altera == (desfaz == Desfaz::SemEfeito) {
                return Err(format!(
                    "{onde}: `sem-efeito` exige só átomos observe, e uma operação só de observação é `sem-efeito`"
                ));
            }
            let variaveis: Vec<String> = caminho_txt
                .split('/')
                .filter_map(|x| x.strip_prefix('{').and_then(|x| x.strip_suffix('}')))
                .map(str::to_string)
                .collect();
            // (só no K/v2: o v1 não nomeia variáveis, e a leitura dele não muda)
            if v2
                && (variaveis.iter().any(|x| x.is_empty())
                    || variaveis.iter().collect::<BTreeSet<_>>().len() != variaveis.len())
            {
                return Err(format!("{onde}: variável de caminho sem nome ou repetida"));
            }
            let descritor = if v2 { Some(le_descritor(o.campo("campos").unwrap(), &variaveis, &onde)?) } else { None };
            ops.push(Operacao { id, dominio, metodo, caminho, caminho_txt, efeitos, desfaz, variaveis, descritor });
        }
        for o in &ops {
            if let Desfaz::Por(c) = &o.desfaz {
                let alvo = ops
                    .iter()
                    .find(|x| &x.id == c)
                    .ok_or_else(|| format!("K: `{}` desfaz por `{c}`, ausente", o.id))?;
                // o desfazedor altera o mundo: uma leitura nunca desfaz (revisão independente, achado 4)
                if alvo.dominio != o.dominio || alvo.id == o.id || alvo.so_observa() {
                    return Err(format!(
                        "K: `{}` desfaz por `{c}`, de outro domínio, ela mesma ou só de leitura",
                        o.id
                    ));
                }
            }
        }
        let rotulo = if v2 { ROTULO_K_V2 } else { ROTULO_K };
        Ok(Catalogo { operacoes: ops, hash: canonico::hash_dominio(rotulo, bytes) })
    }

    pub fn op(&self, id: &str) -> Option<&Operacao> {
        self.operacoes.iter().find(|o| o.id == id)
    }

    /// `res(d, método, caminho)`: a operação única cuja rota contém a rota dada.
    pub fn resolve(&self, dominio: &str, metodo: &str, caminho: &[Seg]) -> Resolucao<'_> {
        let mut pode = Vec::new();
        let mut certa = Vec::new();
        for o in self.operacoes.iter().filter(|o| o.dominio == dominio && o.metodo == metodo) {
            match casa_caminho(&o.caminho, caminho) {
                Casamento::Nao => {}
                Casamento::Talvez => pode.push(o),
                Casamento::Sim => {
                    pode.push(o);
                    certa.push(o)
                }
            }
        }
        match (pode.len(), certa.len()) {
            (0, _) => Resolucao::Ausente,
            (1, 1) => Resolucao::Unica(certa[0]),
            (1, _) => Resolucao::Parcial(pode[0].id.clone()),
            _ => Resolucao::Ambigua(pode.iter().map(|o| o.id.clone()).collect()),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Resolucao<'a> {
    Unica(&'a Operacao),
    Ausente,
    /// a rota só cai na operação para alguns valores de suas variáveis
    Parcial(String),
    Ambigua(Vec<String>),
}

enum Casamento {
    Nao,
    Talvez,
    Sim,
}

/// `Sim`: todo caminho da rota cai na operação. `Talvez`: algum cai. `Nao`: nenhum.
fn casa_caminho(cat: &[Seg], rota: &[Seg]) -> Casamento {
    if cat.len() != rota.len() {
        return Casamento::Nao;
    }
    let mut certo = true;
    for (c, r) in cat.iter().zip(rota) {
        match (c, r) {
            (Seg::Var, _) => {}
            (Seg::Lit(a), Seg::Lit(b)) if a == b => {}
            (Seg::Lit(_), Seg::Lit(_)) => return Casamento::Nao,
            (Seg::Lit(_), Seg::Var) => certo = false,
        }
    }
    if certo {
        Casamento::Sim
    } else {
        Casamento::Talvez
    }
}

#[derive(Clone, Debug)]
pub struct TabelaPi {
    pub efeitos: BTreeMap<String, Vec<Atomo>>,
    pub hash: String,
}

impl TabelaPi {
    pub fn le(bytes: &[u8]) -> Result<TabelaPi, String> {
        let v = canonico::le(bytes)?;
        chaves_exatas(&v, &["fmt", "efeitos"], &[], "Π")?;
        if texto(&v, "fmt", "Π")? != ROTULO_PI {
            return Err(format!("Π: formato incompatível (esperado `{ROTULO_PI}`)"));
        }
        let mut efeitos = BTreeMap::new();
        for (e, l) in v.campo("efeitos").and_then(Valor::objeto).ok_or("Π: `efeitos` deve ser um objeto")? {
            let onde = format!("Π.efeitos.{e}");
            let atomos = l
                .lista()
                .ok_or_else(|| format!("{onde}: deve ser uma lista"))?
                .iter()
                .map(|a| le_atomo(a, None, &onde))
                .collect::<Result<Vec<_>, _>>()?;
            efeitos.insert(e.clone(), atomos);
        }
        Ok(TabelaPi { efeitos, hash: canonico::hash_dominio(ROTULO_PI, bytes) })
    }

    /// `Π(E)` para um conjunto de rótulos: a união. Um rótulo ausente de Π não autoriza nada.
    pub fn de(&self, rotulos: &[String]) -> Vec<Atomo> {
        rotulos.iter().filter_map(|e| self.efeitos.get(e)).flatten().cloned().collect()
    }
}

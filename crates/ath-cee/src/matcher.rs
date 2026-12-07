//! O decisor puro de requisições (o núcleo do futuro monitor, E7.2c). Recebe o registro canônico
//! da requisição **já montada** e diz se ela cabe em Π. Não faz rede, não lê ambiente, não guarda
//! estado. Não está ligado ao ARX nesta etapa.
//!
//! A decisão é semântica, independente do algoritmo do juízo estático: a requisição cai numa
//! operação única do catálogo, e cada átomo `a` de `K(o)` tem em `Π(E)` uma testemunha `b` com o
//! mesmo modo e domínio, `ρ_a ⊑ ρ_b`, `r ⊨ φ_a` e `r ⊨ φ_b`.

use crate::canonico::Valor;
use crate::catalogo::{Catalogo, Desfaz, Resolucao, Seg, TabelaPi, METODOS};
use crate::juizo::Papel;
use crate::manifesto::{Manifesto, Origem};
use crate::modelo::{satisfaz, Campo};
use std::collections::BTreeMap;

/// Os cabeçalhos que o registro carrega. A credencial nunca entra no registro.
pub const CABECALHOS: [&str; 5] = ["accept", "aletheia-compensates", "content-type", "idempotency-key", "user-agent"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Corpo {
    Vazio,
    Form(Vec<(String, String)>),
    Json(Valor),
}

/// O registro canônico de uma requisição.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registro {
    origem: Origem,
    metodo: String,
    segmentos: Vec<String>,
    consulta: Vec<(String, String)>,
    cabecalhos: Vec<(String, String)>,
    corpo: Corpo,
}

fn unicas(xs: &[(String, String)]) -> bool {
    let mut ks: Vec<&String> = xs.iter().map(|(k, _)| k).collect();
    ks.sort();
    ks.windows(2).all(|w| w[0] != w[1])
}

impl Registro {
    /// Monta e valida: segmentos já decodificados (`.`, `..` e vazios recusados), chaves de
    /// consulta, de formulário e de cabeçalho sem repetição, cabeçalhos da lista fechada (em
    /// minúsculas), corpo JSON só como objeto.
    pub fn novo(
        origem: Origem,
        metodo: &str,
        segmentos: Vec<String>,
        mut consulta: Vec<(String, String)>,
        cabecalhos: Vec<(String, String)>,
        corpo: Corpo,
    ) -> Result<Registro, String> {
        if !METODOS.contains(&metodo) {
            return Err(format!("método `{metodo}` fora da lista"));
        }
        // segmentos já decodificados: um `/` (vindo de `%2F`) ou `\\` mudaria a operação para quem
        // decodifica de novo; controle nunca é caminho
        if segmentos.iter().any(|s| {
            s.is_empty() || s == "." || s == ".." || s.chars().any(|c| c == '/' || c == '\\' || c.is_control())
        }) {
            return Err("segmento de caminho vazio, `.`, `..` ou com `/`, `\\` ou caractere de controle".into());
        }
        if !unicas(&consulta) {
            return Err("chave de consulta repetida".into());
        }
        consulta.sort();
        let mut cab: Vec<(String, String)> = Vec::new();
        for (k, v) in cabecalhos {
            let k = k.to_ascii_lowercase();
            if !CABECALHOS.contains(&k.as_str()) {
                return Err(format!("cabeçalho `{k}` fora da lista fechada"));
            }
            cab.push((k, v));
        }
        if !unicas(&cab) {
            return Err("cabeçalho repetido".into());
        }
        cab.sort();
        match &corpo {
            Corpo::Form(f) if !unicas(f) => return Err("campo de formulário repetido".into()),
            Corpo::Json(v) => match v.objeto() {
                None => return Err("corpo JSON deve ser um objeto".into()),
                Some(o) => {
                    let ks: Vec<(String, String)> = o.iter().map(|(k, _)| (k.clone(), String::new())).collect();
                    if !unicas(&ks) {
                        return Err("chave repetida no corpo JSON".into());
                    }
                }
            },
            _ => {}
        }
        Ok(Registro { origem, metodo: metodo.into(), segmentos, consulta, cabecalhos: cab, corpo })
    }

    /// Os campos observáveis da requisição, para os escopos.
    pub fn campos(&self) -> BTreeMap<Campo, String> {
        let mut m = BTreeMap::new();
        for (k, v) in &self.consulta {
            m.insert(Campo::Consulta(k.clone()), v.clone());
        }
        for (k, v) in &self.cabecalhos {
            m.insert(Campo::Cabecalho(k.clone()), v.clone());
        }
        match &self.corpo {
            Corpo::Vazio => {}
            Corpo::Form(f) => {
                for (k, v) in f {
                    m.insert(Campo::Corpo(k.clone()), v.clone());
                }
            }
            Corpo::Json(v) => {
                for (k, x) in v.objeto().unwrap_or_default() {
                    // só texto de primeiro nível: `1`, `true` e `"1"` não se confundem, e aninhados
                    // não satisfazem escopo algum
                    let Valor::Texto(s) = x else { continue };
                    let s = s.clone();
                    m.insert(Campo::Corpo(k.clone()), s);
                }
            }
        }
        m
    }
}

/// Quem emite a requisição, como o monitor sabe (nunca pelo conteúdo da requisição).
#[derive(Clone, Debug)]
pub enum Emissor {
    Ferramenta {
        ligacao: String,
        efeitos: Vec<String>,
        papel: Papel,
    },
    /// O canal de inferência: autoridade própria pelo manifesto, não `observe`, sem Cap[E].
    Inferencia {
        contrato: String,
    },
}

/// A decisão. Só este módulo constrói `Decidido`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decidido {
    operacao: Option<String>,
}

impl Decidido {
    pub fn operacao(&self) -> Option<&str> {
        self.operacao.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decisao {
    Permitida(Decidido),
    Recusada(String),
}

pub fn decide(r: &Registro, quem: &Emissor, k: &Catalogo, pi: &TabelaPi, man: &Manifesto) -> Decisao {
    let rec = |s: String| Decisao::Recusada(s);
    let (ligacao, efeitos, papel) = match quem {
        Emissor::Inferencia { contrato } => {
            return match man.modelos.get(contrato) {
                Some(o) if *o == r.origem => Decisao::Permitida(Decidido { operacao: None }),
                Some(_) => rec(format!("canal de inferência `{contrato}` para outra origem")),
                None => rec(format!("contrato `{contrato}` sem autoridade no manifesto")),
            }
        }
        Emissor::Ferramenta { ligacao, efeitos, papel } => (ligacao, efeitos, papel),
    };
    let Some(lig) = man.ligacoes.get(ligacao) else { return rec(format!("ligação `{ligacao}` sem domínio")) };
    if man.dominios.get(&lig.dominio) != Some(&r.origem) {
        return rec(format!("origem {} fora do domínio `{}`", r.origem, lig.dominio));
    }
    if !r.segmentos.starts_with(&lig.prefixo) {
        return rec(format!("caminho fora do prefixo da ligação `{ligacao}`"));
    }
    let segs: Vec<Seg> = r.segmentos.iter().map(|s| Seg::Lit(s.clone())).collect();
    let o = match k.resolve(&lig.dominio, &r.metodo, &segs) {
        Resolucao::Unica(o) => o,
        Resolucao::Ausente => return rec("nenhuma operação do catálogo".into()),
        Resolucao::Parcial(_) | Resolucao::Ambigua(_) => return rec("operação ambígua no catálogo".into()),
    };
    if matches!(papel, Papel::Status | Papel::Busca) && (!o.so_observa() || o.desfaz != Desfaz::SemEfeito) {
        return rec(format!("consulta administrativa em `{}`, que altera o mundo", o.id));
    }
    let c = r.campos();
    let permitidos = pi.de(efeitos);
    for a in &o.efeitos {
        if !satisfaz(&c, &a.escopo) {
            return rec(format!("requisição fora do escopo declarado de {a}"));
        }
        let ok = permitidos.iter().any(|b| {
            b.modo == a.modo && b.dominio == a.dominio && a.recurso.contido(&b.recurso) && satisfaz(&c, &b.escopo)
        });
        if !ok {
            return rec(format!("{a} fora de Π"));
        }
    }
    Decisao::Permitida(Decidido { operacao: Some(o.id.clone()) })
}

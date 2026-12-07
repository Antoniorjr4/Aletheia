//! O decisor puro de requisições (o núcleo do monitor, E7.2c). Recebe o registro canônico da
//! requisição **já montada** e diz se ela cabe em Π. Não faz rede, não lê ambiente, não guarda
//! estado. O monitor ([`crate::monitor`]) é quem o usa em cada requisição e vincula o veredito à
//! requisição, à autoridade e ao contexto (o tipo `Decidido`).
//!
//! A decisão é semântica, independente do algoritmo do juízo estático: a requisição cai numa
//! operação única do catálogo, e cada átomo `a` de `K(o)` tem em `Π(E)` uma testemunha `b` com o
//! mesmo modo e domínio, `ρ_a ⊑ ρ_b`, `r ⊨ φ_a` e `r ⊨ φ_b`.

use crate::canonico::{self, Valor, ROTULO_REQUISICAO};
use crate::catalogo::{Catalogo, Desfaz, Local, Operacao, Resolucao, Seg, TabelaPi, Tipo, METODOS};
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
            if v.chars().any(|c| c.is_control()) {
                return Err(format!("cabeçalho `{k}` com caractere de controle"));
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

/// Codificação de um segmento ou de um par de consulta: tudo que não é não reservado (RFC 3986,
/// seção 2.3) vai em `%XX`. É a mesma do `bind` desde a RC6, e a única do emissor governado.
pub fn codifica(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// E7.2c: a requisição como sai pelo fio, serializada **só** a partir do registro decidido, por um
/// único serializador determinístico. A credencial não está aqui: o monitor a acrescenta depois
/// da decisão, no momento da emissão.
#[derive(Debug, PartialEq, Eq)]
pub struct Fio {
    pub metodo: String,
    /// origem, caminho codificado por segmento e consulta em ordem
    pub url: String,
    /// em minúsculas, na ordem do registro
    pub cabecalhos: Vec<(String, String)>,
    pub corpo: Vec<u8>,
}

impl Registro {
    pub fn origem(&self) -> &Origem {
        &self.origem
    }
    pub fn metodo(&self) -> &str {
        &self.metodo
    }
    pub fn segmentos(&self) -> &[String] {
        &self.segmentos
    }
    pub fn consulta(&self) -> &[(String, String)] {
        &self.consulta
    }
    pub fn cabecalhos(&self) -> &[(String, String)] {
        &self.cabecalhos
    }
    pub fn corpo(&self) -> &Corpo {
        &self.corpo
    }

    /// O registro como documento canônico (é o que o resumo cobre).
    pub fn canonico(&self) -> Valor {
        let pares = |xs: &[(String, String)]| {
            Valor::Lista(
                xs.iter().map(|(k, v)| Valor::Lista(vec![Valor::Texto(k.clone()), Valor::Texto(v.clone())])).collect(),
            )
        };
        let corpo = match &self.corpo {
            Corpo::Vazio => Valor::Objeto(vec![("vazio".into(), Valor::Bool(true))]),
            Corpo::Form(f) => Valor::Objeto(vec![("form".into(), pares(f))]),
            Corpo::Json(v) => Valor::Objeto(vec![("json".into(), v.clone())]),
        };
        Valor::Objeto(vec![
            ("cabecalhos".into(), pares(&self.cabecalhos)),
            ("caminho".into(), Valor::Lista(self.segmentos.iter().cloned().map(Valor::Texto).collect())),
            ("consulta".into(), pares(&self.consulta)),
            ("corpo".into(), corpo),
            ("metodo".into(), Valor::Texto(self.metodo.clone())),
            ("origem".into(), Valor::Texto(self.origem.to_string())),
        ])
    }

    /// `d = H(rótulo_requisicao ‖ 0 ‖ registro canônico)`.
    pub fn resumo(&self) -> String {
        canonico::hash_dominio(ROTULO_REQUISICAO, canonico::serializa(&self.canonico()).as_bytes())
    }

    /// O único serializador do emissor governado. Determinístico: o mesmo registro dá os mesmos
    /// bytes. O corpo JSON sai na forma canônica; o formulário, na ordem do registro.
    pub fn fio(&self) -> Fio {
        let mut url = self.origem.to_string();
        for s in &self.segmentos {
            url.push('/');
            url.push_str(&codifica(s));
        }
        if self.segmentos.is_empty() {
            url.push('/');
        }
        if !self.consulta.is_empty() {
            let q: Vec<String> =
                self.consulta.iter().map(|(k, v)| format!("{}={}", codifica(k), codifica(v))).collect();
            url.push('?');
            url.push_str(&q.join("&"));
        }
        let corpo = match &self.corpo {
            Corpo::Vazio => Vec::new(),
            Corpo::Form(f) => f
                .iter()
                .map(|(k, v)| format!("{}={}", codifica(k), codifica(v)))
                .collect::<Vec<_>>()
                .join("&")
                .into_bytes(),
            Corpo::Json(v) => canonico::serializa(v).into_bytes(),
        };
        Fio { metodo: self.metodo.clone(), url, cabecalhos: self.cabecalhos.clone(), corpo }
    }
}

/// E7.2c: o registro casa com o descritor fechado `δ(o)`: nenhum campo a mais, todo obrigatório
/// presente, cada valor do tipo e nos limites declarados. As variáveis do caminho são lidas nas
/// posições de `{nome}` do caminho do catálogo.
pub fn confere_descritor(o: &Operacao, r: &Registro) -> Result<(), String> {
    let Some(d) = &o.descritor else {
        return Err(format!("`{}` não tem descritor fechado (catálogo K/v1)", o.id));
    };
    // os valores concretos, por (local, nome)
    let mut vistos: Vec<(Local, String, Valor)> = Vec::new();
    for (i, s) in o.caminho_txt.split('/').skip(1).enumerate() {
        if let Some(n) = s.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
            let v = r.segmentos.get(i).ok_or("caminho mais curto que o da operação")?;
            vistos.push((Local::Caminho, n.to_string(), Valor::Texto(v.clone())));
        }
    }
    let pelo_texto = |v: &str| Valor::Texto(v.to_string());
    for (k, v) in &r.consulta {
        vistos.push((Local::Consulta, k.clone(), pelo_texto(v)));
    }
    match &r.corpo {
        Corpo::Vazio => {}
        Corpo::Form(f) => vistos.extend(f.iter().map(|(k, v)| (Local::Corpo, k.clone(), pelo_texto(v)))),
        Corpo::Json(v) => {
            vistos.extend(v.objeto().unwrap_or_default().iter().map(|(k, x)| (Local::Corpo, k.clone(), x.clone())))
        }
    }
    // consulta e formulário só carregam texto: inteiro e booleano são lidos do texto
    let textual = !matches!(r.corpo, Corpo::Json(_));
    for (local, nome, v) in &vistos {
        let Some(c) = d.get(nome).filter(|c| c.local == *local) else {
            return Err(format!("campo `{nome}` fora do descritor de `{}`", o.id));
        };
        let lido = match (c.tipo, v) {
            (Tipo::Texto, Valor::Texto(_)) => v.clone(),
            (Tipo::Inteiro, Valor::Int(_)) => v.clone(),
            (Tipo::Booleano, Valor::Bool(_)) => v.clone(),
            (Tipo::Lista, Valor::Lista(_)) | (Tipo::Objeto, Valor::Objeto(_)) => v.clone(),
            (Tipo::Inteiro, Valor::Texto(t)) if textual || *local != Local::Corpo => match inteiro_texto(t) {
                Some(n) => Valor::Int(n),
                None => return Err(format!("campo `{nome}` não é inteiro")),
            },
            (Tipo::Booleano, Valor::Texto(t))
                if (textual || *local != Local::Corpo) && (t == "true" || t == "false") =>
            {
                Valor::Bool(t == "true")
            }
            _ => return Err(format!("campo `{nome}` com valor de outro tipo")),
        };
        if let Valor::Int(n) = lido {
            if c.min.is_some_and(|m| n < m) || c.max.is_some_and(|m| n > m) {
                return Err(format!("campo `{nome}` fora dos limites do descritor"));
            }
        }
        if let (Some(p), Valor::Texto(t)) = (&c.prefixo, &lido) {
            if !t.starts_with(p.as_str()) {
                return Err(format!("campo `{nome}` sem o prefixo exigido"));
            }
        }
    }
    for (nome, c) in d.iter().filter(|(_, c)| c.obrigatorio) {
        if !vistos.iter().any(|(l, n, _)| *l == c.local && n == nome) {
            return Err(format!("campo obrigatório `{nome}` ausente"));
        }
    }
    Ok(())
}

/// Um inteiro em forma decimal canônica (sem sinal `+`, sem zeros à esquerda, dentro de ±(2⁵³−1)).
fn inteiro_texto(t: &str) -> Option<i64> {
    let n: i64 = t.parse().ok()?;
    (n.to_string() == t && n.abs() <= canonico::INT_MAX).then_some(n)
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

/// O veredito puro de uma requisição (só este módulo o constrói). Não autoriza emissão por si:
/// quem emite é o monitor, que vincula o veredito à requisição, à autoridade e ao contexto
/// ([`crate::monitor::Decidido`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Veredito {
    operacao: Option<String>,
}

impl Veredito {
    pub fn operacao(&self) -> Option<&str> {
        self.operacao.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decisao {
    Permitida(Veredito),
    Recusada(String),
}

pub fn decide(r: &Registro, quem: &Emissor, k: &Catalogo, pi: &TabelaPi, man: &Manifesto) -> Decisao {
    let rec = |s: String| Decisao::Recusada(s);
    let (ligacao, efeitos, papel) = match quem {
        Emissor::Inferencia { contrato } => {
            return match man.modelos.get(contrato) {
                Some(o) if *o == r.origem => Decisao::Permitida(Veredito { operacao: None }),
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
    Decisao::Permitida(Veredito { operacao: Some(o.id.clone()) })
}

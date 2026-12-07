//! **E7.2c: a execução certificada no `athc`.** A configuração vem só de opções do executor
//! (`--cee`, `--cee-k`, `--cee-pi`, `--cee-manifesto`, `--cee-chave`, `--cee-estado`,
//! `--cee-revogacao`, `--cee-decisoes`): nada do programa, do Codex ou do modelo.
//!
//! A partida certificada, nesta ordem, antes de qualquer emissão:
//!
//! 1. abre K, Π e o manifesto v2 (assinatura, vínculo, validade);
//! 2. fixa o binário `ath-flow`: o SHA-256 do arquivo tem de ser o do manifesto, e o verificador
//!    passa a exigir esse binário (`ATH_FLOW`, `ATH_REQUIRE_FLOW`);
//! 3. compila o programa (verificador convencional) e refaz a CEE-S **no programa carregado**;
//! 4. confere as obrigações de partida (cada `env(*_URL)` resolve exatamente para a origem e o
//!    prefixo do manifesto);
//! 5. admite manifesto e revogação contra o estado persistido (sem provisionamento implícito);
//! 6. numa retomada, a execução tem de ter começado certificada (sem passar de um modo para o
//!    outro), e a autoridade original é carregada do armazém;
//! 7. instancia o monitor (diário durável) e faz a autoverificação.
//!
//! O primeiro estado é criado só por `athc cee-provisiona`, nunca por uma execução.

use arx::cee::{
    admite_partida, agente_governado, incorpora_revogacoes, le_revogacoes, Armazem, DiarioArquivo, VigenciaArquivo,
};
use ath_cee::canonico::Valor;
use ath_cee::catalogo::{Catalogo, TabelaPi};
use ath_cee::manifesto::{Execucao, Manifesto, Partida};
use ath_cee::monitor::{Contexto, Monitor, Original};
use ath_syntax::ast::Item;
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

pub struct Config {
    k: Vec<u8>,
    pi: Vec<u8>,
    man: Vec<u8>,
    chave: [u8; 32],
    estado: PathBuf,
    revogacao: PathBuf,
}

pub struct Abertos {
    pub k: Catalogo,
    pub pi: TabelaPi,
    pub man: Manifesto,
    cfg: Config,
}

pub struct Governada {
    pub monitor: Rc<RefCell<Monitor>>,
    pub agente: ureq::Agent,
    pub rotulos: BTreeMap<String, String>,
    pub head: Json,
}

pub fn agora() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// As opções `--cee-*` (sem `--cee`: `None`, e nenhuma `--cee-*` pode estar presente).
pub fn config(flags: &dyn Fn(&str) -> Option<String>) -> Result<Option<Config>, String> {
    let nomes = ["cee-k", "cee-pi", "cee-manifesto", "cee-chave", "cee-estado", "cee-revogacao"];
    let perfil = flags("cee");
    if perfil.is_none() {
        if let Some(n) = nomes.iter().chain(&["cee-decisoes"]).find(|n| flags(n).is_some()) {
            return Err(format!("`--{n}` sem `--cee certificado`: nenhuma execução certificada foi pedida"));
        }
        return Ok(None);
    }
    match perfil.as_deref() {
        Some("certificado") => {}
        Some("certificado+sc") => {
            return Err(
                "`--cee certificado+sc` exige a segregação de credenciais (E7.2d), que não está implementada; nada foi executado"
                    .into(),
            )
        }
        Some(o) => return Err(format!("`--cee` espera `certificado`, não `{o}`")),
        None => unreachable!(),
    }
    let p = |k: &str| flags(k).ok_or_else(|| format!("a execução certificada exige `--{k}`"));
    let ler = |k: &str| -> Result<Vec<u8>, String> {
        let f = p(k)?;
        std::fs::read(&f).map_err(|e| format!("{f}: {e}"))
    };
    let chave: [u8; 32] = ath_cee::canonico::de_hex(&p("cee-chave")?)
        .and_then(|b| b.try_into().ok())
        .ok_or("`--cee-chave` deve ser a chave pública Ed25519 do operador (64 dígitos hexadecimais)")?;
    Ok(Some(Config {
        k: ler("cee-k")?,
        pi: ler("cee-pi")?,
        man: ler("cee-manifesto")?,
        chave,
        estado: PathBuf::from(p("cee-estado")?),
        revogacao: PathBuf::from(p("cee-revogacao")?),
    }))
}

/// Passos 1 e 2: os documentos e o binário do fluxo, antes de compilar.
pub fn abre(cfg: Config) -> Result<Abertos, String> {
    // a cadeia de revogação é incorporada antes de qualquer outra recusa (CTO-01): manifesto fora
    // da validade, relógio, binário do fluxo, programa ou WAL não impedem que uma revogação válida
    // fique no estado de um domínio já provisionado (sem diretório de estado, não há domínio
    // provisionado nem o que incorporar, e nada é criado aqui)
    if cfg.estado.exists() {
        incorpora_revogacoes(&Armazem::abre(&cfg.estado)?, &cfg.chave, &le_revogacoes(&cfg.revogacao, &cfg.chave)?)?;
    }
    let k = Catalogo::le(&cfg.k).map_err(|e| format!("K: {e}"))?;
    let pi = TabelaPi::le(&cfg.pi).map_err(|e| format!("Π: {e}"))?;
    let man = Manifesto::abre(&cfg.man, &cfg.chave, &k, &pi, agora()).map_err(|e| e.to_string())?;
    let pol = man.politica.clone().ok_or("o manifesto não é v2: não serve a uma execução certificada")?;
    if man.execucao != Execucao::Certificado {
        return Err("o manifesto exige o perfil `certificado+sc` (E7.2d, não implementada)".into());
    }
    let bin = ath_check::flow::binary().ok_or("o verificador de fluxo `ath-flow` não foi encontrado")?;
    let bin = std::path::absolute(&bin).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&bin).map_err(|e| format!("`{}`: {e}", bin.display()))?;
    let h = ath_cee::canonico::hex(&Sha256::digest(&bytes));
    if h != pol.ath_flow {
        return Err(format!(
            "o binário `ath-flow` ({}) não é o fixado no manifesto (sha256 {h} ≠ {})",
            bin.display(),
            pol.ath_flow
        ));
    }
    // o verificador usa este binário e nenhum outro, e sem ele recusa (E0491)
    std::env::set_var("ATH_FLOW", &bin);
    std::env::set_var("ATH_REQUIRE_FLOW", "1");
    Ok(Abertos { k, pi, man, cfg })
}

/// O resíduo `R` do registro de decisão: as emissões admitidas e seus resíduos por requisição.
fn residuo(j: &ath_cee::juizo::Juizo) -> Valor {
    let t = |s: &str| Valor::Texto(s.to_string());
    Valor::Lista(
        j.emissoes
            .iter()
            .filter_map(|e| e.resultado.as_ref().ok().map(|a| (e, a)))
            .map(|(e, a)| {
                let res = a.obrigacoes.iter().filter(|(_, _, o)| matches!(o, ath_cee::modelo::Obrigacao::Residual(_)));
                Valor::Lista(vec![
                    t(&e.ferramenta),
                    t(&e.papel.to_string()),
                    t(&a.operacao),
                    Valor::Int(res.count() as i64),
                ])
            })
            .collect(),
    )
}

/// Passos 3 a 7, sobre o programa já compilado.
pub fn partida(
    a: Abertos,
    c: &athc::Compiled,
    run_id: &str,
    head: Option<&Json>,
    decisoes: PathBuf,
    timeout: f64,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Governada, String> {
    if let Some(u) = c.check.flow.iter().find(|u| matches!(u.state, ath_check::flow::State::Unavailable(_))) {
        return Err(format!("o fluxo de `{}` não foi decidido pelo `ath-flow` fixado", u.name()));
    }
    let j = ath_cee::juizo::julga(&c.module, &a.k, &a.pi, &a.man);
    if !j.certificado() {
        let mut why: Vec<String> = j
            .emissoes
            .iter()
            .filter_map(|e| e.resultado.as_ref().err().map(|m| format!("`{}` {}: {m}", e.ferramenta, e.papel)))
            .collect();
        why.extend(j.modelos.iter().filter_map(|(n, r)| r.as_ref().err().map(|m| format!("modelo `{n}`: {m}"))));
        return Err(format!("a CEE-S do programa carregado não certifica: {}", why.join("; ")));
    }
    for (b, v, o, pre) in &j.partida {
        let u = env(v).ok_or_else(|| format!("obrigação de partida: `{v}` (bind `{b}`) não está definida"))?;
        match ath_cee::juizo::origem_de_url(u.trim_end_matches('/')) {
            Some((o2, p2)) if &o2 == o && &p2 == pre => {}
            _ => {
                return Err(format!(
                    "obrigação de partida: `{v}` (bind `{b}`) não é a origem e o prefixo do manifesto ({o}{})",
                    pre.iter().map(|s| format!("/{s}")).collect::<String>()
                ))
            }
        }
    }
    // o cabeçalho do WAL é conferido antes de o estado mudar: uma retomada recusada não adota um
    // manifesto novo como vigente (o que pararia execuções concorrentes sob o anterior)
    if let Some(h) = head {
        let cee = h.get("cee").filter(|x| x.is_object()).ok_or(
            "a execução foi iniciada sem certificação CEE e não passa a certificada na retomada; nada foi executado",
        )?;
        if cee["perfil"].as_str() != Some("certificado") || cee["implantacao"].as_str() != Some(&a.man.implantacao) {
            return Err("o cabeçalho CEE do WAL é de outro perfil ou implantação".into());
        }
    }
    let armazem = Armazem::abre(&a.cfg.estado)?;
    let revs = le_revogacoes(&a.cfg.revogacao, &a.cfg.chave)?;
    admite_partida(&armazem, &a.man, Partida::Retomada, &revs, &agora)?;
    armazem.guarda(&a.man.hash, &a.cfg.man)?;
    armazem.guarda(&a.k.hash, &a.cfg.k)?;
    armazem.guarda(&a.pi.hash, &a.cfg.pi)?;
    // a retomada: a execução começou certificada, e a autoridade original vem do armazém
    let original = match head {
        None => None,
        Some(h) => {
            let cee = h.get("cee").filter(|x| x.is_object()).ok_or(
                "a execução foi iniciada sem certificação CEE e não passa a certificada na retomada; nada foi executado",
            )?;
            // perfil e implantação já conferidos acima, antes de o estado mudar
            let s = |k: &str| cee[k].as_str().map(String::from).ok_or(format!("cabeçalho CEE do WAL sem `{k}`"));
            let mh = s("manifesto")?;
            if mh == a.man.hash {
                None
            } else {
                let k0 = Catalogo::le(&armazem.documento(&s("k")?)?)?;
                let pi0 = TabelaPi::le(&armazem.documento(&s("pi")?)?)?;
                let b = armazem.documento(&mh)?;
                // a autoridade original vale como limite, não como validade: aberta no instante em
                // que foi emitida (a vigente é que precisa estar válida agora)
                let em = ath_cee::canonico::le(&b)
                    .ok()
                    .and_then(|v| v.campo("documento").and_then(|d| d.campo("emitido_em")).and_then(Valor::int))
                    .ok_or("manifesto original ilegível")?;
                let man0 = Manifesto::abre(&b, &a.cfg.chave, &k0, &pi0, em).map_err(|e| e.to_string())?;
                if man0.hash != mh {
                    return Err("o manifesto original guardado não confere".into());
                }
                Some(Original { k: k0, pi: pi0, man: man0 })
            }
        }
    };
    let d = ath_cee::manifesto::decisao(&c.codex.root, &a.man.hash, ath_cee::VERSAO, &residuo(&j));
    let ctx = Contexto {
        execucao: run_id.to_string(),
        decisao: d.clone(),
        manifesto: a.man.hash.clone(),
        original: original.as_ref().map_or(a.man.hash.clone(), |o| o.man.hash.clone()),
    };
    let diario = DiarioArquivo::abre(&decisoes)?;
    let vig = VigenciaArquivo {
        armazem: Armazem::abre(&a.cfg.estado)?,
        manifesto: a.man.clone(),
        revogacao: a.cfg.revogacao.clone(),
        relogio: Box::new(agora),
    };
    let head = json!({
        "perfil": "certificado",
        "implantacao": a.man.implantacao,
        "manifesto": original.as_ref().map_or(a.man.hash.clone(), |o| o.man.hash.clone()),
        "k": original.as_ref().map_or(a.k.hash.clone(), |o| o.k.hash.clone()),
        "pi": original.as_ref().map_or(a.pi.hash.clone(), |o| o.pi.hash.clone()),
        "decisao": d,
        "seq": a.man.seq,
    });
    let rotulos = c
        .module
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Model(md) => md.contract_label().map(|l| (md.name.name.clone(), l)),
            _ => None,
        })
        .collect();
    let mut m = Monitor::novo(a.k, a.pi, a.man, &j, ctx, Box::new(diario), Box::new(vig), original)?;
    m.autoteste()?;
    Ok(Governada { monitor: Rc::new(RefCell::new(m)), agente: agente_governado(timeout, env)?, rotulos, head })
}

/// `athc cee-provisiona`: o primeiro estado de um domínio de persistência, por decisão explícita
/// do operador. Recusa se já há estado (provisionar de novo permitiria voltar atrás).
pub fn provisiona(cfg: Config) -> Result<String, String> {
    // num domínio já provisionado (recusa adiante), a cadeia nova ainda é incorporada (CTO-01)
    if cfg.estado.exists() {
        incorpora_revogacoes(&Armazem::abre(&cfg.estado)?, &cfg.chave, &le_revogacoes(&cfg.revogacao, &cfg.chave)?)?;
    }
    let k = Catalogo::le(&cfg.k).map_err(|e| format!("K: {e}"))?;
    let pi = TabelaPi::le(&cfg.pi).map_err(|e| format!("Π: {e}"))?;
    let man = Manifesto::abre(&cfg.man, &cfg.chave, &k, &pi, agora()).map_err(|e| e.to_string())?;
    let armazem = Armazem::abre(&cfg.estado)?;
    let revs = le_revogacoes(&cfg.revogacao, &cfg.chave)?;
    let e = admite_partida(&armazem, &man, Partida::Provisionamento, &revs, &agora)?;
    armazem.guarda(&man.hash, &cfg.man)?;
    armazem.guarda(&k.hash, &cfg.k)?;
    armazem.guarda(&pi.hash, &cfg.pi)?;
    Ok(format!(
        "estado provisionado: implantação `{}`, manifesto seq {}, revogação elo {}",
        e.e.implantacao, e.e.seq_max, e.e.elo
    ))
}

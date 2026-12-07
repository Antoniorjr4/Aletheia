//! **O executor do monitor de referência (E7.2c).** O que o monitor puro (`ath_cee::monitor`)
//! pede ao executor: o diário durável, o estado persistido do manifesto e da revogação, a
//! vigência conferida a cada decisão, o transporte governado e o cofre de credenciais.
//!
//! * **Diário** (`DiarioArquivo`): JSONL encadeado (`ant` = hash da linha anterior, rótulo
//!   `aletheia/cee/diario/v1`); cada linha é gravada e sincronizada (`fsync`) antes de `grava`
//!   devolver `Ok`. Ao reabrir, o encadeamento é conferido e continua.
//! * **Estado** (`Armazem`): um arquivo por domínio de persistência `(implantação, chave do
//!   operador)`, com soma de conferência; toda atualização é ler-decidir-gravar sob trava
//!   exclusiva (`flock`), gravada num arquivo novo, sincronizada e renomeada por cima (atômica), com
//!   o diretório sincronizado. Os documentos aceitos (manifesto, K, Π) ficam por hash, para a
//!   autoridade original de uma retomada.
//! * **Vigência** (`VigenciaArquivo`): validade do manifesto, revogação relida a cada decisão
//!   (execuções longas), frescor, relógio que não recua abaixo do último instante persistido.
//! * **Transporte governado** (`agente_governado`): sem redirecionamento (3xx é resposta), sem
//!   proxy (nem o do ambiente), sem cabeçalhos automáticos (User-Agent, Accept, Accept-Encoding):
//!   o que sai é o registro decidido, mais a credencial e o enquadramento (Host, Content-Length).
//!
//! Hipóteses mantidas (não demonstradas aqui): o relógio local é lento ou errado só de forma
//! detectável por recuo (H-Rel); quem escreve no diretório de estado está na base confiável
//! (H-Est). **Não se alega resistência à restauração completa de um estado antigo**: trocar o
//! diretório inteiro por uma cópia anterior (estado, documentos e diário) não é detectável aqui.

use ath_cee::canonico::{self, de_hex, hex, Valor, ROTULO_DIARIO, ROTULO_ESTADO};
use ath_cee::manifesto::{
    admite_manifesto, admite_revogacao, revogacao_fresca, vigente_valido, Estado, Partida, Politica, Revogacao,
    ELO_ZERO,
};
use ath_cee::monitor::{Autoridade, Cofre, Diario, Vigencia};
use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

// ------------------------------------------------------------------------------------ diário

pub struct DiarioArquivo {
    f: File,
    i: u64,
    ant: String,
    /// só para os testes: falha de gravação a partir da linha `i`
    pub falha_em: Option<u64>,
}

fn linha_hash(linha: &str) -> String {
    canonico::hash_dominio(ROTULO_DIARIO, linha.as_bytes())
}

impl DiarioArquivo {
    /// Abre (ou cria) o diário. Um diário existente é conferido linha a linha: encadeamento,
    /// numeração e forma canônica. Uma última linha sem `\n` (escritor que morreu no meio) é
    /// recusada: o diário não é aparado em silêncio.
    pub fn abre(p: &Path) -> Result<DiarioArquivo, String> {
        let f = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(p)
            .map_err(|e| format!("diário `{}`: {e}", p.display()))?;
        let mut i = 0;
        let mut ant = ELO_ZERO.to_string();
        let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            return Err(format!("diário `{}` com a última linha incompleta", p.display()));
        }
        for l in BufReader::new(&bytes[..]).lines() {
            let l = l.map_err(|e| e.to_string())?;
            let v = canonico::le(l.as_bytes()).map_err(|e| format!("diário, linha {}: {e}", i + 1))?;
            if v.campo("i").and_then(Valor::int) != Some(i as i64 + 1)
                || v.campo("ant").and_then(Valor::texto) != Some(ant.as_str())
            {
                return Err(format!("diário `{}`: encadeamento rompido na linha {}", p.display(), i + 1));
            }
            i += 1;
            ant = linha_hash(&l);
        }
        Ok(DiarioArquivo { f, i, ant, falha_em: None })
    }

    pub fn linhas(&self) -> u64 {
        self.i
    }
}

impl Diario for DiarioArquivo {
    fn grava(&mut self, registro: &Valor) -> Result<(), String> {
        if self.falha_em.is_some_and(|n| self.i + 1 >= n) {
            return Err("falha de gravação simulada".into());
        }
        let linha = canonico::serializa(&Valor::Objeto(vec![
            ("ant".into(), Valor::Texto(self.ant.clone())),
            ("i".into(), Valor::Int(self.i as i64 + 1)),
            ("reg".into(), registro.clone()),
        ]));
        self.f
            .write_all(format!("{linha}\n").as_bytes())
            .and_then(|_| self.f.sync_data())
            .map_err(|e| format!("diário: {e}"))?;
        self.i += 1;
        self.ant = linha_hash(&linha);
        Ok(())
    }
}

// ------------------------------------------------------------------------------------ estado

/// O estado persistido: as regras puras de `ath_cee::manifesto::Estado` e o último instante
/// observado (para recusar relógio que recua).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstadoP {
    pub e: Estado,
    pub instante: i64,
}

fn estado_valor(p: &EstadoP) -> Valor {
    let t = |s: &str| Valor::Texto(s.to_string());
    Valor::Objeto(vec![
        ("cabeca".into(), t(&p.e.cabeca)),
        ("chave".into(), t(&hex(&p.e.chave))),
        ("elo".into(), Valor::Int(p.e.elo)),
        ("fmt".into(), t(ROTULO_ESTADO)),
        ("implantacao".into(), t(&p.e.implantacao)),
        ("instante".into(), Valor::Int(p.instante)),
        ("revogados".into(), Valor::Lista(p.e.revogados.iter().map(|h| t(h)).collect())),
        ("seq_max".into(), Valor::Int(p.e.seq_max)),
        ("seq_min".into(), Valor::Int(p.e.seq_min)),
        ("vigente".into(), t(&p.e.vigente)),
    ])
}

fn serializa_estado(p: &EstadoP) -> String {
    let v = estado_valor(p);
    let soma = canonico::hash_dominio(ROTULO_ESTADO, canonico::serializa(&v).as_bytes());
    let Valor::Objeto(mut o) = v else { unreachable!() };
    o.push(("soma".into(), Valor::Texto(soma)));
    canonico::serializa(&Valor::Objeto(o))
}

fn le_estado(bytes: &[u8]) -> Result<EstadoP, String> {
    let v = canonico::le(bytes)?;
    let Valor::Objeto(o) = &v else { return Err("estado não é objeto".into()) };
    let soma = v.campo("soma").and_then(Valor::texto).ok_or("estado sem soma")?.to_string();
    let sem: Vec<(String, Valor)> = o.iter().filter(|(k, _)| k != "soma").cloned().collect();
    if canonico::hash_dominio(ROTULO_ESTADO, canonico::serializa(&Valor::Objeto(sem)).as_bytes()) != soma {
        return Err("soma de conferência do estado não confere".into());
    }
    let tx = |k: &str| v.campo(k).and_then(Valor::texto).map(str::to_string).ok_or(format!("estado sem `{k}`"));
    let int = |k: &str| v.campo(k).and_then(Valor::int).ok_or(format!("estado sem `{k}`"));
    if tx("fmt")? != ROTULO_ESTADO {
        return Err("formato de estado desconhecido".into());
    }
    let chave: [u8; 32] = de_hex(&tx("chave")?).and_then(|b| b.try_into().ok()).ok_or("chave do estado inválida")?;
    let revogados = v
        .campo("revogados")
        .and_then(Valor::lista)
        .ok_or("estado sem `revogados`")?
        .iter()
        .map(|x| x.texto().map(str::to_string).ok_or("hash revogado não textual".to_string()))
        .collect::<Result<BTreeSet<_>, _>>()?;
    Ok(EstadoP {
        e: Estado {
            implantacao: tx("implantacao")?,
            chave,
            seq_max: int("seq_max")?,
            vigente: tx("vigente")?,
            elo: int("elo")?,
            cabeca: tx("cabeca")?,
            revogados,
            seq_min: int("seq_min")?,
        },
        instante: int("instante")?,
    })
}

/// Onde uma atualização do estado pode ser interrompida (testes de queda).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PontoFalha {
    /// o arquivo novo foi escrito, mas não sincronizado nem renomeado
    AntesDeSincronizar,
    /// sincronizado, mas não renomeado
    AntesDeRenomear,
    /// renomeado, mas o diretório não foi sincronizado
    DepoisDeRenomear,
}

/// O armazém do estado, num diretório da configuração do executor (nunca do programa).
pub struct Armazem {
    dir: PathBuf,
    /// testes de queda: a atualização para aqui (o processo "morre" sem completar)
    pub falha: Option<PontoFalha>,
}

fn id_dominio(implantacao: &str, chave: &[u8; 32]) -> String {
    // o nome do arquivo não carrega o texto da implantação: só o hash do par
    let v = Valor::Lista(vec![Valor::Texto(implantacao.into()), Valor::Texto(hex(chave))]);
    canonico::hash_dominio(ROTULO_ESTADO, canonico::serializa(&v).as_bytes())[..32].to_string()
}

fn sincroniza_dir(d: &Path) -> std::io::Result<()> {
    File::open(d)?.sync_all()
}

impl Armazem {
    pub fn abre(dir: &Path) -> Result<Armazem, String> {
        std::fs::create_dir_all(dir.join("docs")).map_err(|e| format!("estado `{}`: {e}", dir.display()))?;
        Ok(Armazem { dir: dir.to_path_buf(), falha: None })
    }

    fn arquivo(&self, implantacao: &str, chave: &[u8; 32]) -> PathBuf {
        self.dir.join(format!("estado-{}.json", id_dominio(implantacao, chave)))
    }

    /// Lê o estado do domínio. `Ok(None)`: nunca houve estado. Corrompido ou ilegível: `Err`
    /// (nunca tratado como primeiro uso).
    pub fn le(&self, implantacao: &str, chave: &[u8; 32]) -> Result<Option<EstadoP>, String> {
        let p = self.arquivo(implantacao, chave);
        match std::fs::read(&p) {
            Ok(b) => {
                let s = le_estado(&b).map_err(|e| format!("estado `{}` corrompido: {e}", p.display()))?;
                if s.e.implantacao != implantacao || &s.e.chave != chave {
                    return Err("estado de outro domínio de persistência".into());
                }
                Ok(Some(s))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("estado `{}`: {e}", p.display())),
        }
    }

    /// Ler-decidir-gravar sob trava exclusiva entre processos. `f` recebe o estado atual e devolve
    /// o novo (ou a recusa); o novo só vale depois de renomeado e com o diretório sincronizado.
    pub fn atualiza(
        &self,
        implantacao: &str,
        chave: &[u8; 32],
        f: impl FnOnce(Option<&EstadoP>) -> Result<EstadoP, String>,
    ) -> Result<EstadoP, String> {
        let trava = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join(format!("estado-{}.lock", id_dominio(implantacao, chave))))
            .map_err(|e| format!("trava do estado: {e}"))?;
        crate::lock::exclusive(&trava, true).map_err(|e| format!("trava do estado: {e}"))?;
        let atual = self.le(implantacao, chave)?;
        let novo = f(atual.as_ref())?;
        if novo == atual.clone().unwrap_or_else(|| novo.clone()) && atual.is_some() {
            return Ok(novo);
        }
        let destino = self.arquivo(implantacao, chave);
        let tmp = self.dir.join(format!(".estado-{}.{}.tmp", id_dominio(implantacao, chave), std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let mut t = OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| e.to_string())?;
        t.write_all(serializa_estado(&novo).as_bytes()).map_err(|e| e.to_string())?;
        if self.falha == Some(PontoFalha::AntesDeSincronizar) {
            return Err("queda simulada antes de sincronizar".into());
        }
        t.sync_all().map_err(|e| e.to_string())?;
        if self.falha == Some(PontoFalha::AntesDeRenomear) {
            return Err("queda simulada antes de renomear".into());
        }
        std::fs::rename(&tmp, &destino).map_err(|e| e.to_string())?;
        if self.falha == Some(PontoFalha::DepoisDeRenomear) {
            return Err("queda simulada depois de renomear".into());
        }
        sincroniza_dir(&self.dir).map_err(|e| e.to_string())?;
        Ok(novo)
    }

    /// Guarda um documento aceito (manifesto, K, Π), pelo hash de domínio que o identifica.
    /// Escrito uma vez; um documento diferente sob o mesmo hash é recusa.
    pub fn guarda(&self, hash: &str, bytes: &[u8]) -> Result<(), String> {
        if hash.len() != 64 || de_hex(hash).is_none() {
            return Err("hash de documento inválido".into());
        }
        let p = self.dir.join("docs").join(hash);
        if let Ok(b) = std::fs::read(&p) {
            return if b == bytes { Ok(()) } else { Err(format!("documento `{hash}` diferente do guardado")) };
        }
        let tmp = self.dir.join("docs").join(format!(".{hash}.{}.tmp", std::process::id()));
        let mut t = OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| e.to_string())?;
        t.write_all(bytes).and_then(|_| t.sync_all()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())?;
        sincroniza_dir(&self.dir.join("docs")).map_err(|e| e.to_string())
    }

    /// Um documento guardado (a retomada busca aqui a autoridade original).
    pub fn documento(&self, hash: &str) -> Result<Vec<u8>, String> {
        if hash.len() != 64 || de_hex(hash).is_none() {
            return Err("hash de documento inválido".into());
        }
        std::fs::read(self.dir.join("docs").join(hash)).map_err(|e| format!("documento `{hash}` não guardado: {e}"))
    }
}

/// A admissão da partida: o manifesto pelas regras do estado (provisionamento explícito ou
/// retomada, sem regressão nem equívoco), depois a revogação (só o próximo elo, cumulativa), o
/// manifesto vigente não revogado, a revogação fresca e o relógio que não recua. Tudo numa só
/// atualização atômica.
pub fn admite_partida(
    a: &Armazem,
    m: &ath_cee::manifesto::Manifesto,
    partida: Partida,
    revs: &[Revogacao],
    agora: i64,
) -> Result<EstadoP, String> {
    let p = m.politica.as_ref().ok_or("manifesto sem política (v1)")?;
    a.atualiza(&m.implantacao, &m.chave, |atual| {
        if let Some(s) = atual {
            if agora < s.instante {
                return Err(format!("o relógio recuou (agora {agora} < último instante {})", s.instante));
            }
        }
        let mut e = admite_manifesto(atual.map(|s| &s.e), partida, m).map_err(|x| x.to_string())?;
        // a cadeia inteira está no arquivo: os elos já aceitos têm de ser os do estado (o último,
        // pelo hash), e só os novos se aplicam
        let elo0 = e.elo;
        if elo0 > 0 && !revs.iter().any(|r| r.n == elo0 && r.hash == e.cabeca) {
            return Err("a cadeia de revogação não contém o último elo aceito".into());
        }
        for r in revs.iter().filter(|r| r.n > elo0) {
            e = admite_revogacao(&e, r, &m.chave).map_err(|x| x.to_string())?;
        }
        if !vigente_valido(&e) {
            return Err("o manifesto vigente está revogado".into());
        }
        confere_frescor(&e, revs, p, agora)?;
        Ok(EstadoP { e, instante: agora.max(atual.map_or(agora, |s| s.instante)) })
    })
}

fn confere_frescor(e: &Estado, revs: &[Revogacao], p: &Politica, agora: i64) -> Result<(), String> {
    let ultima = revs.iter().find(|r| r.n == e.elo && r.hash == e.cabeca);
    match ultima {
        Some(r) if revogacao_fresca(r, p, agora) => Ok(()),
        Some(_) => Err("a informação de revogação não está fresca".into()),
        None => Err("sem a informação de revogação vigente (o último elo aceito)".into()),
    }
}

/// Lê a cadeia de revogação de um arquivo: um envelope por linha, em ordem de elo.
pub fn le_revogacoes(p: &Path, chave: &[u8; 32]) -> Result<Vec<Revogacao>, String> {
    let t = std::fs::read_to_string(p).map_err(|e| format!("revogação `{}`: {e}", p.display()))?;
    t.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| Revogacao::abre(l.as_bytes(), chave).map_err(|e| e.to_string()))
        .collect()
}

// ------------------------------------------------------------------------------------ vigência

/// A vigência conferida antes de cada decisão, relendo a revogação (execuções longas).
pub struct VigenciaArquivo {
    pub armazem: Armazem,
    pub manifesto: ath_cee::manifesto::Manifesto,
    pub revogacao: PathBuf,
    pub relogio: Box<dyn Fn() -> i64>,
}

impl Vigencia for VigenciaArquivo {
    fn confere(&mut self) -> Result<(), String> {
        let agora = (self.relogio)();
        let m = &self.manifesto;
        if agora > m.valido_ate || agora < m.emitido_em {
            return Err("manifesto fora da validade".into());
        }
        let p = m.politica.clone().ok_or("manifesto sem política")?;
        let revs = le_revogacoes(&self.revogacao, &m.chave)?;
        self.armazem
            .atualiza(&m.implantacao, &m.chave, |atual| {
                let s = atual.ok_or("estado perdido durante a execução")?;
                if agora < s.instante {
                    return Err(format!("o relógio recuou (agora {agora} < último instante {})", s.instante));
                }
                let mut e = s.e.clone();
                let elo0 = e.elo;
                if elo0 > 0 && !revs.iter().any(|r| r.n == elo0 && r.hash == e.cabeca) {
                    return Err("a cadeia de revogação não contém o último elo aceito".into());
                }
                for r in revs.iter().filter(|r| r.n > elo0) {
                    e = admite_revogacao(&e, r, &m.chave).map_err(|x| x.to_string())?;
                }
                if e.vigente != m.hash || !vigente_valido(&e) {
                    return Err("o manifesto desta execução foi revogado ou substituído".into());
                }
                confere_frescor(&e, &revs, &p, agora)?;
                Ok(EstadoP { e, instante: agora.max(s.instante) })
            })
            .map(|_| ())
    }
}

// ------------------------------------------------------------------------------------ cofre

/// O cofre da E7.2c: a credencial de uma ligação é o segredo que o `bind` nomeia, entregue só
/// se o nome for o que o manifesto dá à ligação. Prepara a interface; **não há segregação** por
/// autoridade (E7.2d).
pub struct CofreLigacao {
    /// (nome da referência, valor)
    pub segredos: Vec<(String, String)>,
    /// a chave da API do canal de inferência, se houver
    pub inferencia: Option<String>,
}

impl Cofre for CofreLigacao {
    fn credencial(&self, a: &Autoridade, nome: Option<&str>) -> Result<Option<(String, String)>, String> {
        match a {
            Autoridade::Inferencia { .. } => {
                Ok(self.inferencia.as_ref().map(|k| ("authorization".into(), format!("Bearer {k}"))))
            }
            Autoridade::Ferramenta { .. } => match nome {
                None => Ok(None),
                Some(n) => match self.segredos.iter().find(|(k, _)| k == n) {
                    Some((_, v)) => Ok(Some(("authorization".into(), format!("Bearer {v}")))),
                    None => Err(format!("a credencial `{n}` do manifesto não está no cofre")),
                },
            },
        }
    }
}

// ------------------------------------------------------------------------------------ transporte

/// O agente HTTP do perfil governado.
pub fn agente_governado(timeout: f64, env: &dyn Fn(&str) -> Option<String>) -> Result<ureq::Agent, String> {
    let mut cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs_f64(timeout.max(0.05))))
        .http_status_as_error(false)
        .max_redirects(0)
        .proxy(None)
        .user_agent("")
        .accept("")
        .accept_encoding("");
    if let Some(path) = env("SSL_CERT_FILE").filter(|p| !p.is_empty()) {
        use ureq::tls::{parse_pem, PemItem, RootCerts, TlsConfig};
        let pem = std::fs::read(&path).map_err(|e| format!("R0644: `SSL_CERT_FILE` ({path}): {e}"))?;
        let certs: Vec<_> = parse_pem(&pem)
            .filter_map(|i| match i {
                Ok(PemItem::Certificate(c)) => Some(c),
                _ => None,
            })
            .collect();
        if certs.is_empty() {
            return Err(format!("R0644: `SSL_CERT_FILE` ({path}) não tem certificado algum"));
        }
        cfg = cfg.tls_config(TlsConfig::builder().root_certs(RootCerts::new_with_certs(&certs)).build());
    }
    Ok(cfg.build().into())
}

/// Emite o fio pelo agente governado. A URL é a do registro; a credencial entra só aqui.
pub fn envia(
    agent: &ureq::Agent,
    fio: &ath_cee::matcher::Fio,
    cred: Option<&(String, String)>,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let mut hs: Vec<(&str, &str)> = fio.cabecalhos.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    if let Some((k, v)) = cred {
        hs.push((k.as_str(), v.as_str()));
    }
    macro_rules! com_cabecalhos {
        ($b:expr) => {{
            let mut b = $b;
            for (k, v) in &hs {
                b = b.header(*k, *v);
            }
            b
        }};
    }
    match fio.metodo.as_str() {
        "GET" => com_cabecalhos!(agent.get(&fio.url)).call(),
        "DELETE" => com_cabecalhos!(agent.delete(&fio.url)).call(),
        "PUT" => com_cabecalhos!(agent.put(&fio.url)).send(&fio.corpo[..]),
        "PATCH" => com_cabecalhos!(agent.patch(&fio.url)).send(&fio.corpo[..]),
        _ => com_cabecalhos!(agent.post(&fio.url)).send(&fio.corpo[..]),
    }
}

/// Converte um JSON do runtime num valor canônico: `null` e números não inteiros não têm forma
/// canônica e são recusados (a requisição não sai).
pub fn valor(j: &serde_json::Value) -> Result<Valor, String> {
    use serde_json::Value as J;
    Ok(match j {
        J::Bool(b) => Valor::Bool(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) if i.abs() <= canonico::INT_MAX => Valor::Int(i),
            _ => return Err("número sem forma canônica (fração ou fora de ±2⁵³)".into()),
        },
        J::String(s) => Valor::Texto(s.clone()),
        J::Array(a) => Valor::Lista(a.iter().map(valor).collect::<Result<_, _>>()?),
        J::Object(o) => {
            let mut v: Vec<(String, Valor)> = Vec::new();
            for (k, x) in o {
                v.push((k.clone(), valor(x)?));
            }
            v.sort_by(|a, b| canonico::ordem_jcs(&a.0, &b.0));
            Valor::Objeto(v)
        }
        J::Null => return Err("`null` sem forma canônica".into()),
    })
}

/// Decodifica `%XX` de um trecho literal da rota (a consulta fixa do `bind`). Sequência inválida
/// ou que não é UTF-8: `None`.
pub fn decodifica(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

// ------------------------------------------------------------------------------------ inferência

/// E7.2c: o transporte do canal de inferência numa execução certificada. Cada requisição (cada
/// nova tentativa depois de 429 ou 5xx também) é decidida pelo monitor com a autoridade de
/// inferência do contrato da declaração `model` em uso (operação, método, caminho, modelo e
/// campos), e sai pelo agente governado com a chave da API injetada depois da decisão. A
/// autoridade de inferência é separada da das ferramentas: nenhum efeito de ferramenta a amplia.
pub struct TransporteGovernado {
    pub monitor: std::rc::Rc<std::cell::RefCell<ath_cee::monitor::Monitor>>,
    pub agente: ureq::Agent,
    /// declaração `model` → rótulo do contrato
    pub rotulos: std::collections::BTreeMap<String, String>,
    pub atual: Option<String>,
}

impl crate::model::Transport for TransporteGovernado {
    fn contrato(&mut self, modelo: &str) {
        self.atual = Some(modelo.to_string());
    }

    fn post(&mut self, url: &str, api_key: Option<&str>, body: &str) -> Result<crate::model::HttpReply, String> {
        use ath_cee::matcher::{Corpo, Registro};
        use ath_cee::monitor::{Autoridade, Desfecho};
        let nada = |m: String| format!("CEE: nada saiu: {m}");
        let modelo =
            self.atual.clone().ok_or_else(|| nada("requisição de inferência sem declaração `model`".into()))?;
        let contrato =
            self.rotulos.get(&modelo).cloned().ok_or_else(|| nada(format!("`{modelo}` sem identidade de contrato")))?;
        let (origem, segs) =
            ath_cee::juizo::origem_de_url(url).ok_or_else(|| nada("url de inferência sem origem".into()))?;
        let j: serde_json::Value = serde_json::from_str(body).map_err(|e| nada(format!("corpo ilegível: {e}")))?;
        let corpo = Corpo::Json(valor(&j).map_err(nada)?);
        let reg = Registro::novo(
            origem,
            "POST",
            segs,
            vec![],
            vec![("content-type".into(), "application/json".into())],
            corpo,
        )
        .map_err(nada)?;
        let mut m = self.monitor.borrow_mut();
        let d = m
            .autoriza(reg, Autoridade::Inferencia { contrato })
            .map_err(|e| nada(format!("recusada pelo monitor: {e}")))?;
        let n = d.n();
        let cofre = CofreLigacao { segredos: vec![], inferencia: api_key.map(String::from) };
        let t0 = std::time::Instant::now();
        let r =
            m.emite(d, &cofre, |fio, cred| envia(&self.agente, fio, cred).map(|resp| (resp.status().as_u16(), resp)))?;
        let latency = t0.elapsed().as_secs_f64();
        let (status, mut resp) = match r {
            Ok(x) => x,
            Err(e) => {
                m.efeito(n, None, Desfecho::Desconhecido);
                return Err(format!("{url}: {e}"));
            }
        };
        m.efeito(
            n,
            None,
            match status {
                200..=299 => Desfecho::Confirmado,
                400..=499 => Desfecho::NaoAplicado,
                _ => Desfecho::Desconhecido,
            },
        );
        drop(m);
        let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from);
        let retry_after = header("retry-after");
        let request_id = header("x-request-id");
        let body = resp.body_mut().read_to_string().map_err(|e| format!("{url}: resposta ilegível: {e}"))?;
        Ok(crate::model::HttpReply { status, retry_after, request_id, body, latency })
    }
}

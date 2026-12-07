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
        let novo = !p.exists();
        let f = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(p)
            .map_err(|e| format!("diário `{}`: {e}", p.display()))?;
        // um escritor por diário: duas execuções no mesmo arquivo romperiam a cadeia em silêncio
        crate::lock::exclusive(&f, false).map_err(|e| {
            format!(
                "diário `{}` em uso por outra execução ({e}); use `--wal` ou `--cee-decisoes` próprios",
                p.display()
            )
        })?;
        if novo {
            // a entrada do diário no diretório sobrevive à queda
            let dir = p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
            sincroniza_dir(dir).map_err(|e| format!("diário `{}`: {e}", p.display()))?;
        }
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
    relogio: &dyn Fn() -> i64,
) -> Result<EstadoP, String> {
    let p = m.politica.as_ref().ok_or("manifesto sem política (v1)")?;
    // o relógio é lido sob a trava: lido antes, outra partida ou execução concorrente pode gravar
    // um instante posterior no intervalo, e a conferência de recuo recusaria sem motivo
    // 1. numa retomada, a cadeia de revogação nova é incorporada antes de qualquer julgamento
    //    (`incorpora_revogacoes`: sem relógio, sem instante)
    if partida == Partida::Retomada {
        incorpora_revogacoes(a, &m.chave, revs)?;
    }
    // 2. o manifesto, pelas regras do estado, e o julgamento
    a.atualiza(&m.implantacao, &m.chave, |atual| {
        let agora = relogio();
        if let Some(s) = atual {
            if agora < s.instante {
                return Err(format!("o relógio recuou (agora {agora} < último instante {})", s.instante));
            }
        }
        let e = admite_manifesto(atual.map(|s| &s.e), partida, m).map_err(|x| x.to_string())?;
        let e = avanca_cadeia(&e, revs, &m.chave)?;
        if !vigente_valido(&e) {
            return Err("o manifesto vigente está revogado".into());
        }
        confere_frescor(&e, revs, p, agora)?;
        Ok(EstadoP { e, instante: agora.max(atual.map_or(agora, |s| s.instante)) })
    })
}

/// **Incorporação da cadeia de revogação**, independente de qualquer julgamento temporal (CTO-01).
///
/// Num domínio já provisionado (há estado para a implantação da cadeia sob a chave do operador),
/// os elos novos, cada um com a assinatura do operador conferida na leitura e o encadeamento
/// conferido aqui, são gravados no estado. O avanço é monotônico (só acrescenta hashes revogados e
/// eleva `seq_min`), não lê o relógio e não grava instante: uma recusa posterior (relógio que
/// recua ou adiantado, manifesto fora da validade, revogação sem frescor, programa que não
/// certifica) não desfaz nem impede a incorporação, e não amplia autoridade. Domínio sem estado:
/// nada a incorporar (o provisionamento adota a cadeia). Cadeia que não contém o último elo aceito
/// ou que mistura implantações: recusada.
///
/// O domínio é o da própria cadeia (sua implantação, sob a chave do operador), não o do manifesto,
/// cuja abertura depende do relógio. Se a configuração apontar a cadeia de outra implantação, é o
/// domínio dela que avança: elos assinados pelo operador, que só restringem; a execução é recusada
/// adiante (outro domínio).
pub fn incorpora_revogacoes(a: &Armazem, chave: &[u8; 32], revs: &[Revogacao]) -> Result<(), String> {
    let Some(r0) = revs.first() else { return Ok(()) };
    if revs.iter().any(|r| r.implantacao != r0.implantacao) {
        return Err("a cadeia de revogação mistura implantações".into());
    }
    if a.le(&r0.implantacao, chave)?.is_none() {
        return Ok(());
    }
    a.atualiza(&r0.implantacao, chave, |atual| {
        let s = atual.ok_or("estado perdido")?;
        Ok(EstadoP { e: avanca_cadeia(&s.e, revs, chave)?, instante: s.instante })
    })?;
    Ok(())
}

/// Aplica à cadeia aceita os elos novos do arquivo (só os seguintes; o último aceito tem de estar
/// no arquivo, com o mesmo hash).
fn avanca_cadeia(e0: &Estado, revs: &[Revogacao], chave: &[u8; 32]) -> Result<Estado, String> {
    let mut e = e0.clone();
    let elo0 = e.elo;
    if elo0 > 0 && !revs.iter().any(|r| r.n == elo0 && r.hash == e.cabeca) {
        return Err("a cadeia de revogação não contém o último elo aceito".into());
    }
    for r in revs.iter().filter(|r| r.n > elo0) {
        e = admite_revogacao(&e, r, chave).map_err(|x| x.to_string())?;
    }
    Ok(e)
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
    /// **Ponto de linearização** (CTO-02). Tudo acontece numa seção crítica, sob a trava do estado
    /// do domínio: (1) lê o estado; (2) lê a cadeia publicada no arquivo; (3) incorpora os elos
    /// novos; (4) lê o relógio, `t`; (5) julga: recuo, validade do manifesto, revogação, frescor,
    /// todos em `t`; (6) grava o estado (a cadeia sempre; o instante `t` só com a vigência
    /// admitida); solta a trava.
    ///
    /// - Incorporações feitas por outros processos são serializadas pela trava: toda revogação
    ///   incorporada antes desta seção é vista.
    /// - Uma publicação no arquivo (sem trava) é vista se for anterior à leitura (2); se for
    ///   posterior, a conferência é anterior a ela, e a próxima a vê.
    /// - O relógio é lido depois da leitura da cadeia: julgar em `t` (posterior) é conservador,
    ///   porque o frescor só diminui com o tempo.
    /// - Vencer entre `t` e o fim da gravação (6), ou depois dela, não desfaz o veredito: a
    ///   conferência vale em `t`. O que vem depois (gravar a tentativa, enviar) é posterior ao
    ///   ponto e não é atômico com o provedor remoto.
    fn confere(&mut self) -> Result<(), String> {
        let m = &self.manifesto;
        let p = m.politica.clone().ok_or("manifesto sem política")?;
        let relogio = &self.relogio;
        let revogacao = &self.revogacao;
        let mut veredito: Result<(), String> = Ok(());
        self.armazem.atualiza(&m.implantacao, &m.chave, |atual| {
            let s = atual.ok_or("estado perdido durante a execução")?;
            let revs = le_revogacoes(revogacao, &m.chave)?;
            // a cadeia primeiro, sem relógio (CTO-01)
            let e = avanca_cadeia(&s.e, &revs, &m.chave)?;
            let agora = relogio();
            veredito = if agora < s.instante {
                Err(format!("o relógio recuou (agora {agora} < último instante {})", s.instante))
            } else if agora > m.valido_ate || agora < m.emitido_em {
                Err("manifesto fora da validade".into())
            } else if e.vigente != m.hash || !vigente_valido(&e) {
                Err("o manifesto desta execução foi revogado ou substituído".into())
            } else {
                confere_frescor(&e, &revs, &p, agora)
            };
            let instante = if veredito.is_ok() { agora.max(s.instante) } else { s.instante };
            Ok(EstadoP { e, instante })
        })?;
        veredito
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
    // o corpo que sai é o do registro, em todo método: um corpo decidido nunca é descartado (um
    // DELETE com corpo o envia; um GET decidido nunca tem corpo)
    match fio.metodo.as_str() {
        "GET" if fio.corpo.is_empty() => com_cabecalhos!(agent.get(&fio.url)).call(),
        "DELETE" if fio.corpo.is_empty() => com_cabecalhos!(agent.delete(&fio.url)).call(),
        "DELETE" => com_cabecalhos!(agent.delete(&fio.url)).force_send_body().send(&fio.corpo[..]),
        "PUT" => com_cabecalhos!(agent.put(&fio.url)).send(&fio.corpo[..]),
        "PATCH" => com_cabecalhos!(agent.patch(&fio.url)).send(&fio.corpo[..]),
        "POST" => com_cabecalhos!(agent.post(&fio.url)).send(&fio.corpo[..]),
        m => Err(ureq::Error::BadUri(format!("método `{m}` sem emissão governada"))),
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

#[cfg(test)]
mod tests {
    //! Persistência do executor: quedas em cada ponto da atualização, concorrência entre
    //! escritores, diário encadeado e o agente governado. A admissão com documentos assinados
    //! (revogação, frescor, retomada) está nos testes de ponta a ponta do `athc` (`tests/e7_2c.rs`).
    use super::*;

    fn dir(nome: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("arx-cee-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const CHAVE: [u8; 32] = [7; 32];

    fn estado(seq: i64, instante: i64) -> EstadoP {
        EstadoP {
            e: Estado {
                implantacao: "teste".into(),
                chave: CHAVE,
                seq_max: seq,
                vigente: format!("{seq:064x}"),
                elo: 0,
                cabeca: ELO_ZERO.into(),
                revogados: BTreeSet::new(),
                seq_min: 0,
            },
            instante,
        }
    }

    #[test]
    fn queda_em_cada_ponto_deixa_o_estado_antigo_ou_o_novo_nunca_um_misto() {
        for ponto in [PontoFalha::AntesDeSincronizar, PontoFalha::AntesDeRenomear, PontoFalha::DepoisDeRenomear] {
            let d = dir(&format!("queda-{ponto:?}"));
            let mut a = Armazem::abre(&d).unwrap();
            a.atualiza("teste", &CHAVE, |_| Ok(estado(1, 10))).unwrap();
            a.falha = Some(ponto);
            assert!(a.atualiza("teste", &CHAVE, |_| Ok(estado(2, 20))).is_err());
            // "reinício": outro armazém sobre o mesmo diretório
            let b = Armazem::abre(&d).unwrap();
            let lido = b.le("teste", &CHAVE).unwrap().unwrap();
            match ponto {
                PontoFalha::AntesDeSincronizar | PontoFalha::AntesDeRenomear => assert_eq!(lido, estado(1, 10)),
                PontoFalha::DepoisDeRenomear => assert_eq!(lido, estado(2, 20)),
            }
            // o resto da queda (o temporário) não impede a próxima atualização
            b.atualiza("teste", &CHAVE, |s| Ok(estado(s.unwrap().e.seq_max + 1, 30))).unwrap();
            assert_eq!(b.le("teste", &CHAVE).unwrap().unwrap().instante, 30);
        }
    }

    #[test]
    fn estado_corrompido_ou_truncado_nao_vira_primeiro_uso() {
        let d = dir("corrompido");
        let a = Armazem::abre(&d).unwrap();
        a.atualiza("teste", &CHAVE, |_| Ok(estado(1, 10))).unwrap();
        let p = a.arquivo("teste", &CHAVE);
        let bytes = std::fs::read(&p).unwrap();
        // truncado
        std::fs::write(&p, &bytes[..bytes.len() / 2]).unwrap();
        assert!(a.le("teste", &CHAVE).is_err());
        assert!(a.atualiza("teste", &CHAVE, |_| Ok(estado(1, 10))).is_err(), "nunca reprovisiona por cima");
        // um campo trocado sem refazer a soma
        let s = String::from_utf8(bytes.clone()).unwrap().replace("\"seq_max\":1", "\"seq_max\":9");
        std::fs::write(&p, s).unwrap();
        assert!(a.le("teste", &CHAVE).unwrap_err().contains("soma"));
        // vazio
        std::fs::write(&p, b"").unwrap();
        assert!(a.le("teste", &CHAVE).is_err());
        // o estado de outro domínio copiado para este arquivo
        let outro = EstadoP { e: Estado { implantacao: "outra".into(), ..estado(1, 10).e }, instante: 10 };
        std::fs::write(&p, serializa_estado(&outro)).unwrap();
        assert!(a.le("teste", &CHAVE).unwrap_err().contains("outro domínio"));
    }

    #[test]
    fn dominios_de_persistencia_separados_por_implantacao_e_chave() {
        let d = dir("dominios");
        let a = Armazem::abre(&d).unwrap();
        a.atualiza("teste", &CHAVE, |_| Ok(estado(5, 10))).unwrap();
        assert!(a.le("teste", &[8; 32]).unwrap().is_none());
        assert!(a.le("outra", &CHAVE).unwrap().is_none());
        assert_ne!(a.arquivo("teste", &CHAVE), a.arquivo("teste", &[8; 32]));
    }

    #[test]
    fn atualizacoes_concorrentes_sao_serializadas() {
        // N escritores, cada um com o seu descritor de arquivo (como processos distintos), fazem
        // ler-incrementar-gravar M vezes: sem a trava, incrementos se perderiam
        let d = dir("concorrencia");
        Armazem::abre(&d).unwrap().atualiza("teste", &CHAVE, |_| Ok(estado(1, 0))).unwrap();
        let (n, m) = (8, 25);
        let hs: Vec<_> = (0..n)
            .map(|_| {
                let d = d.clone();
                std::thread::spawn(move || {
                    let a = Armazem::abre(&d).unwrap();
                    for _ in 0..m {
                        a.atualiza("teste", &CHAVE, |s| {
                            let s = s.unwrap();
                            std::thread::yield_now();
                            Ok(EstadoP { instante: s.instante + 1, ..s.clone() })
                        })
                        .unwrap();
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        let a = Armazem::abre(&d).unwrap();
        assert_eq!(a.le("teste", &CHAVE).unwrap().unwrap().instante, (n * m) as i64);
    }

    #[test]
    fn documentos_guardados_uma_vez_e_conferidos() {
        let d = dir("docs");
        let a = Armazem::abre(&d).unwrap();
        let h = "ab".repeat(32);
        a.guarda(&h, b"um").unwrap();
        a.guarda(&h, b"um").unwrap();
        assert!(a.guarda(&h, b"dois").is_err());
        assert_eq!(a.documento(&h).unwrap(), b"um");
        assert!(a.documento("../../etc/passwd").is_err());
        assert!(a.guarda("../x", b"").is_err());
    }

    fn reg(i: i64) -> Valor {
        Valor::Objeto(vec![("i".into(), Valor::Int(i)), ("tipo".into(), Valor::Texto("x".into()))])
    }

    #[test]
    fn diario_encadeado_continua_ao_reabrir_e_recusa_adulteracao() {
        let d = dir("diario");
        let p = d.join("d.jsonl");
        let mut a = DiarioArquivo::abre(&p).unwrap();
        a.grava(&reg(1)).unwrap();
        a.grava(&reg(2)).unwrap();
        drop(a);
        let mut b = DiarioArquivo::abre(&p).unwrap();
        assert_eq!(b.linhas(), 2);
        b.grava(&reg(3)).unwrap();
        drop(b);
        let t = std::fs::read_to_string(&p).unwrap();
        let ls: Vec<&str> = t.lines().collect();
        assert_eq!(ls.len(), 3);
        // linha removida do meio
        std::fs::write(&p, format!("{}\n{}\n", ls[0], ls[2])).unwrap();
        assert!(DiarioArquivo::abre(&p).err().unwrap().contains("encadeamento"));
        // linha alterada
        std::fs::write(&p, t.replace("\"i\":2,\"tipo\"", "\"i\":9,\"tipo\"")).unwrap();
        assert!(DiarioArquivo::abre(&p).is_err());
        // última linha incompleta (escritor que morreu no meio): recusada, não aparada
        std::fs::write(&p, &t[..t.len() - 5]).unwrap();
        assert!(DiarioArquivo::abre(&p).err().unwrap().contains("incompleta"));
        // falha de gravação: Err, e nada escrito
        std::fs::write(&p, &t).unwrap();
        let mut c = DiarioArquivo::abre(&p).unwrap();
        c.falha_em = Some(4);
        assert!(c.grava(&reg(4)).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), t);
    }

    #[test]
    fn diario_tem_um_escritor_so() {
        let d = dir("diario-trava");
        let p = d.join("d.jsonl");
        let a = DiarioArquivo::abre(&p).unwrap();
        assert!(DiarioArquivo::abre(&p).err().unwrap().contains("em uso"));
        drop(a);
        assert!(DiarioArquivo::abre(&p).is_ok());
    }

    /// Cada método leva exatamente o corpo decidido (DELETE com corpo inclusive), sem cabeçalhos
    /// automáticos, sem seguir 3xx.
    #[test]
    fn envia_leva_o_fio_inteiro_em_todo_metodo() {
        use std::io::Read;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let porta = l.local_addr().unwrap().port();
        let visto = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let v2 = visto.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut s = s;
                s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
                let mut buf = Vec::new();
                let mut b = [0u8; 4096];
                while let Ok(n) = s.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&b[..n]);
                    let t = String::from_utf8_lossy(&buf).to_string();
                    if let Some((cab, corpo)) = t.split_once("\r\n\r\n") {
                        let len = cab
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase().strip_prefix("content-length:").map(|x| x.trim().to_string())
                            })
                            .and_then(|x| x.parse::<usize>().ok())
                            .unwrap_or(0);
                        if corpo.len() >= len {
                            break;
                        }
                    }
                }
                v2.lock().unwrap().push(String::from_utf8_lossy(&buf).to_string());
                let _ = s.write_all(b"HTTP/1.1 302 X\r\nLocation: http://127.0.0.1:9/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        let ag = agente_governado(3.0, &|_| None).unwrap();
        for m in ["POST", "PUT", "PATCH", "DELETE"] {
            let fio = ath_cee::matcher::Fio {
                metodo: m.into(),
                url: format!("http://127.0.0.1:{porta}/v1/x"),
                cabecalhos: vec![("content-type".into(), "application/json".into())],
                corpo: br#"{"a":"b"}"#.to_vec(),
            };
            let r = envia(&ag, &fio, Some(&("authorization".into(), "Bearer t".into()))).unwrap();
            assert_eq!(r.status().as_u16(), 302, "{m}: o 3xx é a resposta");
        }
        let fio = ath_cee::matcher::Fio {
            metodo: "GET".into(),
            url: format!("http://127.0.0.1:{porta}/v1/x?a=1"),
            cabecalhos: vec![],
            corpo: vec![],
        };
        envia(&ag, &fio, None).unwrap();
        let v = visto.lock().unwrap().clone();
        assert_eq!(v.len(), 5, "{v:?}");
        for (i, m) in ["POST", "PUT", "PATCH", "DELETE"].iter().enumerate() {
            assert!(v[i].starts_with(&format!("{m} /v1/x HTTP/1.1\r\n")), "{}", v[i]);
            assert!(v[i].ends_with("\r\n\r\n{\"a\":\"b\"}"), "{m}: o corpo decidido não saiu: {}", v[i]);
        }
        assert!(v[4].starts_with("GET /v1/x?a=1 HTTP/1.1\r\n"), "{}", v[4]);
        for r in &v {
            let nomes: Vec<String> = r
                .split("\r\n\r\n")
                .next()
                .unwrap()
                .lines()
                .skip(1)
                .map(|l| l.split(':').next().unwrap().to_ascii_lowercase())
                .collect();
            for n in &nomes {
                assert!(
                    ["host", "content-type", "content-length", "authorization", "transfer-encoding"]
                        .contains(&n.as_str()),
                    "cabeçalho automático `{n}`: {r}"
                );
            }
        }
    }

    // ---------------------------------------------------------------- revogação (diretriz 07/12)

    mod revog {
        use super::*;
        use ath_cee::canonico::{ROTULO_MANIFESTO_V2, ROTULO_REVOGACAO_V2};
        use ath_cee::catalogo::{Catalogo, TabelaPi};
        use ath_cee::manifesto::Manifesto;
        use ed25519_dalek::{Signer, SigningKey};
        use serde_json::json;
        use std::cell::Cell;
        use std::rc::Rc;

        pub const T0: i64 = 1_800_000_000;

        fn sk() -> SigningKey {
            SigningKey::from_bytes(&[7; 32])
        }
        pub fn pk() -> [u8; 32] {
            sk().verifying_key().to_bytes()
        }
        fn env(rotulo: &str, d: &serde_json::Value) -> Vec<u8> {
            let corpo = canonico::serializa(&valor(d).unwrap());
            let sig = sk().sign(&ath_cee::manifesto::mensagem(rotulo, corpo.as_bytes()));
            canonico::serializa(&Valor::Objeto(vec![
                ("assinatura".into(), Valor::Texto(hex(&sig.to_bytes()))),
                ("documento".into(), valor(d).unwrap()),
            ]))
            .into_bytes()
        }
        fn docs() -> (Catalogo, TabelaPi) {
            let r = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cee/referencia/e7-2c/");
            (
                Catalogo::le(&std::fs::read(format!("{r}K.json")).unwrap()).unwrap(),
                TabelaPi::le(&std::fs::read(format!("{r}Pi.json")).unwrap()).unwrap(),
            )
        }
        pub fn manifesto(seq: i64) -> Manifesto {
            let (k, pi) = docs();
            let d = json!({
                "fmt": ROTULO_MANIFESTO_V2, "implantacao": "rv", "seq": seq,
                "emitido_em": T0 - 1000, "valido_ate": T0 + 100_000, "k": k.hash, "pi": pi.hash,
                "execucao": {"perfil": "certificado", "revogacao_max": 3600, "ath_flow": "00".repeat(32),
                             "redirecionamento": "nunca", "proxy": "nenhum"},
                "dominios": {"bank": "http://127.0.0.1:8080"},
                "ligacoes": {"bank_api": {"dominio": "bank", "credencial": "BANK_TOKEN"}},
                "modelos": {}, "chave": hex(&pk()),
            });
            Manifesto::abre(&env(ROTULO_MANIFESTO_V2, &d), &pk(), &k, &pi, T0).unwrap()
        }
        /// Um elo v2 (`n`, sobre `anterior`), emitido em `em`, válido até `ate`.
        pub fn elo(n: i64, anterior: &str, revoga: &[&str], em: i64, ate: i64) -> Vec<u8> {
            elo_seq(n, anterior, revoga, 0, em, ate)
        }
        /// Um elo v2 com `seq_min` (revogação por elevação do mínimo).
        pub fn elo_seq(n: i64, anterior: &str, revoga: &[&str], seq_min: i64, em: i64, ate: i64) -> Vec<u8> {
            let d = json!({
                "fmt": ROTULO_REVOGACAO_V2, "implantacao": "rv", "n": n, "anterior": anterior,
                "revoga": revoga, "seq_min": seq_min, "emitida_em": em, "proxima": ate, "chave": hex(&pk()),
            });
            env(ROTULO_REVOGACAO_V2, &d)
        }
        pub fn hash(b: &[u8]) -> String {
            Revogacao::abre(b, &pk()).unwrap().hash
        }
        pub fn grava(p: &Path, elos: &[&Vec<u8>]) {
            let t: String = elos.iter().map(|b| format!("{}\n", String::from_utf8_lossy(b))).collect();
            std::fs::write(p, t).unwrap();
        }
        pub fn vigencia(d: &Path, m: &Manifesto, relogio: Rc<Cell<i64>>) -> VigenciaArquivo {
            VigenciaArquivo {
                armazem: Armazem::abre(&d.join("estado")).unwrap(),
                manifesto: m.clone(),
                revogacao: d.join("R.jsonl"),
                relogio: Box::new(move || relogio.get()),
            }
        }
        /// Provisiona o domínio com o manifesto e o elo 1 (vazio, fresco em T0).
        pub fn provisiona(d: &Path, m: &Manifesto) -> Vec<u8> {
            let e1 = elo(1, ELO_ZERO, &[], T0 - 10, T0 + 600);
            grava(&d.join("R.jsonl"), &[&e1]);
            let a = Armazem::abre(&d.join("estado")).unwrap();
            admite_partida(&a, m, Partida::Provisionamento, &le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap(), &|| T0)
                .unwrap();
            e1
        }
    }

    /// **Revogação válida que para a execução fica persistida; a lista anterior, reapresentada
    /// depois do reinício (ainda fresca), é recusada.** Antes desta correção, a parada não gravava
    /// o elo novo (a atualização do estado falhava junto com o julgamento): restaurar o arquivo de
    /// revogação com só o elo 1 fazia a retomada voltar a valer.
    #[test]
    fn revogacao_que_para_fica_persistida_e_lista_antiga_e_recusada() {
        use revog::*;
        let d = dir("revog-persistida");
        let m = manifesto(1);
        let e1 = provisiona(&d, &m);
        let relogio = std::rc::Rc::new(std::cell::Cell::new(T0 + 5));
        let mut v = vigencia(&d, &m, relogio.clone());
        v.confere().unwrap();
        // o operador revoga o manifesto: a execução para
        let e2 = elo(2, &hash(&e1), &[&m.hash], T0 + 6, T0 + 600);
        grava(&d.join("R.jsonl"), &[&e1, &e2]);
        relogio.set(T0 + 7);
        assert!(v.confere().unwrap_err().contains("revogado"));
        // o elo 2 está no estado
        let a = Armazem::abre(&d.join("estado")).unwrap();
        let s = a.le("rv", &pk()).unwrap().unwrap();
        assert_eq!((s.e.elo, s.e.cabeca.clone()), (2, hash(&e2)));
        assert!(s.e.revogados.contains(&m.hash));
        // reinício com a lista anterior (só o elo 1, ainda fresca)
        grava(&d.join("R.jsonl"), &[&e1]);
        let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
        let r = admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 8);
        assert!(r.unwrap_err().contains("último elo aceito"));
        let mut v2 = vigencia(&d, &m, relogio.clone());
        relogio.set(T0 + 9);
        assert!(v2.confere().unwrap_err().contains("último elo aceito"));
        // e com a lista inteira de volta, continua revogado
        grava(&d.join("R.jsonl"), &[&e1, &e2]);
        let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
        assert!(admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 10).unwrap_err().contains("revogado"));
    }

    /// **A revogação recusada na partida também fica persistida** (a partida que encontra o
    /// manifesto revogado grava o elo antes de recusar).
    #[test]
    fn partida_recusada_por_revogacao_persiste_o_elo() {
        use revog::*;
        let d = dir("revog-partida");
        let m = manifesto(1);
        let e1 = provisiona(&d, &m);
        let e2 = elo(2, &hash(&e1), &[&m.hash], T0 + 6, T0 + 600);
        grava(&d.join("R.jsonl"), &[&e1, &e2]);
        let a = Armazem::abre(&d.join("estado")).unwrap();
        let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
        assert!(admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 7).unwrap_err().contains("revogado"));
        assert_eq!(a.le("rv", &pk()).unwrap().unwrap().e.elo, 2);
        grava(&d.join("R.jsonl"), &[&e1]);
        let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
        assert!(admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 8)
            .unwrap_err()
            .contains("último elo aceito"));
    }

    /// **Expiração entre duas conferências.** A revogação estava fresca numa conferência (a da
    /// decisão) e venceu antes da seguinte (a do ponto da emissão, `Monitor::emite`): recusada. O
    /// lado do monitor está em `ath-cee/tests/monitor.rs::revogacao_entre_autoriza_e_emite…`.
    #[test]
    fn vigencia_vence_entre_duas_conferencias() {
        use revog::*;
        let d = dir("revog-expira");
        let m = manifesto(1);
        provisiona(&d, &m);
        let relogio = std::rc::Rc::new(std::cell::Cell::new(T0 + 599));
        let mut v = vigencia(&d, &m, relogio.clone());
        v.confere().unwrap();
        relogio.set(T0 + 601);
        assert!(v.confere().unwrap_err().contains("não está fresca"));
    }

    /// **Cadeia truncada (A13).** O arquivo de revogação perde o último elo aceito: recusado na
    /// partida e na vigência, sem regredir o estado.
    #[test]
    fn cadeia_de_revogacao_truncada_e_recusada() {
        use revog::*;
        let d = dir("revog-truncada");
        let m = manifesto(1);
        let e1 = provisiona(&d, &m);
        let e2 = elo(2, &hash(&e1), &[], T0 + 6, T0 + 600);
        grava(&d.join("R.jsonl"), &[&e1, &e2]);
        let relogio = std::rc::Rc::new(std::cell::Cell::new(T0 + 7));
        vigencia(&d, &m, relogio.clone()).confere().unwrap();
        // truncada: só o elo 1 (ainda fresco)
        grava(&d.join("R.jsonl"), &[&e1]);
        let a = Armazem::abre(&d.join("estado")).unwrap();
        let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
        assert!(admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 8)
            .unwrap_err()
            .contains("último elo aceito"));
        assert!(vigencia(&d, &m, relogio).confere().unwrap_err().contains("último elo aceito"));
        assert_eq!(a.le("rv", &pk()).unwrap().unwrap().e.elo, 2, "o estado não regrediu");
        // vazia
        std::fs::write(d.join("R.jsonl"), "").unwrap();
        let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
        assert!(admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 9).is_err());
    }

    /// **Relógio adiantado numa conferência recusada não fica no estado** (revisão focalizada,
    /// achado 1). Uma vigência ou partida recusada com o relógio adiantado (revogação vencida) não
    /// grava o instante adiantado; a próxima, com o relógio certo, não é recusada por recuo.
    #[test]
    fn relogio_adiantado_em_conferencia_recusada_nao_fica_no_estado() {
        use revog::*;
        let d = dir("revog-adiantado");
        let m = manifesto(1);
        provisiona(&d, &m);
        let a = Armazem::abre(&d.join("estado")).unwrap();
        let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
        // partida com o relógio adiantado: recusada (a revogação vence em T0 + 600)
        assert!(admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 700)
            .unwrap_err()
            .contains("não está fresca"));
        assert_eq!(a.le("rv", &pk()).unwrap().unwrap().instante, T0);
        admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 5).unwrap();
        // vigência com o relógio adiantado: recusada, sem gravar o instante
        let relogio = std::rc::Rc::new(std::cell::Cell::new(T0 + 700));
        let mut v = vigencia(&d, &m, relogio.clone());
        assert!(v.confere().unwrap_err().contains("não está fresca"));
        assert_eq!(a.le("rv", &pk()).unwrap().unwrap().instante, T0 + 5);
        relogio.set(T0 + 6);
        v.confere().unwrap();
    }

    /// **CTO-01: o avanço válido da cadeia não depende da admissão temporal.** Para cada recusa
    /// temporal da vigência em execução (relógio que recua, manifesto vencido pelo relógio
    /// adiantado, relógio antes da emissão do manifesto e, como controle, revogação sem frescor) e
    /// para as duas formas de revogação (por hash e por `seq_min`): a conferência que recusa grava o
    /// elo novo e não grava instante; depois, com o relógio normal, a lista anterior (ainda fresca)
    /// é recusada na vigência e na partida, e a lista inteira continua revogando.
    #[test]
    fn cadeia_avanca_mesmo_com_recusa_temporal_na_vigencia() {
        use revog::*;
        let casos = [
            ("recuo", T0 + 3, "relógio recuou"),
            ("vencido", T0 + 100_001, "fora da validade"),
            ("antes-da-emissao", T0 - 1001, "o relógio recuou|fora da validade"),
            ("sem-frescor", T0 + 700, "não está fresca|revogado|substituído"),
        ];
        for (nome, quando, motivo) in casos {
            for por_seq in [false, true] {
                let d = dir(&format!("cto01-vig-{nome}-{por_seq}"));
                let m = manifesto(1);
                let e1 = provisiona(&d, &m);
                let relogio = std::rc::Rc::new(std::cell::Cell::new(T0 + 5));
                let mut v = vigencia(&d, &m, relogio.clone());
                v.confere().unwrap();
                let e2 = if por_seq {
                    elo_seq(2, &hash(&e1), &[], 2, T0 + 6, T0 + 600)
                } else {
                    elo(2, &hash(&e1), &[&m.hash], T0 + 6, T0 + 600)
                };
                grava(&d.join("R.jsonl"), &[&e1, &e2]);
                relogio.set(quando);
                let e = v.confere().unwrap_err();
                assert!(motivo.split('|').any(|x| e.contains(x)), "{nome}/{por_seq}: {e}");
                let a = Armazem::abre(&d.join("estado")).unwrap();
                let s = a.le("rv", &pk()).unwrap().unwrap();
                assert_eq!(s.e.elo, 2, "{nome}/{por_seq}: a recusa temporal ({e}) não gravou o elo novo");
                assert_eq!(s.instante, T0 + 5, "{nome}/{por_seq}: a recusa gravou um instante");
                // reinício, relógio normal, lista anterior ainda fresca
                relogio.set(T0 + 8);
                grava(&d.join("R.jsonl"), &[&e1]);
                let e = vigencia(&d, &m, relogio.clone()).confere().unwrap_err();
                assert!(e.contains("último elo aceito"), "{nome}/{por_seq}: {e}");
                let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
                let e = admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 8).unwrap_err();
                assert!(e.contains("último elo aceito"), "{nome}/{por_seq}: {e}");
                grava(&d.join("R.jsonl"), &[&e1, &e2]);
                assert!(vigencia(&d, &m, relogio.clone()).confere().is_err());
            }
        }
    }

    /// **CTO-01, partida.** As mesmas recusas temporais em `admite_partida` (retomada): o elo novo
    /// fica no estado, sem instante.
    #[test]
    fn cadeia_avanca_mesmo_com_recusa_temporal_na_partida() {
        use revog::*;
        for (nome, quando) in [("recuo", T0 + 3), ("sem-frescor", T0 + 700)] {
            for por_seq in [false, true] {
                let d = dir(&format!("cto01-par-{nome}-{por_seq}"));
                let m = manifesto(1);
                let e1 = provisiona(&d, &m);
                let a = Armazem::abre(&d.join("estado")).unwrap();
                let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
                admite_partida(&a, &m, Partida::Retomada, &revs, &|| T0 + 5).unwrap();
                let e2 = if por_seq {
                    elo_seq(2, &hash(&e1), &[], 2, T0 + 6, T0 + 600)
                } else {
                    elo(2, &hash(&e1), &[&m.hash], T0 + 6, T0 + 600)
                };
                grava(&d.join("R.jsonl"), &[&e1, &e2]);
                let revs = le_revogacoes(&d.join("R.jsonl"), &pk()).unwrap();
                assert!(admite_partida(&a, &m, Partida::Retomada, &revs, &|| quando).is_err());
                let s = a.le("rv", &pk()).unwrap().unwrap();
                assert_eq!((s.e.elo, s.instante), (2, T0 + 5), "{nome}/{por_seq}");
            }
        }
    }

    /// O inode da trava do estado do domínio `rv` (para reconhecer a espera em `/proc/locks`).
    fn inode_da_trava(d: &Path) -> u64 {
        use std::os::unix::fs::MetadataExt;
        let e = std::fs::read_dir(d.join("estado"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|x| x == "lock"))
            .unwrap();
        std::fs::metadata(e).unwrap().ino()
    }

    /// Barreira: espera até o núcleo registrar um pedido de `flock` bloqueado sobre o inode (a
    /// linha `->` de `/proc/locks`). Condição, não tempo: o tempo máximo só evita travar a suíte.
    fn espera_bloqueio(ino: u64) {
        let t0 = std::time::Instant::now();
        loop {
            let l = std::fs::read_to_string("/proc/locks").unwrap();
            if l.lines().any(|x| x.contains("->") && x.contains(&format!(":{ino} "))) {
                return;
            }
            assert!(t0.elapsed().as_secs() < 20, "a conferência não chegou a esperar pela trava");
            std::thread::yield_now();
        }
    }

    /// **CTO-02: publicação enquanto a conferência espera pela trava.** Um processo segura a trava
    /// do estado; a conferência do ponto de emissão chega e espera; o operador publica a revogação;
    /// a trava é solta. A cadeia é lida dentro da seção crítica, então a revogação é vista e a
    /// emissão não é comprometida. (Com a cadeia lida antes da trava, a conferência usava a lista
    /// anterior e admitia.)
    #[test]
    fn publicacao_durante_a_espera_pela_trava_e_vista() {
        use revog::*;
        let d = dir("cto02-espera");
        let m = manifesto(1);
        let e1 = provisiona(&d, &m);
        let ino = inode_da_trava(&d);
        let a = Armazem::abre(&d.join("estado")).unwrap();
        let (solta_tx, solta_rx) = std::sync::mpsc::channel::<()>();
        let (segura_tx, segura_rx) = std::sync::mpsc::channel::<()>();
        let dono = std::thread::spawn(move || {
            a.atualiza("rv", &pk(), |atual| {
                segura_tx.send(()).unwrap();
                solta_rx.recv().unwrap();
                Ok(atual.unwrap().clone())
            })
            .unwrap();
        });
        segura_rx.recv().unwrap();
        let (d2, m2) = (d.clone(), m.clone());
        let conferencia = std::thread::spawn(move || {
            let mut v = vigencia(&d2, &m2, std::rc::Rc::new(std::cell::Cell::new(T0 + 7)));
            v.confere()
        });
        espera_bloqueio(ino);
        let e2 = elo(2, &hash(&e1), &[&m.hash], T0 + 6, T0 + 600);
        grava(&d.join("R.jsonl"), &[&e1, &e2]);
        solta_tx.send(()).unwrap();
        dono.join().unwrap();
        let r = conferencia.join().unwrap();
        assert!(r.as_ref().is_err_and(|e| e.contains("revogado")), "{r:?}");
    }

    /// **CTO-02: publicação depois da leitura da cadeia.** O relógio injetável publica a
    /// revogação no instante em que é lido (depois da leitura da cadeia, na mesma seção crítica):
    /// esta conferência é anterior à publicação e admite; a seguinte a vê e recusa. Fixa o ponto
    /// de linearização em relação às publicações: a leitura da cadeia.
    #[test]
    fn publicacao_depois_da_leitura_vale_na_conferencia_seguinte() {
        use revog::*;
        let d = dir("cto02-depois");
        let m = manifesto(1);
        let e1 = provisiona(&d, &m);
        let e2 = elo(2, &hash(&e1), &[&m.hash], T0 + 6, T0 + 600);
        let (arq, b1, b2) = (d.join("R.jsonl"), e1.clone(), e2.clone());
        let publicada = std::rc::Rc::new(std::cell::Cell::new(false));
        let p2 = publicada.clone();
        let mut v = VigenciaArquivo {
            armazem: Armazem::abre(&d.join("estado")).unwrap(),
            manifesto: m.clone(),
            revogacao: d.join("R.jsonl"),
            relogio: Box::new(move || {
                if !p2.get() {
                    grava(&arq, &[&b1, &b2]);
                    p2.set(true);
                }
                T0 + 7
            }),
        };
        v.confere().unwrap();
        assert!(publicada.get());
        assert!(v.confere().unwrap_err().contains("revogado"));
    }

    /// **CTO-02: o relógio é lido uma vez por conferência, e o veredito vale nesse instante.**
    /// Relógio injetável que dá `proxima` − 1 na primeira leitura e `proxima` + 1 em todas as
    /// seguintes (o vencimento acontece logo depois da leitura, durante a gravação do estado ou
    /// antes do envio): a primeira conferência admite, porque lê o relógio uma única vez; a
    /// seguinte recusa, sem gravar o instante. Uma segunda leitura do relógio na mesma conferência
    /// (antes ou depois da cadeia) faria a primeira recusar.
    #[test]
    fn relogio_lido_uma_vez_por_conferencia() {
        use revog::*;
        let d = dir("cto02-vence");
        let m = manifesto(1);
        provisiona(&d, &m);
        let leituras = std::rc::Rc::new(std::cell::Cell::new(0));
        let l2 = leituras.clone();
        let mut v = VigenciaArquivo {
            armazem: Armazem::abre(&d.join("estado")).unwrap(),
            manifesto: m.clone(),
            revogacao: d.join("R.jsonl"),
            relogio: Box::new(move || {
                l2.set(l2.get() + 1);
                if l2.get() == 1 {
                    T0 + 599
                } else {
                    T0 + 601
                }
            }),
        };
        v.confere().unwrap();
        assert_eq!(leituras.get(), 1);
        assert!(v.confere().unwrap_err().contains("não está fresca"));
        let a = Armazem::abre(&d.join("estado")).unwrap();
        assert_eq!(a.le("rv", &pk()).unwrap().unwrap().instante, T0 + 599);
    }

    #[test]
    fn valor_recusa_nulo_e_fracao() {
        assert!(valor(&serde_json::json!({"a": null})).is_err());
        assert!(valor(&serde_json::json!({"a": 1.5})).is_err());
        assert!(valor(&serde_json::json!({"a": [1, "x", true, {"b": 2}]})).is_ok());
    }

    #[test]
    fn cofre_entrega_so_a_credencial_que_o_manifesto_nomeia() {
        let c = CofreLigacao { segredos: vec![("BANK_TOKEN".into(), "s3".into())], inferencia: None };
        let a = Autoridade::Ferramenta {
            ligacao: "bank_api".into(),
            ferramenta: "pay".into(),
            efeitos: vec![],
            papel: ath_cee::juizo::Papel::Principal,
            obrigacao: None,
        };
        assert_eq!(c.credencial(&a, Some("BANK_TOKEN")).unwrap().unwrap().1, "Bearer s3");
        assert!(c.credencial(&a, Some("OUTRO")).is_err());
        assert_eq!(c.credencial(&a, None).unwrap(), None);
        assert_eq!(c.credencial(&Autoridade::Inferencia { contrato: "x".into() }, Some("BANK_TOKEN")).unwrap(), None);
    }
}

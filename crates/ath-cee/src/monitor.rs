//! **O monitor de referência (E7.2c).** O último ponto antes da rede: toda requisição que o ARX
//! emite numa execução certificada passa por aqui, e só sai com um [`Decidido`] que o monitor
//! construiu para **ela**.
//!
//! ```text
//! registro ─▶ autoriza ─▶ Decidido ─▶ emite ─▶ (fio + credencial) ─▶ rede
//!               │ diário: autorizada     │ diário: tentativa, resposta
//!               └ diário: recusada       └ efeito (o runtime diz o desfecho)
//! ```
//!
//! * **Vínculo.** O `Decidido` guarda o registro canônico, seu resumo `d`, a operação do catálogo,
//!   a autoridade e o contexto da execução. Não é `Clone`, e `emite` o consome: uma decisão não
//!   serve para outra requisição nem para uma segunda emissão. O emissor serializa **a partir do
//!   registro decidido**, por um único serializador ([`Registro::fio`]); não há caminho que emita
//!   sem um `Decidido`. Um reenvio é outra requisição: passa por `autoriza` de novo.
//! * **Durável antes da emissão.** A autorização e a tentativa são gravadas no diário (que só
//!   devolve `Ok` depois de persistir) antes de qualquer byte sair. Falha de gravação: não emite.
//!   O diário distingue autorização, tentativa, resposta recebida e efeito confirmado.
//! * **Autoridade.** Vem de estruturas confiáveis do runtime ([`Autoridade`]): a ligação e os
//!   efeitos declarados da ferramenta no programa verificado, o papel pela função do runtime que
//!   emite, a obrigação pela chave do WAL. Nunca de um texto que o agente escolhe.
//! * **Recuperação.** Uma requisição atribuída a uma obrigação pendente cabe na autoridade vigente
//!   **e** na original (o manifesto sob o qual a execução começou).
//! * **Vigência.** Antes de cada decisão o monitor confere validade, revogação e frescor
//!   ([`Vigencia`]); informação vencida ou manifesto revogado para o monitor: nada mais sai.
//!
//! O monitor é puro: diário, vigência e cofre de credenciais são interfaces que o executor
//! implementa (persistência, relógio, ambiente).

use crate::canonico::{self, Valor, ROTULO_CONTEXTO};
use crate::catalogo::{Catalogo, Resolucao, Seg, TabelaPi};
use crate::juizo::{Juizo, Papel};
use crate::manifesto::{Execucao, Manifesto};
use crate::matcher::{self, confere_descritor, Corpo, Decisao, Emissor, Fio, Registro};
use crate::modelo::Campo;
use std::collections::BTreeMap;

/// O diário de decisões. `grava` só devolve `Ok` depois de o registro estar persistido.
pub trait Diario {
    fn grava(&mut self, registro: &Valor) -> Result<(), String>;
}

/// A vigência da autoridade: validade do manifesto, revogação e frescor, relógio. Conferida antes
/// de cada decisão; `Err` para o monitor.
pub trait Vigencia {
    fn confere(&mut self) -> Result<(), String>;
}

/// A seleção e a injeção da credencial, **depois** da decisão (E7.2c prepara a interface; a
/// segregação por autoridade é da E7.2d). `nome` é a referência que o manifesto dá à ligação.
/// Devolve o cabeçalho a acrescentar (nome, valor), ou nenhum.
pub trait Cofre {
    fn credencial(&self, autoridade: &Autoridade, nome: Option<&str>) -> Result<Option<(String, String)>, String>;
}

/// Um cofre que não entrega credencial alguma.
pub struct SemCredencial;

impl Cofre for SemCredencial {
    fn credencial(&self, _: &Autoridade, nome: Option<&str>) -> Result<Option<(String, String)>, String> {
        match nome {
            None => Ok(None),
            Some(n) => Err(format!("credencial `{n}` indisponível")),
        }
    }
}

/// O contexto de uma execução governada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contexto {
    /// a identidade da execução (a do WAL)
    pub execucao: String,
    /// o registro de decisão `D` da partida
    pub decisao: String,
    /// o hash do manifesto vigente
    pub manifesto: String,
    /// o hash do manifesto sob o qual a execução começou (igual ao vigente numa execução nova)
    pub original: String,
}

impl Contexto {
    pub fn valor(&self) -> Valor {
        Valor::Objeto(vec![
            ("decisao".into(), Valor::Texto(self.decisao.clone())),
            ("execucao".into(), Valor::Texto(self.execucao.clone())),
            ("manifesto".into(), Valor::Texto(self.manifesto.clone())),
            ("original".into(), Valor::Texto(self.original.clone())),
        ])
    }
    pub fn hash(&self) -> String {
        canonico::hash_dominio(ROTULO_CONTEXTO, canonico::serializa(&self.valor()).as_bytes())
    }
}

/// Quem emite, como o runtime sabe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Autoridade {
    Ferramenta {
        /// o `bind` da ferramenta no programa verificado
        ligacao: String,
        /// a ferramenta que emite (o compensador, na compensação)
        ferramenta: String,
        /// os efeitos declarados da ferramenta no programa verificado
        efeitos: Vec<String>,
        /// pela função do runtime que emite (chamada, consulta, busca, compensação)
        papel: Papel,
        /// a obrigação pendente a que a requisição é atribuída (reenvio, consulta, compensação)
        obrigacao: Option<String>,
    },
    /// O canal de inferência: autoridade própria pelo manifesto, separada das ferramentas.
    Inferencia { contrato: String },
}

impl Autoridade {
    fn emissor(&self) -> Emissor {
        match self {
            Autoridade::Ferramenta { ligacao, efeitos, papel, .. } => {
                Emissor::Ferramenta { ligacao: ligacao.clone(), efeitos: efeitos.clone(), papel: papel.clone() }
            }
            Autoridade::Inferencia { contrato } => Emissor::Inferencia { contrato: contrato.clone() },
        }
    }
    pub fn valor(&self) -> Valor {
        let t = |s: &str| Valor::Texto(s.to_string());
        match self {
            Autoridade::Ferramenta { ligacao, ferramenta, efeitos, papel, obrigacao } => {
                let mut o = vec![
                    ("classe".into(), t(if obrigacao.is_some() { "administrativa" } else { "ferramenta" })),
                    ("efeitos".into(), Valor::Lista(efeitos.iter().map(|e| t(e)).collect())),
                    ("ferramenta".into(), t(ferramenta)),
                    ("ligacao".into(), t(ligacao)),
                    ("papel".into(), t(&papel.to_string())),
                ];
                if let Some(k) = obrigacao {
                    o.push(("obrigacao".into(), t(k)));
                }
                Valor::Objeto(o)
            }
            Autoridade::Inferencia { contrato } => {
                Valor::Objeto(vec![("classe".into(), t("inferencia")), ("contrato".into(), t(contrato))])
            }
        }
    }
    fn chave_admissao(&self) -> Option<(String, String)> {
        match self {
            Autoridade::Ferramenta { ferramenta, papel, .. } => Some((ferramenta.clone(), papel.to_string())),
            Autoridade::Inferencia { .. } => None,
        }
    }
}

/// A autoridade da execução original, para as requisições de recuperação.
pub struct Original {
    pub k: Catalogo,
    pub pi: TabelaPi,
    pub man: Manifesto,
}

/// A decisão do monitor para **uma** requisição. Só o monitor constrói; não é `Clone`; `emite` a
/// consome.
///
/// A segunda emissão da mesma decisão não compila:
///
/// ```compile_fail
/// fn reusa(m: &mut ath_cee::monitor::Monitor, d: ath_cee::monitor::Decidido) {
///     let c = ath_cee::monitor::SemCredencial;
///     let _ = m.emite(d, &c, |_, _| Ok::<_, ()>((200, ())));
///     let _ = m.emite(d, &c, |_, _| Ok::<_, ()>((200, ())));
/// }
/// ```
///
/// Nem a cópia:
///
/// ```compile_fail
/// fn copia(d: &ath_cee::monitor::Decidido) -> ath_cee::monitor::Decidido {
///     d.clone()
/// }
/// ```
///
/// Nem a construção fora do monitor:
///
/// ```compile_fail
/// fn forja(d: ath_cee::monitor::Decidido) -> ath_cee::monitor::Decidido {
///     ath_cee::monitor::Decidido { n: 1, ..d }
/// }
/// ```
#[derive(Debug)]
pub struct Decidido {
    n: u64,
    resumo: String,
    registro: Registro,
    operacao: Option<String>,
    autoridade: Autoridade,
    contexto: String,
}

impl Decidido {
    pub fn n(&self) -> u64 {
        self.n
    }
    pub fn resumo(&self) -> &str {
        &self.resumo
    }
    pub fn registro(&self) -> &Registro {
        &self.registro
    }
    pub fn operacao(&self) -> Option<&str> {
        self.operacao.as_deref()
    }
    pub fn autoridade(&self) -> &Autoridade {
        &self.autoridade
    }
}

/// O desfecho que o runtime atribui a uma emissão (ou à obrigação que ela consultou).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desfecho {
    /// o efeito externo aconteceu (resposta conclusiva ou consulta que o achou)
    Confirmado,
    /// o efeito não aconteceu (recusa do provedor, consulta que prova a ausência)
    NaoAplicado,
    /// não se sabe
    Desconhecido,
}

impl Desfecho {
    fn nome(self) -> &'static str {
        match self {
            Desfecho::Confirmado => "confirmado",
            Desfecho::NaoAplicado => "nao-aplicado",
            Desfecho::Desconhecido => "desconhecido",
        }
    }
}

pub struct Monitor {
    k: Catalogo,
    pi: TabelaPi,
    man: Manifesto,
    original: Option<Original>,
    /// (ferramenta, papel) → operação admitida pela CEE-S refeita na partida
    admitidas: BTreeMap<(String, String), String>,
    ctx: Contexto,
    ctx_hash: String,
    diario: Box<dyn Diario>,
    vigencia: Box<dyn Vigencia>,
    n: u64,
    /// decididas e ainda não emitidas: n → resumo
    pendentes: BTreeMap<u64, String>,
    parado: Option<String>,
}

fn t(s: &str) -> Valor {
    Valor::Texto(s.to_string())
}

impl Monitor {
    /// Instancia o monitor sobre o juízo **refeito na partida** para o programa carregado. Exige o
    /// catálogo com descritor fechado, o manifesto v2, o perfil `certificado` e o juízo certificado.
    /// Grava o registro de partida antes de devolver.
    #[allow(clippy::too_many_arguments)]
    pub fn novo(
        k: Catalogo,
        pi: TabelaPi,
        man: Manifesto,
        juizo: &Juizo,
        ctx: Contexto,
        mut diario: Box<dyn Diario>,
        vigencia: Box<dyn Vigencia>,
        original: Option<Original>,
    ) -> Result<Monitor, String> {
        if man.politica.is_none() {
            return Err("o manifesto não é v2 (sem política de execução): não serve a uma execução certificada".into());
        }
        if !k.descrito() {
            return Err("o catálogo K não tem descritor fechado em toda operação (K/v2)".into());
        }
        if man.execucao == Execucao::CertificadoSc {
            return Err(
                "o perfil `certificado+sc` exige a segregação de credenciais (E7.2d), que não está implementada".into(),
            );
        }
        if !juizo.certificado() {
            return Err(format!("a CEE-S do programa carregado não certifica ({} recusa(s))", juizo.recusas()));
        }
        if ctx.manifesto != man.hash
            || original.as_ref().map_or(ctx.original != man.hash, |o| ctx.original != o.man.hash)
        {
            return Err("o contexto não corresponde aos manifestos".into());
        }
        let mut admitidas = BTreeMap::new();
        for e in &juizo.emissoes {
            if let Ok(a) = &e.resultado {
                admitidas.insert((e.ferramenta.clone(), e.papel.to_string()), a.operacao.clone());
            }
        }
        let ctx_hash = ctx.hash();
        diario.grava(&Valor::Objeto(vec![
            ("contexto".into(), ctx.valor()),
            ("hcontexto".into(), t(&ctx_hash)),
            ("tipo".into(), t("partida")),
            ("versao".into(), t(crate::VERSAO)),
        ]))?;
        Ok(Monitor {
            k,
            pi,
            man,
            original,
            admitidas,
            ctx,
            ctx_hash,
            diario,
            vigencia,
            n: 0,
            pendentes: BTreeMap::new(),
            parado: None,
        })
    }

    pub fn contexto(&self) -> &Contexto {
        &self.ctx
    }

    pub fn manifesto(&self) -> &Manifesto {
        &self.man
    }

    pub fn catalogo(&self) -> &Catalogo {
        &self.k
    }

    pub fn parado(&self) -> Option<&str> {
        self.parado.as_deref()
    }

    fn para(&mut self, motivo: String) -> String {
        if self.parado.is_none() {
            let _ =
                self.diario.grava(&Valor::Objeto(vec![("motivo".into(), t(&motivo)), ("tipo".into(), t("parada"))]));
            self.parado = Some(motivo.clone());
        }
        motivo
    }

    fn recusa(&mut self, r: &Registro, a: &Autoridade, motivo: String) -> String {
        let gravou = self.diario.grava(&Valor::Objeto(vec![
            ("autoridade".into(), a.valor()),
            ("motivo".into(), t(&motivo)),
            ("resumo".into(), t(&r.resumo())),
            ("tipo".into(), t("recusada")),
        ]));
        if let Err(e) = gravou {
            self.para(format!("diário indisponível: {e}"));
        }
        motivo
    }

    /// A operação da requisição, decidida contra o catálogo, Π e o manifesto dados.
    fn decide_em(
        k: &Catalogo,
        pi: &TabelaPi,
        man: &Manifesto,
        r: &Registro,
        a: &Autoridade,
    ) -> Result<Option<String>, String> {
        let v = match matcher::decide(r, &a.emissor(), k, pi, man) {
            Decisao::Permitida(v) => v,
            Decisao::Recusada(m) => return Err(m),
        };
        match a {
            Autoridade::Ferramenta { .. } => Ok(v.operacao().map(str::to_string)),
            Autoridade::Inferencia { contrato } => {
                // a origem não basta: operação, método, caminho, modelo e campos (E7.2c, 3.3)
                let am = man
                    .inferencia
                    .get(contrato)
                    .ok_or_else(|| format!("contrato `{contrato}` sem autoridade de inferência (manifesto v2)"))?;
                if man.dominios.get(&am.dominio) != Some(r.origem()) {
                    return Err(format!("canal de inferência `{contrato}` para outra origem"));
                }
                let segs: Vec<Seg> = r.segmentos().iter().map(|s| Seg::Lit(s.clone())).collect();
                match k.resolve(&am.dominio, r.metodo(), &segs) {
                    Resolucao::Unica(o) if o.id == am.operacao => {}
                    _ => return Err(format!("requisição de inferência fora da operação `{}`", am.operacao)),
                }
                let modelo = match r.corpo() {
                    Corpo::Json(v) => v.campo("model").and_then(Valor::texto),
                    _ => None,
                };
                if modelo != Some(am.modelo.as_str()) {
                    return Err(format!("modelo diferente do autorizado para `{contrato}`"));
                }
                Ok(Some(am.operacao.clone()))
            }
        }
    }

    /// Decide **esta** requisição para **esta** autoridade. `Ok`: a autorização está gravada.
    pub fn autoriza(&mut self, r: Registro, a: Autoridade) -> Result<Decidido, String> {
        if let Some(p) = &self.parado {
            return Err(format!("monitor parado: {p}"));
        }
        if let Err(e) = self.vigencia.confere() {
            return Err(self.para(e));
        }
        let op = match Monitor::decide_em(&self.k, &self.pi, &self.man, &r, &a) {
            Ok(op) => op,
            Err(m) => return Err(self.recusa(&r, &a, m)),
        };
        // a emissão de ferramenta tem de ser uma das que a CEE-S admitiu na partida, com a mesma
        // operação (a variável do caminho não muda a operação)
        if let Some(chave) = a.chave_admissao() {
            match self.admitidas.get(&chave) {
                Some(o) if Some(o) == op.as_ref() => {}
                Some(_) => return Err(self.recusa(&r, &a, "operação diferente da admitida na partida".into())),
                None => {
                    return Err(self.recusa(
                        &r,
                        &a,
                        format!("emissão `{}` ({}) não admitida na partida", chave.0, chave.1),
                    ))
                }
            }
        }
        // a recuperação: a autoridade original também
        if let (Autoridade::Ferramenta { obrigacao: Some(_), .. }, Some(o)) = (&a, &self.original) {
            match Monitor::decide_em(&o.k, &o.pi, &o.man, &r, &a) {
                Ok(op0) if op0 == op => {
                    // e o descritor do catálogo original (um K novo que afrouxe o descritor não
                    // amplia o que a obrigação antiga pode mandar)
                    if let Some(o0) = op0.as_deref().and_then(|id| o.k.op(id)) {
                        if let Err(m) = confere_descritor(o0, &r) {
                            return Err(self.recusa(&r, &a, format!("fora da autoridade original: {m}")));
                        }
                    }
                }
                Ok(_) => return Err(self.recusa(&r, &a, "a operação difere sob a autoridade original".into())),
                Err(m) => return Err(self.recusa(&r, &a, format!("fora da autoridade original: {m}"))),
            }
        }
        if let Some(id) = &op {
            let o = self.k.op(id).ok_or("operação ausente do catálogo")?.clone();
            if let Err(m) = confere_descritor(&o, &r) {
                return Err(self.recusa(&r, &a, m));
            }
        }
        let resumo = r.resumo();
        let n = self.n + 1;
        let rec = Valor::Objeto(vec![
            ("autoridade".into(), a.valor()),
            ("contexto".into(), t(&self.ctx_hash)),
            ("n".into(), Valor::Int(n as i64)),
            ("operacao".into(), op.as_deref().map_or(Valor::Bool(false), t)),
            ("resumo".into(), t(&resumo)),
            ("tipo".into(), t("autorizada")),
        ]);
        if let Err(e) = self.diario.grava(&rec) {
            return Err(self.para(format!("diário indisponível: {e}")));
        }
        self.n = n;
        self.pendentes.insert(n, resumo.clone());
        Ok(Decidido { n, resumo, registro: r, operacao: op, autoridade: a, contexto: self.ctx_hash.clone() })
    }

    /// Emite a requisição decidida: confere que a decisão é deste monitor e ainda não foi usada,
    /// seleciona a credencial, grava a tentativa e só então chama `envia` com o fio serializado do
    /// registro. `Err` externo: nada saiu. `Ok(Err(_))`: saiu (ou pode ter saído) sem resposta.
    pub fn emite<T, E>(
        &mut self,
        d: Decidido,
        cofre: &dyn Cofre,
        envia: impl FnOnce(&Fio, Option<&(String, String)>) -> Result<(u16, T), E>,
    ) -> Result<Result<(u16, T), E>, String> {
        if d.contexto != self.ctx_hash {
            return Err("decisão de outro contexto".into());
        }
        if self.pendentes.remove(&d.n).as_deref() != Some(d.resumo.as_str()) {
            return Err("decisão já usada ou desconhecida".into());
        }
        if let Some(p) = &self.parado {
            return Err(format!("monitor parado: {p}"));
        }
        let nome = match &d.autoridade {
            Autoridade::Ferramenta { ligacao, .. } => self.man.ligacoes.get(ligacao).and_then(|l| l.credencial.clone()),
            Autoridade::Inferencia { .. } => None,
        };
        let cred = match cofre.credencial(&d.autoridade, nome.as_deref()) {
            Ok(c) => c,
            Err(m) => {
                let _ = self.diario.grava(&Valor::Objeto(vec![
                    ("motivo".into(), t(&m)),
                    ("n".into(), Valor::Int(d.n as i64)),
                    ("tipo".into(), t("sem-credencial")),
                ]));
                return Err(m);
            }
        };
        // **o comprometimento lógico da emissão**: a vigência (manifesto, revogação, frescor,
        // relógio) é conferida de novo aqui, depois da credencial e antes de gravar a tentativa. A
        // emissão é linearizada nessa conferência (na `VigenciaArquivo`, a seção crítica sob a
        // trava do estado, que lê a cadeia e depois o relógio): uma revogação incorporada ou lida
        // ali impede a emissão; uma posterior encontra a requisição em trânsito, que segue e tem
        // o desfecho registrado, e nenhuma emissão nova sai depois (nem reenvio, consulta ou
        // compensação). Não há atomicidade com o provedor remoto (docs/E7-2C.md, seção 5.2)
        if let Err(e) = self.vigencia.confere() {
            let _ = self.diario.grava(&Valor::Objeto(vec![
                ("motivo".into(), t(&e)),
                ("n".into(), Valor::Int(d.n as i64)),
                ("tipo".into(), t("cancelada")),
            ]));
            return Err(self.para(e));
        }
        let fio = d.registro.fio();
        let tentativa = Valor::Objeto(vec![
            ("n".into(), Valor::Int(d.n as i64)),
            ("resumo".into(), t(&d.resumo)),
            ("tipo".into(), t("tentativa")),
        ]);
        if let Err(e) = self.diario.grava(&tentativa) {
            return Err(self.para(format!("diário indisponível: {e}")));
        }
        let r = envia(&fio, cred.as_ref());
        let resp = match &r {
            Ok((s, _)) => Valor::Objeto(vec![
                ("n".into(), Valor::Int(d.n as i64)),
                ("status".into(), Valor::Int(*s as i64)),
                ("tipo".into(), t("resposta")),
            ]),
            Err(_) => Valor::Objeto(vec![("n".into(), Valor::Int(d.n as i64)), ("tipo".into(), t("sem-resposta"))]),
        };
        if let Err(e) = self.diario.grava(&resp) {
            self.para(format!("diário indisponível: {e}"));
        }
        Ok(r)
    }

    /// O desfecho que o runtime atribui à emissão `n` (e à obrigação que ela consultou, se houver).
    pub fn efeito(&mut self, n: u64, obrigacao: Option<&str>, desfecho: Desfecho) {
        let mut o = vec![
            ("desfecho".into(), t(desfecho.nome())),
            ("n".into(), Valor::Int(n as i64)),
            ("tipo".into(), t("efeito")),
        ];
        if let Some(k) = obrigacao {
            o.push(("obrigacao".into(), t(k)));
        }
        if let Err(e) = self.diario.grava(&Valor::Objeto(o)) {
            self.para(format!("diário indisponível: {e}"));
        }
    }

    /// A autoverificação da partida: uma requisição sintética fora de `K` é recusada sem sair da
    /// máquina (nenhum `envia` é chamado). `Err`: o monitor não está recusando o que devia.
    pub fn autoteste(&mut self) -> Result<(), String> {
        // pela primeira ligação do manifesto, sob o prefixo e a origem dela: a recusa tem de vir do
        // catálogo, não de uma ligação desconhecida
        let Some((b, l)) = self.man.ligacoes.iter().next().map(|(b, l)| (b.clone(), l.clone())) else {
            return Ok(());
        };
        let o = self.man.dominios.get(&l.dominio).cloned().ok_or("ligação sem origem")?;
        // uma requisição comprovadamente fora de K: o primeiro par (método, caminho sintético sob
        // o prefixo) que o catálogo não resolve para operação alguma
        let mut alvo = None;
        'busca: for prof in 1..=4 {
            let mut segs = l.prefixo.clone();
            segs.extend((0..prof).map(|i| format!("aletheia-autoteste-{i}")));
            let lits: Vec<Seg> = segs.iter().map(|s| Seg::Lit(s.clone())).collect();
            for m in ["DELETE", "PATCH", "PUT", "POST", "GET"] {
                if matches!(self.k.resolve(&l.dominio, m, &lits), Resolucao::Ausente) {
                    alvo = Some((m, segs));
                    break 'busca;
                }
            }
        }
        let Some((metodo, segs)) = alvo else {
            return Err(
                "autoteste: o catálogo cobre todo caminho sintético; não há requisição fora de K para conferir".into(),
            );
        };
        let r = Registro::novo(o, metodo, segs, vec![], vec![], Corpo::Vazio)?;
        let a = Autoridade::Ferramenta {
            ligacao: b,
            ferramenta: "autoteste".into(),
            efeitos: self.pi.efeitos.keys().cloned().collect(),
            papel: Papel::Principal,
            obrigacao: None,
        };
        if Monitor::decide_em(&self.k, &self.pi, &self.man, &r, &a).is_ok() {
            return Err("autoteste: o monitor permitiu uma requisição fora do catálogo".into());
        }
        self.diario.grava(&Valor::Objeto(vec![("resultado".into(), t("recusada")), ("tipo".into(), t("autoteste"))]))
    }

    /// Os campos observáveis de um registro (para diagnóstico nos testes).
    pub fn campos(r: &Registro) -> BTreeMap<Campo, String> {
        r.campos()
    }
}

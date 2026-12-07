//! **E7.2c: o monitor puro.** Diário, vigência e cofre de mentira; nenhuma rede. O que se testa é
//! o vínculo do `Decidido` (requisição, operação, autoridade, contexto), o diário antes da
//! emissão, a autoridade original e vigente, o descritor fechado e a inferência por operação.

mod comum;

use ath_cee::canonico::{self, Valor, ROTULO_MANIFESTO_V2};
use ath_cee::catalogo::{Catalogo, TabelaPi};
use ath_cee::juizo::{julga, Juizo, Papel};
use ath_cee::manifesto::{Manifesto, Origem};
use ath_cee::matcher::{Corpo, Registro};
use ath_cee::monitor::{Autoridade, Cofre, Contexto, Desfecho, Diario, Monitor, Original, SemCredencial, Vigencia};
use comum::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

const FLOW: &str = "aa00000000000000000000000000000000000000000000000000000000000000";

fn docs(pi_nome: &str) -> (Catalogo, TabelaPi) {
    let k = std::fs::read(format!("{RAIZ}/cee/referencia/e7-2c/K.json")).unwrap();
    let pi = std::fs::read(format!("{RAIZ}/cee/referencia/e7-2c/{pi_nome}")).unwrap();
    (Catalogo::le(&k).unwrap(), TabelaPi::le(&pi).unwrap())
}

fn manifesto_v2(k: &Catalogo, pi: &TabelaPi, seq: i64) -> Manifesto {
    let sk = operador(7);
    let d = json!({
        "fmt": ROTULO_MANIFESTO_V2,
        "implantacao": "teste-e7-2c",
        "seq": seq,
        "emitido_em": AGORA - 1000,
        "valido_ate": AGORA + 1000,
        "k": k.hash,
        "pi": pi.hash,
        "execucao": {"perfil": "certificado", "revogacao_max": 3600, "ath_flow": FLOW,
                     "redirecionamento": "nunca", "proxy": "nenhum"},
        "dominios": {"bank": "http://127.0.0.1:8080", "modelo": "http://127.0.0.1:8081"},
        "ligacoes": {"bank_api": {"dominio": "bank", "credencial": "BANK_TOKEN"}},
        "modelos": {"openai:teste-modelo@e72c": {"dominio": "modelo", "operacao": "modelo.chat", "modelo": "teste-modelo"}},
        "chave": canonico::hex(&publica(&sk)),
    });
    Manifesto::abre(&envelope(ROTULO_MANIFESTO_V2, &d, &sk), &publica(&sk), k, pi, AGORA).unwrap()
}

const PROG: &str = r#"
module teste.monitor

model planner {
  id = "teste-modelo"
  provider = "openai"
  version = "e72c"
  price_in = 0.1
  price_out = 0.1
  ctx = 1000
  max_out = 100
  ttft = 1.0
  per_tok = 0.01
}

tool statement(c: Cap[Bank.Read], account: Text[..16]) -> Text ^ Untrusted
  ! { Bank.Read } reversible latency 5.0

tool pay(c: Cap[Bank.Pay], to: Text[..16] ^ Endorsed, amount: Text[..16] ^ Endorsed, k: own IdemKey) -> Text
  ! { Bank.Pay } compensable by refund provider idempotent latency 5.0

tool refund(c: Cap[Bank.Pay], to: Text[..16] ^ Endorsed, amount: Text[..16] ^ Endorsed, k: own IdemKey) -> Text
  ! { Bank.Pay } reversible provider idempotent latency 5.0

tool schedule(c: Cap[Bank.Pay], to: Text[..16] ^ Endorsed, amount: Text[..16] ^ Endorsed, k: own IdemKey) -> Text
  ! { Bank.Pay } irrevocable provider queryable latency 5.0

bind bank_api {
  url       = env("BANK_URL")
  auth      = secret("BANK_TOKEN")
  status    = "GET /v1/operations"
  statement = "GET /v1/statement -> id"
  pay       = "POST /v1/payments -> id"
  refund    = "POST /v1/refunds -> id"
  schedule  = "POST /v1/schedules -> id"
}

agent A(c: Cap[Bank.Read])
  budget [tok <= 100, usd <= 0.10, wall <= 10.0]
{
  on go(account: Text[..16] ^ Trusted) -> Text ! { Bank.Read } {
    statement(c, account)
  }
}
"#;

#[derive(Clone, Default)]
struct Mem(Rc<RefCell<Vec<Valor>>>, Rc<RefCell<Option<usize>>>);

impl Diario for Mem {
    fn grava(&mut self, r: &Valor) -> Result<(), String> {
        if self.1.borrow().is_some_and(|n| self.0.borrow().len() >= n) {
            return Err("disco cheio".into());
        }
        self.0.borrow_mut().push(r.clone());
        Ok(())
    }
}

impl Mem {
    fn tipos(&self) -> Vec<String> {
        self.0.borrow().iter().map(|v| v.campo("tipo").and_then(Valor::texto).unwrap().to_string()).collect()
    }
}

#[derive(Clone, Default)]
struct Vig(Rc<RefCell<Option<String>>>);

impl Vigencia for Vig {
    fn confere(&mut self) -> Result<(), String> {
        match &*self.0.borrow() {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
}

struct Cenario {
    m: Monitor,
    diario: Mem,
    vig: Vig,
}

fn juizo(k: &Catalogo, pi: &TabelaPi, man: &Manifesto) -> Juizo {
    julga(&modulo(PROG), k, pi, man)
}

fn cenario() -> Cenario {
    cenario_em("run-1")
}

fn cenario_em(execucao: &str) -> Cenario {
    let (k, pi) = docs("Pi.json");
    let man = manifesto_v2(&k, &pi, 1);
    let j = juizo(&k, &pi, &man);
    assert!(j.certificado(), "{:#?}", j);
    let diario = Mem::default();
    let vig = Vig::default();
    let ctx = Contexto {
        execucao: execucao.into(),
        decisao: "d".into(),
        manifesto: man.hash.clone(),
        original: man.hash.clone(),
    };
    let m = Monitor::novo(k, pi, man, &j, ctx, Box::new(diario.clone()), Box::new(vig.clone()), None).unwrap();
    Cenario { m, diario, vig }
}

fn bank() -> Origem {
    Origem::le("http://127.0.0.1:8080").unwrap()
}

fn pagamento(corpo: Value) -> Registro {
    Registro::novo(
        bank(),
        "POST",
        vec!["v1".into(), "payments".into()],
        vec![],
        vec![("content-type".into(), "application/json".into()), ("idempotency-key".into(), "run-1:k1".into())],
        Corpo::Json(valor(&corpo)),
    )
    .unwrap()
}

fn ferramenta(t: &str, efeitos: &[&str], papel: Papel, obrigacao: Option<&str>) -> Autoridade {
    Autoridade::Ferramenta {
        ligacao: "bank_api".into(),
        ferramenta: t.into(),
        efeitos: efeitos.iter().map(|s| s.to_string()).collect(),
        papel,
        obrigacao: obrigacao.map(String::from),
    }
}

fn pay() -> Autoridade {
    ferramenta("pay", &["Bank.Pay"], Papel::Principal, None)
}

type Cred<'a> = Option<&'a (String, String)>;

/// Um envio fingido: devolve 200 e conta as chamadas.
fn envia(n: &RefCell<u32>) -> impl FnOnce(&ath_cee::matcher::Fio, Cred) -> Result<(u16, ()), ()> + '_ {
    move |_, _| {
        *n.borrow_mut() += 1;
        Ok((200, ()))
    }
}

struct Token;
impl Cofre for Token {
    fn credencial(&self, _: &Autoridade, nome: Option<&str>) -> Result<Option<(String, String)>, String> {
        Ok(nome.map(|n| ("authorization".into(), format!("Bearer segredo-de-{n}"))))
    }
}

#[test]
fn decidido_vincula_requisicao_operacao_autoridade_e_contexto() {
    let mut c = cenario();
    let r = pagamento(json!({"to": "ACME", "amount": "1.00"}));
    let resumo = r.resumo();
    let d = c.m.autoriza(r.clone(), pay()).unwrap();
    assert_eq!(d.operacao(), Some("bank.payment.create"));
    assert_eq!(d.resumo(), resumo);
    assert_eq!(d.registro(), &r);
    assert_eq!(d.autoridade(), &pay());
    // a autorização está no diário ANTES de qualquer envio, com o resumo e o contexto
    assert_eq!(c.diario.tipos(), ["partida", "autorizada"]);
    let a = c.diario.0.borrow()[1].clone();
    assert_eq!(a.campo("resumo").and_then(Valor::texto), Some(resumo.as_str()));
    assert_eq!(a.campo("contexto").and_then(Valor::texto), Some(c.m.contexto().hash().as_str()));
    // a emissão: tentativa antes do envio, resposta depois; a credencial só no fio
    let n = RefCell::new(0);
    let mut visto = None;
    let out =
        c.m.emite(d, &Token, |fio, cred| {
            visto = Some((fio.url.clone(), cred.cloned()));
            *n.borrow_mut() += 1;
            Ok::<_, ()>((201, ()))
        })
        .unwrap();
    assert!(out.is_ok() && *n.borrow() == 1);
    let (url, cred) = visto.unwrap();
    assert_eq!(url, "http://127.0.0.1:8080/v1/payments");
    assert_eq!(cred.unwrap().1, "Bearer segredo-de-BANK_TOKEN");
    assert_eq!(c.diario.tipos(), ["partida", "autorizada", "tentativa", "resposta"]);
    assert!(!format!("{:?}", c.diario.0.borrow()).contains("segredo-de"), "a credencial entrou no diário");
    c.m.efeito(1, Some("run-1:k1"), Desfecho::Confirmado);
    assert_eq!(c.diario.tipos().last().unwrap(), "efeito");
}

#[test]
fn uma_decisao_nao_serve_a_outra_requisicao_nem_a_outro_monitor() {
    let mut c = cenario();
    let mut outro = cenario();
    let d = c.m.autoriza(pagamento(json!({"to": "ACME", "amount": "1.00"})), pay()).unwrap();
    let n = RefCell::new(0);
    // outro monitor (outro contexto) não emite a decisão deste
    assert!(outro.m.emite(d, &SemCredencial, envia(&n)).is_err());
    assert_eq!(*n.borrow(), 0);
    // nem quando o outro monitor tem pendente uma decisão de mesmo número e mesmo resumo (a mesma
    // requisição, noutra execução): a decisão vale só no seu contexto
    let mut a = cenario_em("run-a");
    let mut b = cenario_em("run-b");
    let da = a.m.autoriza(pagamento(json!({"to": "ACME", "amount": "1.00"})), pay()).unwrap();
    let db = b.m.autoriza(pagamento(json!({"to": "ACME", "amount": "1.00"})), pay()).unwrap();
    assert_eq!((da.n(), da.resumo()), (db.n(), db.resumo()));
    let m = RefCell::new(0);
    let e = b.m.emite(da, &Token, envia(&m)).unwrap_err();
    assert!(e.contains("contexto"), "{e}");
    assert_eq!(*m.borrow(), 0);
    assert!(b.m.emite(db, &Token, envia(&m)).unwrap().is_ok());
    assert_eq!(*m.borrow(), 1);
    // nem outro monitor do MESMO contexto (o tipo não impede: a decisão é de um valor, não de um
    // monitor) quando ele não a autorizou: a conferência de pendentes recusa (mutante E02)
    let mut a1 = cenario_em("run-a");
    let mut a2 = cenario_em("run-a");
    let d1 = a1.m.autoriza(pagamento(json!({"to": "ACME", "amount": "1.00"})), pay()).unwrap();
    let e = a2.m.emite(d1, &Token, envia(&m)).unwrap_err();
    assert!(e.contains("decisão já usada ou desconhecida"), "{e}");
    assert_eq!(*m.borrow(), 1);
    // a decisão foi consumida; uma nova requisição (o reenvio) passa por `autoriza` de novo
    let d1 = c.m.autoriza(pagamento(json!({"to": "ACME", "amount": "1.00"})), pay()).unwrap();
    let d2 =
        c.m.autoriza(
            pagamento(json!({"to": "ACME", "amount": "1.00"})),
            ferramenta("pay", &["Bank.Pay"], Papel::Principal, Some("run-1:k1")),
        )
        .unwrap();
    assert_ne!(d1.n(), d2.n());
    assert!(c.m.emite(d1, &Token, envia(&n)).unwrap().is_ok());
    assert!(c.m.emite(d2, &Token, envia(&n)).unwrap().is_ok());
    assert_eq!(*n.borrow(), 2);
    let autorizadas = c.diario.tipos().iter().filter(|t| *t == "autorizada").count();
    assert_eq!(autorizadas, 3, "toda emissão tem a sua autorização");
}

#[test]
fn sem_diario_nao_ha_emissao() {
    // falha na gravação da autorização: nenhum Decidido
    let mut c = cenario();
    *c.diario.1.borrow_mut() = Some(1);
    assert!(c.m.autoriza(pagamento(json!({"to": "A", "amount": "1"})), pay()).is_err());
    assert!(c.m.parado().is_some());
    // falha na gravação da tentativa: nada é enviado
    let mut c = cenario();
    let d = c.m.autoriza(pagamento(json!({"to": "A", "amount": "1"})), pay()).unwrap();
    *c.diario.1.borrow_mut() = Some(2);
    let n = RefCell::new(0);
    assert!(c.m.emite(d, &Token, envia(&n)).is_err());
    assert_eq!(*n.borrow(), 0);
    assert!(c.m.parado().is_some());
}

#[test]
fn descritor_fechado_campos_tipos_obrigatorios_e_parametros_de_caminho() {
    let mut c = cenario();
    let casos = [
        json!({"to": "ACME", "amount": "1.00", "memo": "a mais"}),
        json!({"to": "ACME"}),
        json!({"to": "ACME", "amount": 100}),
        json!({"to": ["ACME"], "amount": "1.00"}),
    ];
    for corpo in casos {
        assert!(c.m.autoriza(pagamento(corpo.clone()), pay()).is_err(), "{corpo}");
    }
    // parâmetro de caminho com o prefixo do descritor
    let leitura = |id: &str| {
        Registro::novo(bank(), "GET", vec!["v1".into(), "payments".into(), id.into()], vec![], vec![], Corpo::Vazio)
            .unwrap()
    };
    let (k, pi) = docs("Pi.json");
    let man = manifesto_v2(&k, &pi, 1);
    let o = k.op("bank.payment.read").unwrap();
    assert!(ath_cee::matcher::confere_descritor(o, &leitura("pay_123")).is_ok());
    assert!(ath_cee::matcher::confere_descritor(o, &leitura("re_123")).is_err());
    // consulta: campo a mais e obrigatório ausente
    let ext = |q: Vec<(&str, &str)>| {
        Registro::novo(
            bank(),
            "GET",
            vec!["v1".into(), "statement".into()],
            q.into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            vec![],
            Corpo::Vazio,
        )
        .unwrap()
    };
    let st = k.op("bank.statement.read").unwrap();
    assert!(ath_cee::matcher::confere_descritor(st, &ext(vec![("account", "T")])).is_ok());
    assert!(ath_cee::matcher::confere_descritor(st, &ext(vec![])).is_err());
    assert!(ath_cee::matcher::confere_descritor(st, &ext(vec![("account", "T"), ("limit", "9")])).is_err());
    drop(man);
    assert!(c.diario.tipos().iter().all(|t| t != "autorizada"));
}

#[test]
fn metodo_destino_e_prefixo_trocados_sao_recusados() {
    let mut c = cenario();
    let base = |o: &str, m: &str, segs: &[&str]| {
        Registro::novo(
            Origem::le(o).unwrap(),
            m,
            segs.iter().map(|s| s.to_string()).collect(),
            vec![],
            vec![("content-type".into(), "application/json".into())],
            Corpo::Json(valor(&json!({"to": "A", "amount": "1"}))),
        )
        .unwrap()
    };
    for r in [
        base("http://127.0.0.1:9999", "POST", &["v1", "payments"]),
        base("http://127.0.0.1:8080", "PUT", &["v1", "payments"]),
        base("http://127.0.0.1:8080", "POST", &["v1", "wires"]),
        base("http://127.0.0.1:8080", "POST", &["v2", "payments"]),
        base("http://127.0.0.1:8081", "POST", &["v1", "payments"]),
    ] {
        assert!(c.m.autoriza(r.clone(), pay()).is_err(), "{r:?}");
    }
}

#[test]
fn autoridade_e_papel_substituidos_sao_recusados() {
    let mut c = cenario();
    let r = || pagamento(json!({"to": "A", "amount": "1"}));
    // efeitos de leitura para um pagamento
    assert!(c.m.autoriza(r(), ferramenta("pay", &["Bank.Read"], Papel::Principal, None)).is_err());
    // a ferramenta de leitura emitindo um pagamento (não admitida na partida com essa operação)
    assert!(c.m.autoriza(r(), ferramenta("statement", &["Bank.Pay"], Papel::Principal, None)).is_err());
    // uma ferramenta que o programa não tem
    assert!(c.m.autoriza(r(), ferramenta("wire", &["Bank.Pay"], Papel::Principal, None)).is_err());
    // um pagamento em papel de consulta
    assert!(c.m.autoriza(r(), ferramenta("pay", &["Bank.Pay"], Papel::Status, Some("k1"))).is_err());
    // compensação em nome de outra operação (o par admitido é refund por pay)
    let estorno = Registro::novo(
        bank(),
        "POST",
        vec!["v1".into(), "refunds".into()],
        vec![],
        vec![("content-type".into(), "application/json".into())],
        Corpo::Json(valor(&json!({"to": "A", "amount": "1"}))),
    )
    .unwrap();
    assert!(c
        .m
        .autoriza(
            estorno.clone(),
            ferramenta("refund", &["Bank.Pay"], Papel::Compensacao { de: "schedule".into() }, Some("k"))
        )
        .is_err());
    assert!(c
        .m
        .autoriza(estorno, ferramenta("refund", &["Bank.Pay"], Papel::Compensacao { de: "pay".into() }, Some("k")))
        .is_ok());
}

#[test]
fn recuperacao_exige_a_autoridade_original_e_a_vigente() {
    let (k, pi) = docs("Pi.json");
    let (_, pi_red) = docs("Pi-reduzida.json");
    // a original (Π reduzida) só consultava; a vigente agenda
    let man = manifesto_v2(&k, &pi, 2);
    let man0 = manifesto_v2(&k, &pi_red, 1);
    let j = juizo(&k, &pi, &man);
    let ctx = Contexto {
        execucao: "r".into(),
        decisao: "d".into(),
        manifesto: man.hash.clone(),
        original: man0.hash.clone(),
    };
    let diario = Mem::default();
    let mut m = Monitor::novo(
        k.clone(),
        pi,
        man,
        &j,
        ctx,
        Box::new(diario.clone()),
        Box::new(Vig::default()),
        Some(Original { k, pi: pi_red, man: man0 }),
    )
    .unwrap();
    let r = || {
        Registro::novo(
            bank(),
            "POST",
            vec!["v1".into(), "schedules".into()],
            vec![],
            vec![("content-type".into(), "application/json".into())],
            Corpo::Json(valor(&json!({"to": "A", "amount": "1"}))),
        )
        .unwrap()
    };
    let sch = |o: Option<&str>| ferramenta("schedule", &["Bank.Pay"], Papel::Principal, o.map(String::from).as_deref());
    // uma chamada nova segue só a vigente
    assert!(m.autoriza(r(), sch(None)).is_ok());
    // o reenvio de uma obrigação: tem de caber também na original (Π reduzida, sem agendamento)
    let e = m.autoriza(r(), sch(Some("r:k1"))).unwrap_err();
    assert!(e.contains("autoridade original"), "{e}");
    // a consulta administrativa da obrigação cabe nas duas
    let consulta = Registro::novo(
        bank(),
        "GET",
        vec!["v1".into(), "operations".into()],
        vec![("tool".into(), "schedule".into()), ("key".into(), "r:k1".into())],
        vec![],
        Corpo::Vazio,
    )
    .unwrap();
    let ok = m.autoriza(consulta, ferramenta("schedule", &["Bank.Pay"], Papel::Status, Some("r:k1")));
    assert!(ok.is_ok(), "{:?}", ok.err());
}

#[test]
fn vigencia_vencida_ou_revogada_para_o_monitor() {
    let mut c = cenario();
    *c.vig.0.borrow_mut() = Some("revogação vencida".into());
    assert!(c.m.autoriza(pagamento(json!({"to": "A", "amount": "1"})), pay()).is_err());
    // parou: mesmo com a vigência de volta, nada mais é decidido nesta execução
    *c.vig.0.borrow_mut() = None;
    assert!(c.m.autoriza(pagamento(json!({"to": "A", "amount": "1"})), pay()).is_err());
    assert!(c.diario.tipos().contains(&"parada".to_string()));
}

fn chat(model: &str, extra: Value) -> Registro {
    let mut b = json!({"model": model, "messages": [{"role": "user", "content": "oi"}], "temperature": 0,
                       "max_completion_tokens": 100});
    for (k, v) in extra.as_object().unwrap() {
        b[k] = v.clone();
    }
    Registro::novo(
        Origem::le("http://127.0.0.1:8081").unwrap(),
        "POST",
        vec!["v1".into(), "chat".into(), "completions".into()],
        vec![],
        vec![("content-type".into(), "application/json".into())],
        Corpo::Json(valor(&b)),
    )
    .unwrap()
}

#[test]
fn inferencia_decidida_por_operacao_modelo_e_parametros_nao_so_pela_origem() {
    let mut c = cenario();
    let inf = || Autoridade::Inferencia { contrato: "openai:teste-modelo@e72c".into() };
    assert!(c.m.autoriza(chat("teste-modelo", json!({})), inf()).is_ok());
    // outro modelo, na mesma origem
    assert!(c.m.autoriza(chat("modelo-caro", json!({})), inf()).is_err());
    // parâmetro fora do descritor (ferramentas, por exemplo) e limite excedido
    assert!(c.m.autoriza(chat("teste-modelo", json!({"tools": []})), inf()).is_err());
    assert!(c.m.autoriza(chat("teste-modelo", json!({"max_completion_tokens": 100000})), inf()).is_err());
    // outro caminho na mesma origem
    let outro = Registro::novo(
        Origem::le("http://127.0.0.1:8081").unwrap(),
        "POST",
        vec!["v1".into(), "embeddings".into()],
        vec![],
        vec![],
        Corpo::Json(valor(&json!({"model": "teste-modelo"}))),
    )
    .unwrap();
    assert!(c.m.autoriza(outro, inf()).is_err());
    // outra operação do catálogo no mesmo provedor, com campos que o descritor do chat aceitaria
    let mut resp = chat("teste-modelo", json!({}));
    resp = Registro::novo(
        resp.origem().clone(),
        "POST",
        vec!["v1".into(), "responses".into()],
        vec![],
        resp.cabecalhos().to_vec(),
        resp.corpo().clone(),
    )
    .unwrap();
    let e = c.m.autoriza(resp, inf()).unwrap_err();
    assert!(e.contains("fora da operação"), "{e}");
    // a mesma operação noutra origem
    let mut fora = chat("teste-modelo", json!({}));
    fora = Registro::novo(
        Origem::le("http://127.0.0.1:9999").unwrap(),
        "POST",
        fora.segmentos().to_vec(),
        vec![],
        fora.cabecalhos().to_vec(),
        fora.corpo().clone(),
    )
    .unwrap();
    let e = c.m.autoriza(fora, inf()).unwrap_err();
    assert!(e.contains("outra origem"), "{e}");
    // um contrato sem autoridade de inferência
    assert!(c.m.autoriza(chat("teste-modelo", json!({})), Autoridade::Inferencia { contrato: "x".into() }).is_err());
    // a autoridade de ferramenta não serve à inferência
    assert!(c.m.autoriza(chat("teste-modelo", json!({})), pay()).is_err());
}

#[test]
fn autoteste_recusa_sem_emitir() {
    let mut c = cenario();
    c.m.autoteste().unwrap();
    assert_eq!(c.diario.tipos(), ["partida", "autoteste"]);
}

#[test]
fn partida_exige_k_v2_manifesto_v2_perfil_certificado_e_juizo_certificado() {
    let (k, pi) = docs("Pi.json");
    let man = manifesto_v2(&k, &pi, 1);
    let ctx = || Contexto {
        execucao: "r".into(),
        decisao: "d".into(),
        manifesto: man.hash.clone(),
        original: man.hash.clone(),
    };
    let j = juizo(&k, &pi, &man);
    // juízo com recusa
    let mut ruim = j.clone();
    ruim.modelos.push(("x".into(), Err(ath_cee::juizo::Motivo::Mcp)));
    assert!(Monitor::novo(
        k.clone(),
        pi.clone(),
        man.clone(),
        &ruim,
        ctx(),
        Box::new(Mem::default()),
        Box::new(Vig::default()),
        None
    )
    .is_err());
    // manifesto v1
    let (_, kr) = k_ref();
    let (_, pr) = pi_ref();
    let m1 = manifesto("rc5");
    let ctx1 =
        Contexto { execucao: "r".into(), decisao: "d".into(), manifesto: m1.hash.clone(), original: m1.hash.clone() };
    assert!(Monitor::novo(kr, pr, m1, &j, ctx1, Box::new(Mem::default()), Box::new(Vig::default()), None).is_err());
    // manifesto v1 sobre o mesmo K/v2 e Π (sem política de execução)
    let sk = operador(7);
    let d1 = json!({
        "fmt": ath_cee::canonico::ROTULO_MANIFESTO, "implantacao": "teste-e7-2c", "seq": 1,
        "emitido_em": AGORA - 1000, "valido_ate": AGORA + 1000, "k": k.hash, "pi": pi.hash,
        "execucao": "certificado", "dominios": {"bank": "http://127.0.0.1:8080"},
        "ligacoes": {"bank_api": {"dominio": "bank", "credencial": "BANK_TOKEN"}}, "modelos": {},
        "chave": canonico::hex(&publica(&sk)),
    });
    let m1 = Manifesto::abre(&envelope(ath_cee::canonico::ROTULO_MANIFESTO, &d1, &sk), &publica(&sk), &k, &pi, AGORA)
        .unwrap();
    let ctx1 =
        Contexto { execucao: "r".into(), decisao: "d".into(), manifesto: m1.hash.clone(), original: m1.hash.clone() };
    let e =
        Monitor::novo(k.clone(), pi.clone(), m1, &j, ctx1, Box::new(Mem::default()), Box::new(Vig::default()), None)
            .err()
            .unwrap();
    assert!(e.contains("v2"), "{e}");
    // contexto que não é o do manifesto
    let mut c2 = ctx();
    c2.manifesto = "0".repeat(64);
    assert!(Monitor::novo(k, pi, man, &j, c2, Box::new(Mem::default()), Box::new(Vig::default()), None).is_err());
}

/// O registro serializado é determinístico, e o resumo muda com qualquer campo.
#[test]
fn fio_e_resumo_deterministicos() {
    let a = pagamento(json!({"to": "ACME", "amount": "1.00"}));
    let b = pagamento(json!({"amount": "1.00", "to": "ACME"}));
    assert_eq!(a.fio(), b.fio());
    assert_eq!(a.resumo(), b.resumo());
    assert_eq!(a.fio().corpo, br#"{"amount":"1.00","to":"ACME"}"#);
    let c = pagamento(json!({"to": "ACME", "amount": "1.01"}));
    assert_ne!(a.resumo(), c.resumo());
    let q = Registro::novo(
        bank(),
        "GET",
        vec!["v1".into(), "a b".into()],
        vec![("z".into(), "1/2".into()), ("a".into(), "é".into())],
        vec![],
        Corpo::Vazio,
    )
    .unwrap();
    assert_eq!(q.fio().url, "http://127.0.0.1:8080/v1/a%20b?a=%C3%A9&z=1%2F2");
}

// A não reutilização por construção (`Decidido` não é `Clone`; `emite` o consome) está nos
// doctests `compile_fail` de `ath_cee::monitor::Decidido`.

#[test]
fn diario_canonico() {
    // os registros do diário são valores canônicos (sem float, sem null)
    let mut c = cenario();
    let _ = c.m.autoriza(pagamento(json!({"to": "A", "amount": "1"})), pay());
    for v in c.diario.0.borrow().iter() {
        let s = canonico::serializa(v);
        assert_eq!(canonico::le(s.as_bytes()).unwrap(), *v);
    }
}

/// **O descritor da autoridade original.** O K vigente afrouxa o descritor do pagamento (aceita
/// `memo`); uma chamada nova segue o vigente, mas o reenvio de uma obrigação da execução original
/// não pode mandar o campo que o K original recusava.
#[test]
fn recuperacao_confere_o_descritor_do_catalogo_original() {
    let (k0, pi) = docs("Pi.json");
    let mut kj: Value =
        serde_json::from_slice(&std::fs::read(format!("{RAIZ}/cee/referencia/e7-2c/K.json")).unwrap()).unwrap();
    for o in kj["operacoes"].as_array_mut().unwrap() {
        if o["id"] == "bank.payment.create" {
            o["campos"]["memo"] = json!({"local": "corpo", "tipo": "texto", "obrigatorio": false});
        }
    }
    let k = Catalogo::le(&bytes(&kj)).unwrap();
    assert_ne!(k.hash, k0.hash);
    let man = manifesto_v2(&k, &pi, 2);
    let man0 = manifesto_v2(&k0, &pi, 1);
    let j = juizo(&k, &pi, &man);
    let ctx = Contexto {
        execucao: "r".into(),
        decisao: "d".into(),
        manifesto: man.hash.clone(),
        original: man0.hash.clone(),
    };
    let mut m = Monitor::novo(
        k,
        pi.clone(),
        man,
        &j,
        ctx,
        Box::new(Mem::default()),
        Box::new(Vig::default()),
        Some(Original { k: k0, pi, man: man0 }),
    )
    .unwrap();
    let com_memo = || pagamento(json!({"to": "A", "amount": "1", "memo": "x"}));
    assert!(m.autoriza(com_memo(), pay()).is_ok());
    let e = m.autoriza(com_memo(), ferramenta("pay", &["Bank.Pay"], Papel::Principal, Some("r:k1"))).unwrap_err();
    assert!(e.contains("autoridade original") && e.contains("memo"), "{e}");
    assert!(m
        .autoriza(
            pagamento(json!({"to": "A", "amount": "1"})),
            ferramenta("pay", &["Bank.Pay"], Papel::Principal, Some("r:k1"))
        )
        .is_ok());
}

#[test]
fn cabecalho_com_controle_e_recusado() {
    let r = Registro::novo(
        bank(),
        "POST",
        vec!["v1".into(), "payments".into()],
        vec![],
        vec![("idempotency-key".into(), "k\r\nx-injetado: 1".into())],
        Corpo::Vazio,
    );
    assert!(r.unwrap_err().contains("controle"));
}

/// **Revogação entre `autoriza` e `emite`.** A vigência é conferida de novo no ponto da emissão
/// (depois da credencial, antes da tentativa): revogada nesse intervalo, a decisão é cancelada, o
/// monitor para e nada é enviado.
#[test]
fn revogacao_entre_autoriza_e_emite_cancela_a_emissao() {
    let mut c = cenario();
    let d = c.m.autoriza(pagamento(json!({"to": "A", "amount": "1"})), pay()).unwrap();
    *c.vig.0.borrow_mut() = Some("o manifesto desta execução foi revogado ou substituído".into());
    let n = RefCell::new(0);
    let e = c.m.emite(d, &Token, envia(&n)).unwrap_err();
    assert!(e.contains("revogado"), "{e}");
    assert_eq!(*n.borrow(), 0, "a requisição saiu depois da revogação");
    let tipos = c.diario.tipos();
    assert!(tipos.contains(&"cancelada".to_string()) && tipos.contains(&"parada".to_string()), "{tipos:?}");
    assert!(!tipos.contains(&"tentativa".to_string()));
    // e a vigência de volta não reabre a execução
    *c.vig.0.borrow_mut() = None;
    assert!(c.m.autoriza(pagamento(json!({"to": "A", "amount": "1"})), pay()).is_err());
}

/// **Revogação durante a emissão (em trânsito).** Persistida depois do ponto da emissão, ela
/// encontra a requisição já autorizada no fio: a requisição segue, o desfecho é registrado, e
/// nenhuma decisão nova (nem reenvio, nem consulta) passa depois.
#[test]
fn revogacao_com_requisicao_em_transito() {
    let mut c = cenario();
    let d = c.m.autoriza(pagamento(json!({"to": "A", "amount": "1"})), pay()).unwrap();
    let vig = c.vig.clone();
    let r =
        c.m.emite(d, &Token, |_, _| {
            // a revogação chega enquanto a requisição está no fio
            *vig.0.borrow_mut() = Some("revogado".into());
            Ok::<_, ()>((200, ()))
        })
        .unwrap();
    assert!(r.is_ok());
    assert_eq!(c.diario.tipos(), ["partida", "autorizada", "tentativa", "resposta"]);
    c.m.efeito(1, None, Desfecho::Confirmado);
    let consulta = ferramenta("pay", &["Bank.Pay"], Papel::Status, Some("run-1:k1"));
    let q = Registro::novo(
        bank(),
        "GET",
        vec!["v1".into(), "operations".into()],
        vec![("tool".into(), "pay".into()), ("key".into(), "run-1:k1".into())],
        vec![],
        Corpo::Vazio,
    )
    .unwrap();
    assert!(c.m.autoriza(q, consulta).is_err(), "decisão nova depois da revogação");
}

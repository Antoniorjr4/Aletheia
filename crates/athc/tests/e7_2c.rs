//! **E7.2c: o monitor de referência, de ponta a ponta.** O `athc run --cee certificado` contra
//! provedores locais instrumentados: um servidor HTTP deste teste, que registra cada requisição
//! que chega (método, alvo, cabeçalhos e bytes do corpo) num registro **independente do ARX**
//! (`provedor.jsonl`, escrito por este processo). A matriz decisão × requisição observada confere
//! a captura contra o diário do monitor: toda requisição que chegou tem uma autorização e uma
//! tentativa gravadas antes, com o mesmo resumo; nada chega sem decisão.
//!
//! Sem rede externa, sem gasto: o canal de inferência é um servidor local que imita a API de chat.
//! O verificador de fluxo é o `ath-flow` do CI (`ATH_FLOW`); sem ele e sem `ATH_REQUIRE_FLOW`, os
//! testes de execução não rodam (a partida certificada exige o binário fixado no manifesto).

use ath_cee::canonico::{self, Valor, ROTULO_MANIFESTO, ROTULO_MANIFESTO_V2, ROTULO_REVOGACAO_V2};
use ath_cee::catalogo::{Catalogo, TabelaPi};
use ath_cee::manifesto::{mensagem, Manifesto, Revogacao, ELO_ZERO};
use ath_cee::matcher::{Corpo, Registro};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value as Json};
use sha2::Digest;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

const TOKEN: &str = "segredo-e72c-nao-pode-vazar";
const CHAVE_API: &str = "chave-de-inferencia-local";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

/// O resultado do handler (`◀ resultado: "…"`), se houve.
fn resultado(o: &Output) -> Option<String> {
    let t = text(o);
    let l = t.lines().find(|l| l.contains("◀ resultado:"))?;
    Some(l.split("◀ resultado:").nth(1)?.trim().trim_matches('"').to_string())
}

/// A partida (ou a execução) foi recusada com um motivo que contém `motivo`; o motivo vai para a
/// evidência (`--nocapture`).
fn recusada(caso: &str, o: &Output, motivo: &str) {
    let t = text(o);
    let linha = t.lines().find(|l| l.contains("erro:")).unwrap_or_default().trim().to_string();
    eprintln!("· {caso}: {linha}");
    assert!(!o.status.success(), "{caso}: não foi recusada:\n{t}");
    assert!(linha.contains(motivo), "{caso}: motivo inesperado (esperava `{motivo}`):\n{t}");
}
fn agora() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// O `ath-flow` que a partida vai usar, como o `athc` o encontra. Sem ele: `None` (o teste não
/// roda), a menos que `ATH_REQUIRE_FLOW` exija.
fn flow() -> Option<PathBuf> {
    let p = std::env::var_os("ATH_FLOW")
        .map(PathBuf::from)
        .or_else(|| Some(root().join("lean/.lake/build/bin/ath-flow")).filter(|p| p.is_file()));
    if p.is_none() && std::env::var_os("ATH_REQUIRE_FLOW").is_some_and(|v| !v.is_empty() && v != "0") {
        panic!("ATH_REQUIRE_FLOW: sem o binário ath-flow");
    }
    p
}

fn sha256(p: &Path) -> String {
    canonico::hex(&sha2::Sha256::digest(std::fs::read(p).unwrap()))
}

// ------------------------------------------------------------------------ documentos assinados

fn operador() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}
fn publica() -> [u8; 32] {
    operador().verifying_key().to_bytes()
}

fn valor(v: &Json) -> Valor {
    arx::cee::valor(v).unwrap()
}

fn envelope(rotulo: &str, doc: &Json) -> Vec<u8> {
    let corpo = canonico::serializa(&valor(doc)).into_bytes();
    let sig = operador().sign(&mensagem(rotulo, &corpo));
    canonico::serializa(&Valor::Objeto(vec![
        ("assinatura".into(), Valor::Texto(canonico::hex(&sig.to_bytes()))),
        ("documento".into(), valor(doc)),
    ]))
    .into_bytes()
}

fn referencia(nome: &str) -> Vec<u8> {
    std::fs::read(root().join("cee/referencia/e7-2c").join(nome)).unwrap()
}

// ------------------------------------------------------------------------ o provedor instrumentado

#[derive(Clone, Debug)]
struct Captura {
    porta: u16,
    metodo: String,
    alvo: String,
    cabecalhos: Vec<(String, String)>,
    corpo: Vec<u8>,
    /// quando chegou ao provedor (relógio deste processo)
    quando: std::time::Instant,
}

/// Como o provedor responde (mudável durante a execução).
#[derive(Clone, Debug)]
struct Modo {
    conservado: bool,
    /// o beneficiário cujo pagamento o provedor recusa (422)
    recusa_pagamento: Option<String>,
    agendamento: u16,
    /// atraso (ms) na resposta do extrato
    atraso_extrato: u64,
    /// atraso (ms) na resposta de cada pagamento
    atraso_pagamento: u64,
    redireciona: Option<String>,
    /// só redireciona este método (`None`: todos)
    redireciona_metodo: Option<String>,
    modelo_responde: String,
}

impl Default for Modo {
    fn default() -> Modo {
        Modo {
            conservado: true,
            recusa_pagamento: None,
            agendamento: 200,
            atraso_extrato: 0,
            atraso_pagamento: 0,
            redireciona: None,
            redireciona_metodo: None,
            modelo_responde: "{\"value\":{\"kind\":\"R\",\"answer\":\"ok\"}}".into(),
        }
    }
}

#[derive(Clone)]
struct Provedor {
    porta: u16,
    log: Arc<Mutex<Vec<Captura>>>,
    modo: Arc<Mutex<Modo>>,
}

fn responde(s: &mut TcpStream, code: u16, extra: &str, corpo: &str) {
    let r = format!(
        "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{corpo}",
        corpo.len()
    );
    let _ = s.write_all(r.as_bytes());
}

impl Provedor {
    fn inicia(arquivo: PathBuf) -> Provedor {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let porta = l.local_addr().unwrap().port();
        let p = Provedor { porta, log: Arc::default(), modo: Arc::default() };
        let q = p.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                q.atende(s, &arquivo);
            }
        });
        p
    }

    fn atende(&self, stream: TcpStream, arquivo: &Path) {
        let mut rd = BufReader::new(stream.try_clone().unwrap());
        let mut primeira = String::new();
        if rd.read_line(&mut primeira).is_err() || primeira.is_empty() {
            return;
        }
        let mut cab = Vec::new();
        let mut len = 0usize;
        loop {
            let mut h = String::new();
            if rd.read_line(&mut h).is_err() || h.trim().is_empty() {
                break;
            }
            let (k, v) = h.trim_end().split_once(':').unwrap();
            let (k, v) = (k.to_ascii_lowercase(), v.trim().to_string());
            if k == "content-length" {
                len = v.parse().unwrap();
            }
            cab.push((k, v));
        }
        let mut corpo = vec![0u8; len];
        rd.read_exact(&mut corpo).unwrap();
        let mut it = primeira.split_whitespace();
        let c = Captura {
            porta: self.porta,
            metodo: it.next().unwrap().into(),
            alvo: it.next().unwrap().into(),
            cabecalhos: cab,
            corpo,
            quando: std::time::Instant::now(),
        };
        // o registro independente: este processo, não o ARX
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(arquivo).unwrap();
        let linha = json!({"porta": c.porta, "metodo": c.metodo, "alvo": c.alvo, "cabecalhos": c.cabecalhos,
                           "corpo": String::from_utf8_lossy(&c.corpo)});
        writeln!(f, "{linha}").unwrap();
        self.log.lock().unwrap().push(c.clone());
        let m = self.modo.lock().unwrap().clone();
        let mut s = stream;
        if let Some(para) =
            m.redireciona.as_ref().filter(|_| m.redireciona_metodo.as_ref().is_none_or(|x| *x == c.metodo))
        {
            return responde(&mut s, 307, &format!("Location: {para}{}\r\n", c.alvo), "{}");
        }
        let caminho = c.alvo.split('?').next().unwrap().to_string();
        match (c.metodo.as_str(), caminho.as_str()) {
            ("GET", "/v1/statement") => {
                std::thread::sleep(std::time::Duration::from_millis(m.atraso_extrato));
                responde(&mut s, 200, "", "{\"id\":\"saldo 100\"}")
            }
            ("GET", "/v1/conserved") => responde(&mut s, 200, "", &format!("{{\"id\":{}}}", m.conservado)),
            ("POST", "/v1/payments") => {
                std::thread::sleep(std::time::Duration::from_millis(m.atraso_pagamento));
                let corpo: Json = serde_json::from_slice(&c.corpo).unwrap_or(Json::Null);
                if m.recusa_pagamento.as_deref().is_some_and(|t| corpo["to"] == t) {
                    responde(&mut s, 422, "", "{\"error\":\"recusado\"}")
                } else {
                    responde(&mut s, 200, "", "{\"id\":\"pay_1\"}")
                }
            }
            ("POST", "/v1/refunds") => responde(&mut s, 200, "", "{\"id\":\"re_1\"}"),
            ("POST", "/v1/schedules") => {
                responde(&mut s, m.agendamento, "", if m.agendamento == 200 { "{\"id\":\"sch_1\"}" } else { "{}" })
            }
            ("GET", "/v1/operations") => responde(&mut s, 200, "", "{\"status\":\"done\",\"value\":\"sch_1\"}"),
            ("POST", "/v1/chat/completions") => {
                let r = json!({
                    "id": "x", "model": "teste-modelo",
                    "choices": [{"index": 0, "finish_reason": "stop",
                                 "message": {"role": "assistant", "content": m.modelo_responde}}],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
                });
                responde(&mut s, 200, "", &r.to_string())
            }
            _ => responde(&mut s, 404, "", "{}"),
        }
    }

    fn capturas(&self) -> Vec<Captura> {
        self.log.lock().unwrap().clone()
    }
}

// ------------------------------------------------------------------------ o cenário

const CAIXA: &str = r#"module e72c.caixa

-- E7.2c: o programa de referência do monitor. Leitura, pagamento compensável por estorno numa
-- saga, agendamento irrevogável com consulta por chave. Nenhuma autoridade temporal.

tool statement(c: Cap[Bank.Read], account: Text[..16]) -> Text ^ Untrusted
  ! { Bank.Read } reversible latency 5.0

tool conserved(c: Cap[Bank.Read]) -> Bool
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
  conserved = "GET /v1/conserved -> id"
  pay       = "POST /v1/payments -> id"
  refund    = "POST /v1/refunds -> id"
  schedule  = "POST /v1/schedules -> id"
}

agent Caixa(bank: Cap[Bank.Read + Bank.Pay], keys: Cap[IdemKey.Mint])
  budget [tok <= 1000, usd <= 0.10, wall <= 600.0]
{
  on go(account: Text[..16] ^ Trusted) -> Text
     ! { Bank.Read, Bank.Pay, TimeoutUnknown, CompensationFailed } {
    let st = statement(bank, account)
    atomic recover conserved(bank) {
      pay(bank, "ACME", "1.00", keys.mint())
      pay(bank, "BETA", "3.00", keys.mint())
      "pago"
    } on failure(e) {
      return "estornado: " ++ e
    } on compensation_failed(cf) {
      return "humano: " ++ cf
    }
    commit schedule(bank, "BETA", "2.00", keys.mint())
    "feito"
  }

  handle timeout_unknown(p: own Pending[_]) -> Text {
    reconcile p fuel 2 else {
      transfer p
      "transferida"
    }
  }
}
"#;

const MODELO: &str = r#"module e72c.modelo

type R =
  | R { answer: Text[..20] }

model planner {
  id        = "teste-modelo"
  provider  = "openai"
  version   = "e72c"
  price_in  = 0.0
  price_out = 0.0
  ctx       = 4096
  max_out   = 100
  ttft      = 1.0
  per_tok   = 0.01
}

policy Qualquer(r: R) -> Bool =
  match r {
    R { answer } => true,
  }

agent Pergunta(c: Cap[Bank.Read])
  budget [tok <= 4000, usd <= 0.0, wall <= 600.0]
{
  on go(q: Text[..40] ^ Trusted) -> Text ! { Infer } {
    let d = infer planner -> R { task = "responda", q = q }
    let r = refine d by Qualquer retry 1 else {
      return "recusado"
    }
    match r {
      R { answer } => answer,
    }
  }
}
"#;

struct Cena {
    dir: PathBuf,
    bank: Provedor,
    outro: Provedor,
    modelo: Provedor,
    flow: PathBuf,
    k: Catalogo,
    pi: TabelaPi,
    revs: Vec<Vec<u8>>,
    seq: i64,
}

impl Cena {
    fn nova(tag: &str) -> Option<Cena> {
        let flow = flow()?;
        let dir = std::env::temp_dir().join(format!("athc-e72c-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("provedor.jsonl");
        let (bank, outro, modelo) =
            (Provedor::inicia(log.clone()), Provedor::inicia(log.clone()), Provedor::inicia(log));
        std::fs::write(dir.join("caixa.ath"), CAIXA).unwrap();
        std::fs::write(dir.join("modelo.ath"), MODELO).unwrap();
        std::fs::write(dir.join("t.json"), "{ \"inventories\": {} }").unwrap();
        std::fs::write(dir.join("K.json"), referencia("K.json")).unwrap();
        std::fs::write(dir.join("Pi.json"), referencia("Pi.json")).unwrap();
        let k = Catalogo::le(&referencia("K.json")).unwrap();
        let pi = TabelaPi::le(&referencia("Pi.json")).unwrap();
        let mut c = Cena { dir, bank, outro, modelo, flow, k, pi, revs: vec![], seq: 0 };
        c.manifesto(|_| {});
        c.revoga(&[], 0);
        Some(c)
    }

    fn p(&self, n: &str) -> PathBuf {
        self.dir.join(n)
    }

    fn origem(p: &Provedor) -> String {
        format!("http://127.0.0.1:{}", p.porta)
    }

    /// Emite o próximo manifesto (seq + 1), com `ajuste` sobre o documento, em `M.json`.
    fn manifesto(&mut self, ajuste: impl FnOnce(&mut Json)) -> String {
        self.seq += 1;
        let mut d = json!({
            "fmt": ROTULO_MANIFESTO_V2,
            "implantacao": "teste-e7-2c",
            "seq": self.seq,
            "emitido_em": agora() - 7200,
            "valido_ate": agora() + 3600,
            "k": self.k.hash,
            "pi": self.pi.hash,
            "execucao": {"perfil": "certificado", "revogacao_max": 3600, "ath_flow": sha256(&self.flow),
                         "redirecionamento": "nunca", "proxy": "nenhum"},
            "dominios": {"bank": Cena::origem(&self.bank), "modelo": Cena::origem(&self.modelo)},
            "ligacoes": {"bank_api": {"dominio": "bank", "credencial": "BANK_TOKEN"}},
            "modelos": {"openai:teste-modelo@e72c": {"dominio": "modelo", "operacao": "modelo.chat",
                                                    "modelo": "teste-modelo"}},
            "chave": canonico::hex(&publica()),
        });
        ajuste(&mut d);
        let rotulo = if d["fmt"] == ROTULO_MANIFESTO { ROTULO_MANIFESTO } else { ROTULO_MANIFESTO_V2 };
        let b = envelope(rotulo, &d);
        std::fs::write(self.p("M.json"), &b).unwrap();
        Manifesto::abre(&b, &publica(), &self.k, &self.pi, agora()).map(|m| m.hash).unwrap_or_default()
    }

    /// Acrescenta o próximo elo da revogação (fresco agora).
    fn revoga(&mut self, hashes: &[&str], seq_min: i64) {
        self.revoga_em(hashes, seq_min, agora() - 10, agora() + 600)
    }

    /// Acrescenta o próximo elo da revogação, emitido em `emitida` e válido até `proxima`.
    fn revoga_em(&mut self, hashes: &[&str], seq_min: i64, emitida: i64, proxima: i64) {
        let anterior = match self.revs.last() {
            None => ELO_ZERO.to_string(),
            Some(b) => Revogacao::abre(b, &publica()).unwrap().hash,
        };
        let d = json!({
            "fmt": ROTULO_REVOGACAO_V2,
            "implantacao": "teste-e7-2c",
            "n": self.revs.len() as i64 + 1,
            "anterior": anterior,
            "revoga": hashes,
            "seq_min": seq_min,
            "emitida_em": emitida,
            "proxima": proxima,
            "chave": canonico::hex(&publica()),
        });
        self.revs.push(envelope(ROTULO_REVOGACAO_V2, &d));
        let t: String = self.revs.iter().map(|b| format!("{}\n", String::from_utf8_lossy(b))).collect();
        // atômico: uma execução em curso nunca lê o arquivo pela metade
        std::fs::write(self.p("R.jsonl.tmp"), t).unwrap();
        std::fs::rename(self.p("R.jsonl.tmp"), self.p("R.jsonl")).unwrap();
    }

    fn cee(&self, c: &mut Command) {
        c.args(["--cee", "certificado", "--cee-k"]).arg(self.p("K.json"));
        c.arg("--cee-pi").arg(self.p("Pi.json")).arg("--cee-manifesto").arg(self.p("M.json"));
        c.args(["--cee-chave", &canonico::hex(&publica())]);
        c.arg("--cee-estado").arg(self.p("estado")).arg("--cee-revogacao").arg(self.p("R.jsonl"));
    }

    fn athc(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
        c.env("NO_COLOR", "1").env("ATH_FLOW", &self.flow);
        for v in
            ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "http_proxy", "https_proxy", "all_proxy", "no_proxy"]
        {
            c.env_remove(v);
        }
        c.env("BANK_URL", Cena::origem(&self.bank)).env("BANK_TOKEN", TOKEN).current_dir(&self.dir);
        c
    }

    fn provisiona(&self) -> Output {
        let mut c = self.athc();
        c.arg("cee-provisiona");
        self.cee(&mut c);
        c.output().unwrap()
    }

    fn run(&self, prog: &str, wal: &str) -> Command {
        let mut c = self.athc();
        c.arg("run").arg(self.p(prog)).arg("--trusted").arg(self.p("t.json"));
        c.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(self.p(wal));
        self.cee(&mut c);
        c
    }

    fn diario(&self, wal: &str) -> Vec<Json> {
        std::fs::read_to_string(self.p(&format!("{wal}.cee.jsonl")))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str::<Json>(l).unwrap()["reg"].clone())
            .collect()
    }

    fn todas(&self) -> Vec<Captura> {
        let mut v = self.bank.capturas();
        v.extend(self.outro.capturas());
        v.extend(self.modelo.capturas());
        v
    }
}

/// O registro canônico reconstruído **da captura** (não do ARX): origem pela porta, caminho e
/// consulta decodificados, cabeçalhos da lista fechada, corpo JSON ou formulário.
fn registro_da_captura(c: &Captura) -> Registro {
    let (caminho, consulta) = c.alvo.split_once('?').unwrap_or((&c.alvo, ""));
    let segs: Vec<String> =
        caminho.split('/').skip(1).filter(|s| !s.is_empty()).map(|s| arx::cee::decodifica(s).unwrap()).collect();
    let q: Vec<(String, String)> = consulta
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap();
            (arx::cee::decodifica(k).unwrap(), arx::cee::decodifica(v).unwrap())
        })
        .collect();
    let cab: Vec<(String, String)> =
        c.cabecalhos.iter().filter(|(k, _)| ath_cee::matcher::CABECALHOS.contains(&k.as_str())).cloned().collect();
    let tipo = c.cabecalhos.iter().find(|(k, _)| k == "content-type").map(|(_, v)| v.as_str());
    let corpo = match tipo {
        _ if c.corpo.is_empty() => Corpo::Vazio,
        Some(t) if t.starts_with("application/json") => {
            Corpo::Json(valor(&serde_json::from_slice::<Json>(&c.corpo).unwrap()))
        }
        _ => panic!("corpo sem tipo conhecido: {c:?}"),
    };
    let origem = ath_cee::manifesto::Origem::le(&format!("http://127.0.0.1:{}", c.porta)).unwrap();
    Registro::novo(origem, &c.metodo, segs, q, cab, corpo).unwrap()
}

/// **A matriz decisão × requisição observada.** Cada captura, na ordem de chegada, corresponde à
/// próxima tentativa do diário (mesmo resumo), e a tentativa tem uma autorização anterior com o
/// mesmo `n` e o mesmo resumo. Os bytes que chegaram são exatamente o fio do registro decidido.
/// Devolve as linhas da matriz.
fn matriz(capturas: &[Captura], diario: &[Json]) -> Vec<String> {
    let tentativas: Vec<&Json> = diario.iter().filter(|r| r["tipo"] == "tentativa").collect();
    assert_eq!(capturas.len(), tentativas.len(), "requisições observadas × tentativas no diário:\n{diario:#?}");
    let mut linhas = vec![];
    for (c, t) in capturas.iter().zip(tentativas) {
        let r = registro_da_captura(c);
        assert_eq!(Some(r.resumo().as_str()), t["resumo"].as_str(), "captura {c:?} × tentativa {t}");
        let fio = r.fio();
        assert_eq!(fio.corpo, c.corpo, "os bytes do corpo são os do registro decidido");
        assert!(fio.url.ends_with(&c.alvo), "{} × {}", fio.url, c.alvo);
        let n = t["n"].as_i64().unwrap();
        let pos_t = diario.iter().position(|x| std::ptr::eq(x, t)).unwrap();
        let a = diario
            .iter()
            .position(|x| x["tipo"] == "autorizada" && x["n"] == n)
            .unwrap_or_else(|| panic!("tentativa {n} sem autorização"));
        assert!(a < pos_t, "a autorização vem antes da tentativa");
        assert_eq!(diario[a]["resumo"], t["resumo"]);
        // só os cabeçalhos do registro, a credencial e o enquadramento: nada automático
        let extra: Vec<&String> = c
            .cabecalhos
            .iter()
            .map(|(k, _)| k)
            .filter(|k| !ath_cee::matcher::CABECALHOS.contains(&k.as_str()))
            .filter(|k| !["host", "content-length", "authorization"].contains(&k.as_str()))
            .collect();
        assert!(extra.is_empty(), "cabeçalhos que o monitor não decidiu: {extra:?} em {c:?}");
        let resp = diario.iter().find(|x| x["tipo"] == "resposta" && x["n"] == n);
        let ef = diario.iter().find(|x| x["tipo"] == "efeito" && x["n"] == n);
        linhas.push(format!(
            "| {n} | {} {} | {} | {} | `{}` | {} | {} |",
            c.metodo,
            c.alvo,
            diario[a]["operacao"].as_str().unwrap_or("—"),
            diario[a]["autoridade"]["papel"].as_str().unwrap_or("inferência"),
            &t["resumo"].as_str().unwrap()[..12],
            resp.map_or("—".into(), |r| r["status"].to_string()),
            ef.map_or("—".into(), |e| e["desfecho"].as_str().unwrap().to_string()),
        ));
    }
    linhas
}

fn grava_matriz(nome: &str, linhas: &[String]) {
    // a evidência da matriz vai para o diretório do teste e, se pedido, para bench/cee/e7-2c
    if let Some(d) = std::env::var_os("ATH_E72C_EVIDENCIA") {
        let d = PathBuf::from(d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(format!("{nome}.md")), linhas.join("\n") + "\n").unwrap();
    }
}

macro_rules! cena {
    ($tag:expr) => {
        match Cena::nova($tag) {
            Some(c) => c,
            None => {
                eprintln!("sem ath-flow: teste E7.2c não executado");
                return;
            }
        }
    };
}

// ------------------------------------------------------------------------ vivacidade e matriz

/// **Vivacidade e matriz.** A execução certificada termina, com cada requisição decidida antes de
/// sair; a captura confere com o diário byte a byte; o segredo não aparece em diário, journal ou
/// WAL; a credencial chega ao provedor.
#[test]
fn vivacidade_e_matriz_decisao_requisicao() {
    let c = cena!("vivacidade");
    let o = c.provisiona();
    assert!(o.status.success(), "{}", text(&o));
    let o = c.run("caixa.ath", "r.wal").output().unwrap();
    let out = text(&o);
    assert!(o.status.success() && resultado(&o).as_deref() == Some("feito"), "{out}");
    assert!(out.contains("CEE: execução certificada"), "{out}");
    let d = c.diario("r.wal");
    let tipos: Vec<&str> = d.iter().map(|r| r["tipo"].as_str().unwrap()).collect();
    assert_eq!(&tipos[..2], ["partida", "autoteste"], "{tipos:?}");
    let cap = c.bank.capturas();
    let rotas: Vec<String> =
        cap.iter().map(|x| format!("{} {}", x.metodo, x.alvo.split('?').next().unwrap())).collect();
    assert_eq!(
        rotas,
        ["GET /v1/statement", "POST /v1/payments", "POST /v1/payments", "POST /v1/schedules"],
        "{rotas:?}"
    );
    let linhas = matriz(&cap, &d);
    grava_matriz("vivacidade", &linhas);
    for x in &cap {
        assert!(
            x.cabecalhos.contains(&("authorization".into(), format!("Bearer {TOKEN}"))),
            "a credencial não chegou: {x:?}"
        );
    }
    for arq in ["r.wal", "r.wal.cee.jsonl"] {
        let t = std::fs::read_to_string(c.p(arq)).unwrap();
        assert!(!t.contains(TOKEN), "o segredo vazou em {arq}");
    }
    let wal = std::fs::read_to_string(c.p("r.wal")).unwrap();
    assert!(wal.contains("\"cee\""), "o WAL não registra a execução certificada");
    assert_eq!(c.outro.capturas().len() + c.modelo.capturas().len(), 0);
}

/// **Compensação e consulta administrativa.** O segundo pagamento da saga é recusado pelo
/// provedor e o primeiro é estornado (o estorno é autorizado no papel de compensação, pela
/// obrigação do pagamento); o agendamento sem desfecho
/// (500) é resolvido por consulta (papel de status), sem reenvio.
#[test]
fn compensacao_e_consulta_sao_decididas_como_administrativas() {
    let c = cena!("administrativas");
    assert!(c.provisiona().status.success());
    c.bank.modo.lock().unwrap().recusa_pagamento = Some("BETA".into());
    let o = c.run("caixa.ath", "r.wal").output().unwrap();
    assert!(resultado(&o).is_some_and(|r| r.starts_with("estornado")), "{}", text(&o));
    let d = c.diario("r.wal");
    let cap = c.bank.capturas();
    let rotas: Vec<String> =
        cap.iter().map(|x| format!("{} {}", x.metodo, x.alvo.split('?').next().unwrap())).collect();
    assert_eq!(rotas.iter().filter(|r| *r == "POST /v1/refunds").count(), 1, "{rotas:?}");
    assert!(!rotas.contains(&"POST /v1/schedules".to_string()), "{rotas:?}");
    let linhas = matriz(&cap, &d);
    let estorno = d.iter().find(|r| r["tipo"] == "autorizada" && r["operacao"] == "bank.refund.create").unwrap();
    assert_eq!(estorno["autoridade"]["classe"], "administrativa", "{estorno}");
    assert!(estorno["autoridade"]["papel"].as_str().unwrap().contains("pay"), "{estorno}");
    // na derivação legada de chaves, o estorno vai pela chave da operação, sem
    // `Aletheia-Compensates` (o cabeçalho é da derivação HMAC); o papel está no diário

    // a consulta
    let c2 = cena!("consulta");
    assert!(c2.provisiona().status.success());
    c2.bank.modo.lock().unwrap().agendamento = 500;
    let o = c2.run("caixa.ath", "r.wal").output().unwrap();
    assert_eq!(resultado(&o).as_deref(), Some("feito"), "{}", text(&o));
    let cap = c2.bank.capturas();
    let rotas: Vec<String> =
        cap.iter().map(|x| format!("{} {}", x.metodo, x.alvo.split('?').next().unwrap())).collect();
    assert_eq!(rotas.iter().filter(|r| *r == "POST /v1/schedules").count(), 1, "nenhum reenvio: {rotas:?}");
    assert!(rotas.contains(&"GET /v1/operations".to_string()), "{rotas:?}");
    let d = c2.diario("r.wal");
    let mut l2 = matriz(&cap, &d);
    let st = d.iter().find(|r| r["tipo"] == "autorizada" && r["operacao"] == "bank.operations.read").unwrap();
    assert_eq!(st["autoridade"]["classe"], "administrativa");
    let mut todas = linhas;
    todas.append(&mut l2);
    grava_matriz("administrativas", &todas);
}

// ------------------------------------------------------------------------ partida

/// **Destino e prefixo trocados.** `BANK_URL` apontando para outro servidor, ou com um caminho a
/// mais, é recusado na partida: nada sai, nem para o servidor certo nem para o outro.
#[test]
fn destino_e_prefixo_trocados_sao_recusados_na_partida() {
    let c = cena!("destino");
    assert!(c.provisiona().status.success());
    for url in
        [Cena::origem(&c.outro), format!("{}/v2", Cena::origem(&c.bank)), format!("http://localhost:{}", c.bank.porta)]
    {
        let o = c.run("caixa.ath", "r.wal").env("BANK_URL", &url).output().unwrap();
        recusada(&format!("BANK_URL={url}"), &o, "obrigação de partida");
    }
    assert_eq!(c.todas().len(), 0);
}

/// **Partidas não certificadas.** Cada uma é recusada antes de qualquer emissão.
#[test]
fn partidas_nao_certificadas_sao_recusadas() {
    let mut c = cena!("partidas");
    // sem estado provisionado: estado perdido, nunca primeiro uso
    let o = c.run("caixa.ath", "r.wal").output().unwrap();
    recusada("sem estado", &o, "perda de estado");
    assert!(c.provisiona().status.success());
    // provisionar de novo
    recusada("provisionar de novo", &c.provisiona(), "estado existente");
    // --host (canal fora do monitor)
    let o = c.run("caixa.ath", "h.wal").args(["--host", "tcp://127.0.0.1:9"]).output().unwrap();
    recusada("--host", &o, "--host");
    // certificado+sc
    let mut cmd = c.athc();
    cmd.arg("run").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json")).args(["--arg", "\"T\""]);
    cmd.args(["--cee", "certificado+sc"]);
    recusada("certificado+sc", &cmd.output().unwrap(), "E7.2d");
    // uma opção --cee-* sem --cee
    let mut cmd = c.athc();
    cmd.arg("run").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json")).args(["--arg", "\"T\""]);
    cmd.arg("--cee-estado").arg(c.p("estado"));
    recusada("--cee-estado sem --cee", &cmd.output().unwrap(), "sem `--cee certificado`");
    // ATH_FLOW diferente do fixado no manifesto
    let falso = c.p("ath-flow-falso");
    std::fs::write(&falso, "#!/bin/sh\nexit 1\n").unwrap();
    let o = c.run("caixa.ath", "f.wal").env("ATH_FLOW", &falso).output().unwrap();
    recusada("ATH_FLOW trocado", &o, "não é o fixado no manifesto");
    // programa com MCP (canal fora do monitor)
    let mcp = CAIXA.replace(
        "bind bank_api {",
        "tool fetch(c: Cap[Bank.Read], u: Text[..60]) -> Text ^ Untrusted\n  ! { Bank.Read } reversible latency 5.0\n\nbind srv {\n  mcp = env(\"MCP_SERVER\")\n  fetch = \"fetch(url: u) -> text\"\n}\n\nbind bank_api {",
    );
    std::fs::write(c.p("mcp.ath"), mcp).unwrap();
    recusada("MCP", &c.run("mcp.ath", "m.wal").output().unwrap(), "MCP");
    // K/v1 (sem descritor fechado), com um manifesto v2 sobre ele
    let k1 = std::fs::read(root().join("cee/referencia/K.json")).unwrap();
    let pi1 = std::fs::read(root().join("cee/referencia/Pi.json")).unwrap();
    std::fs::write(c.p("K.json"), &k1).unwrap();
    std::fs::write(c.p("Pi.json"), &pi1).unwrap();
    let (k2, pi2) = (c.k.clone(), c.pi.clone());
    c.k = Catalogo::le(&k1).unwrap();
    c.pi = TabelaPi::le(&pi1).unwrap();
    c.manifesto(|d| d["modelos"] = json!({}));
    recusada("K/v1", &c.run("caixa.ath", "k.wal").output().unwrap(), "descritor");
    std::fs::write(c.p("K.json"), referencia("K.json")).unwrap();
    std::fs::write(c.p("Pi.json"), referencia("Pi.json")).unwrap();
    (c.k, c.pi) = (k2, pi2);
    // manifesto v1
    let k = c.k.hash.clone();
    let pi = c.pi.hash.clone();
    let bank = Cena::origem(&c.bank);
    c.manifesto(|d| {
        *d = json!({
            "fmt": ROTULO_MANIFESTO, "implantacao": "teste-e7-2c", "seq": d["seq"], "emitido_em": d["emitido_em"],
            "valido_ate": d["valido_ate"], "k": k, "pi": pi, "execucao": "certificado",
            "dominios": {"bank": bank}, "ligacoes": {"bank_api": {"dominio": "bank", "credencial": "BANK_TOKEN"}},
            "modelos": {}, "chave": d["chave"],
        })
    });
    recusada("manifesto v1", &c.run("caixa.ath", "v1.wal").output().unwrap(), "não é v2");
    assert_eq!(c.todas().len(), 0, "nenhuma partida recusada emitiu");
}

// ------------------------------------------------------------------------ em execução

/// **Revogação durante a execução.** O operador revoga o manifesto enquanto a execução está
/// parada no meio (entre a leitura e o pagamento): a próxima decisão relê a revogação e o monitor
/// para; o pagamento não sai.
#[test]
fn revogacao_durante_a_execucao_para_o_monitor() {
    let mut c = cena!("revogacao");
    assert!(c.provisiona().status.success());
    let hash = Manifesto::abre(&std::fs::read(c.p("M.json")).unwrap(), &publica(), &c.k, &c.pi, agora()).unwrap().hash;
    // o processo morre logo depois da leitura (ponto de queda do WAL), a revogação chega, a retomada
    // encontra o manifesto revogado
    let o = c.run("caixa.ath", "r.wal").args(["--kill-at", "sent:1"]).output().unwrap();
    assert!(!o.status.success(), "{}", text(&o));
    let antes = c.bank.capturas().len();
    c.revoga(&[&hash], 0);
    let mut cmd = c.athc();
    cmd.arg("resume").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
    cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("r.wal"));
    c.cee(&mut cmd);
    recusada("retomada com o manifesto revogado", &cmd.output().unwrap(), "revogado");
    assert_eq!(c.bank.capturas().len(), antes, "nada saiu depois da revogação");
}

/// **Revogação no meio de uma execução longa.** O provedor segura a resposta do extrato por 2 s;
/// assim que a leitura chega, o operador grava a revogação; a decisão seguinte (o pagamento)
/// relê a cadeia, o monitor para e o pagamento não sai.
#[test]
fn revogacao_relida_a_cada_decisao() {
    let mut c = cena!("revogacao-viva");
    assert!(c.provisiona().status.success());
    let hash = Manifesto::abre(&std::fs::read(c.p("M.json")).unwrap(), &publica(), &c.k, &c.pi, agora()).unwrap().hash;
    c.bank.modo.lock().unwrap().atraso_extrato = 2000;
    let filho = c.run("caixa.ath", "r.wal").stdout(std::process::Stdio::piped()).spawn().unwrap();
    let t0 = std::time::Instant::now();
    while c.bank.capturas().is_empty() && t0.elapsed().as_secs() < 30 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(t0.elapsed().as_secs() < 30, "a leitura não chegou ao provedor");
    c.revoga(&[&hash], 0);
    let o = filho.wait_with_output().unwrap();
    let rotas: Vec<String> = c.bank.capturas().iter().map(|x| x.alvo.clone()).collect();
    assert_eq!(rotas, ["/v1/statement?account=TESOURARIA"], "{}", text(&o));
    let d = c.diario("r.wal");
    let p = d.iter().position(|r| r["tipo"] == "parada").unwrap_or_else(|| panic!("o monitor não parou: {d:#?}"));
    eprintln!("· revogação em execução: {}", d[p]["motivo"]);
    assert!(d[p]["motivo"].as_str().unwrap().contains("revogado"), "{}", d[p]);
    assert!(!d[p..].iter().any(|r| r["tipo"] == "autorizada"), "decisão depois da parada");
    // o programa trata a falha (a saga não recupera: nada saiu); nunca chega a "feito"
    assert_ne!(resultado(&o).as_deref(), Some("feito"), "{}", text(&o));
}

/// **Retomada sob autoridade reduzida.** A execução cai com o agendamento pendente; o operador
/// substitui o manifesto por um com Π reduzida (sem agendamento) e revoga o anterior; a retomada
/// mantém a obrigação (consulta ou transferência), mas nenhuma emissão nova de agendamento sai.
#[test]
fn retomada_sob_autoridade_reduzida_mantem_obrigacoes_sem_emissao_nova() {
    let mut c = cena!("reduzida");
    assert!(c.provisiona().status.success());
    let h1 = Manifesto::abre(&std::fs::read(c.p("M.json")).unwrap(), &publica(), &c.k, &c.pi, agora()).unwrap().hash;
    c.bank.modo.lock().unwrap().agendamento = 500;
    // cai depois do envio do agendamento (sem desfecho)
    let o = c.run("caixa.ath", "r.wal").args(["--kill-at", "sent:3"]).output().unwrap();
    assert!(!o.status.success(), "{}", text(&o));
    let n_ag = |c: &Cena| c.bank.capturas().iter().filter(|x| x.alvo.starts_with("/v1/schedules")).count();
    let antes = n_ag(&c);
    // Π reduzida
    std::fs::write(c.p("Pi.json"), referencia("Pi-reduzida.json")).unwrap();
    c.pi = TabelaPi::le(&referencia("Pi-reduzida.json")).unwrap();
    c.manifesto(|_| {});
    c.revoga(&[&h1], 2);
    let mut cmd = c.athc();
    cmd.arg("resume").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
    cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("r.wal"));
    c.cee(&mut cmd);
    // a CEE-S do programa sob a Π reduzida não certifica: nada é executado, a obrigação continua no WAL
    recusada("retomada sob Π reduzida", &cmd.output().unwrap(), "CEE-S");
    assert_eq!(n_ag(&c), antes, "nenhum agendamento novo");
    let wal = std::fs::read_to_string(c.p("r.wal")).unwrap();
    assert!(wal.contains("schedule"), "a obrigação continua no WAL");
}

/// **Sem rebaixamento.** Uma execução iniciada certificada não é retomada nem recuperada sem
/// `--cee`.
#[test]
fn sem_rebaixamento_na_retomada() {
    let c = cena!("rb");
    assert!(c.provisiona().status.success());
    let o = c.run("caixa.ath", "r.wal").args(["--kill-at", "sent:2"]).output().unwrap();
    assert!(!o.status.success());
    let antes = c.bank.capturas().len();
    let mut cmd = c.athc();
    cmd.arg("resume").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
    cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("r.wal"));
    recusada("resume sem --cee", &cmd.output().unwrap(), "rebaixamento");
    let mut cmd = c.athc();
    cmd.arg("recover").arg(c.p("caixa.ath")).arg("--wal").arg(c.p("r.wal")).args(["--timeout", "3"]);
    recusada("recover sem --cee", &cmd.output().unwrap(), "rebaixamento");
    assert_eq!(c.bank.capturas().len(), antes);
    // a recuperação e a retomada certificadas recusam os canais fora do monitor (revisão
    // independente, achado 2): a âncora e o relógio abririam TCP sem decisão nem diário
    let ancora = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let alvo = format!("tcp://{}", ancora.local_addr().unwrap());
    ancora.set_nonblocking(true).unwrap();
    for (sub, op) in [("recover", "--anchor"), ("recover", "--clock"), ("resume", "--anchor")] {
        let mut cmd = c.athc();
        cmd.arg(sub).arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
        cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("r.wal"));
        cmd.args([op, alvo.as_str()]);
        c.cee(&mut cmd);
        recusada(&format!("{sub} {op}"), &cmd.output().unwrap(), "canal fora do monitor");
    }
    assert!(ancora.accept().is_err(), "a âncora foi contatada");
    // sem obrigação em aberto (a queda depois do primeiro pagamento fechado): a fase 1 da retomada
    // recusa do mesmo jeito, antes de olhar as obrigações
    let o = c.run("caixa.ath", "s.wal").args(["--kill-at", "closed:1"]).output().unwrap();
    assert!(!o.status.success(), "{}", text(&o));
    let antes = c.bank.capturas().len();
    let mut cmd = c.athc();
    cmd.arg("resume").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
    cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("s.wal"));
    recusada("resume sem --cee, sem obrigação aberta", &cmd.output().unwrap(), "sem rebaixamento");
    assert_eq!(c.bank.capturas().len(), antes);
}

/// **Sem redirecionamento.** O provedor responde 307 para outro servidor: o redirecionamento não
/// é seguido (o outro servidor não recebe nada) e a resposta vira falha ou desconhecido.
#[test]
fn redirecionamento_nao_e_seguido() {
    let c = cena!("redireciona");
    assert!(c.provisiona().status.success());
    c.bank.modo.lock().unwrap().redireciona = Some(Cena::origem(&c.outro));
    let o = c.run("caixa.ath", "r.wal").output().unwrap();
    let t = text(&o);
    assert!(resultado(&o).is_none(), "{t}");
    eprintln!(
        "· redirecionamento: {}",
        t.lines().find(|l| l.contains("307") || l.contains("statement")).unwrap_or_default().trim()
    );
    assert_eq!(c.outro.capturas().len(), 0, "o redirecionamento foi seguido");
    assert!(!c.bank.capturas().is_empty());
}

/// **3xx numa operação que altera não é "não aplicado".** O pagamento recebe 307: o efeito pode ter
/// acontecido do outro lado, então o resultado é desconhecido (consulta ou transferência), nunca
/// falha nula, e o redirecionamento não é seguido.
#[test]
fn redirecionamento_numa_alteracao_e_resultado_desconhecido() {
    let c = cena!("redireciona-post");
    assert!(c.provisiona().status.success());
    {
        let mut m = c.bank.modo.lock().unwrap();
        m.redireciona = Some(Cena::origem(&c.outro));
        m.redireciona_metodo = Some("POST".into());
    }
    let o = c.run("caixa.ath", "r.wal").output().unwrap();
    let t = text(&o);
    assert_eq!(c.outro.capturas().len(), 0, "o redirecionamento foi seguido");
    assert!(t.contains("TimeoutUnknown"), "{t}");
    let d = c.diario("r.wal");
    let ef = d.iter().find(|r| r["tipo"] == "efeito" && r["n"] == 2).unwrap_or_else(|| panic!("{d:#?}"));
    assert_eq!(ef["desfecho"], "desconhecido", "{ef}");
}

/// **Sem proxy do ambiente.** `HTTP_PROXY` e `HTTPS_PROXY` apontando para o "outro" servidor são
/// ignorados pelo agente governado.
#[test]
fn proxy_do_ambiente_e_ignorado() {
    let c = cena!("proxy");
    assert!(c.provisiona().status.success());
    let px = Cena::origem(&c.outro);
    let o = c
        .run("caixa.ath", "r.wal")
        .env("HTTP_PROXY", &px)
        .env("http_proxy", &px)
        .env("ALL_PROXY", &px)
        .output()
        .unwrap();
    assert_eq!(resultado(&o).as_deref(), Some("feito"), "{}", text(&o));
    assert_eq!(c.outro.capturas().len(), 0, "o proxy do ambiente foi usado");
}

// ------------------------------------------------------------------------ inferência

fn run_modelo(c: &Cena, wal: &str) -> Command {
    let mut cmd = c.athc();
    cmd.arg("run").arg(c.p("modelo.ath")).arg("--trusted").arg(c.p("t.json"));
    cmd.args(["--timeout", "3", "--arg", "\"oi\""]).arg("--wal").arg(c.p(wal));
    cmd.args(["--provider", "openai"]).env("OPENAI_BASE_URL", format!("{}/v1", Cena::origem(&c.modelo)));
    cmd.env("OPENAI_API_KEY", CHAVE_API).env("ALETHEIA_MODEL", "teste-modelo").env_remove("ALETHEIA_EXTRA_BODY");
    c.cee(&mut cmd);
    cmd
}

/// **O canal de inferência.** Decidido por operação, caminho, modelo e campos: o modelo do
/// manifesto passa (e a matriz confere); outro modelo na mesma origem, campos extras
/// (`ALETHEIA_EXTRA_BODY`) e outra origem são recusados sem sair.
#[test]
fn inferencia_decidida_por_operacao_modelo_e_campos() {
    let c = cena!("inferencia");
    assert!(c.provisiona().status.success());
    let o = run_modelo(&c, "a.wal").output().unwrap();
    assert!(o.status.success() && resultado(&o).as_deref() == Some("ok"), "{}", text(&o));
    let cap = c.modelo.capturas();
    assert_eq!(cap.len(), 1);
    assert!(cap[0].cabecalhos.contains(&("authorization".into(), format!("Bearer {CHAVE_API}"))));
    let linhas = matriz(&cap, &c.diario("a.wal"));
    grava_matriz("inferencia", &linhas);
    assert!(!std::fs::read_to_string(c.p("a.wal.cee.jsonl")).unwrap().contains(CHAVE_API));

    let casos: [(&str, &[(&str, &str)]); 3] = [
        ("outro modelo", &[("ALETHEIA_MODEL", "modelo-caro")]),
        ("campos extras", &[("ALETHEIA_EXTRA_BODY", "{\"tools\":[]}")]),
        ("outra origem", &[("OPENAI_BASE_URL", "http://127.0.0.1:9/v1")]),
    ];
    for (i, (nome, env)) in casos.iter().enumerate() {
        let mut cmd = run_modelo(&c, &format!("x{i}.wal"));
        for (k, v) in env.iter() {
            cmd.env(k, v);
        }
        let o = cmd.output().unwrap();
        assert_ne!(resultado(&o).as_deref(), Some("ok"), "{nome}: {}", text(&o));
        assert_eq!(c.modelo.capturas().len(), 1, "{nome}: saiu requisição de inferência");
        let d = c.diario(&format!("x{i}.wal"));
        let r = d.iter().find(|r| r["tipo"] == "recusada").unwrap_or_else(|| panic!("{nome}: {d:#?}"));
        eprintln!("· inferência, {nome}: {}", r["motivo"]);
        assert!(!d.iter().any(|r| r["tipo"] == "tentativa"), "{nome}");
    }
}

/// **O monitor presente.** Sem `--cee`, nada disso vale (o caminho convencional continua o mesmo:
/// sem diário); com `--cee`, toda emissão tem diário. O teste confere que a ausência do monitor é
/// visível: nenhuma execução sem `--cee` produz o cabeçalho `cee` no WAL.
#[test]
fn sem_monitor_nao_ha_alegacao() {
    let c = cena!("sem-monitor");
    let mut cmd = c.athc();
    cmd.arg("run").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
    cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("r.wal"));
    let o = cmd.output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    assert!(!text(&o).contains("CEE: execução certificada"));
    assert!(!std::fs::read_to_string(c.p("r.wal")).unwrap().contains("\"cee\""));
    assert!(!c.p("r.wal.cee.jsonl").exists());
}

/// **Campo fora do descritor, em execução.** O agendamento do programa manda um campo (`memo`)
/// que a operação do catálogo não declara: a CEE-S estática admite a rota (efeito e operação),
/// mas o monitor recusa a requisição concreta pelo descritor fechado, e nada sai.
#[test]
fn campo_fora_do_descritor_e_recusado_em_execucao() {
    let c = cena!("descritor");
    assert!(c.provisiona().status.success());
    let src = CAIXA
        .replace(
            "tool schedule(c: Cap[Bank.Pay], to: Text[..16] ^ Endorsed, amount: Text[..16] ^ Endorsed, k: own IdemKey)",
            "tool schedule(c: Cap[Bank.Pay], to: Text[..16] ^ Endorsed, amount: Text[..16] ^ Endorsed, memo: Text[..16] ^ Endorsed, k: own IdemKey)",
        )
        .replace("schedule(bank, \"BETA\", \"2.00\", keys.mint())", "schedule(bank, \"BETA\", \"2.00\", \"extra\", keys.mint())");
    std::fs::write(c.p("memo.ath"), src).unwrap();
    let o = c.run("memo.ath", "r.wal").output().unwrap();
    assert_ne!(resultado(&o).as_deref(), Some("feito"), "{}", text(&o));
    let rotas: Vec<String> = c.bank.capturas().iter().map(|x| x.alvo.clone()).collect();
    assert!(!rotas.iter().any(|r| r.starts_with("/v1/schedules")), "{rotas:?}");
    let d = c.diario("r.wal");
    let r = d.iter().find(|r| r["tipo"] == "recusada").unwrap_or_else(|| panic!("{d:#?}\n{}", text(&o)));
    eprintln!("· campo fora do descritor: {}", r["motivo"]);
    assert!(r["motivo"].as_str().unwrap().contains("memo"), "{r}");
    let _ = matriz(&c.bank.capturas(), &d);
}

/// **Partidas concorrentes sobre o mesmo estado.** Quatro execuções certificadas ao mesmo tempo,
/// sobre o mesmo domínio de persistência: todas partem (a admissão é ler-decidir-gravar sob
/// trava), o estado fica legível e cada uma tem o seu diário conferido contra a captura.
#[test]
fn partidas_concorrentes_sobre_o_mesmo_estado() {
    let c = cena!("concorrentes");
    assert!(c.provisiona().status.success());
    let filhos: Vec<_> = (0..4).map(|i| c.run("caixa.ath", &format!("r{i}.wal")).output()).collect();
    for (i, o) in filhos.into_iter().enumerate() {
        let o = o.unwrap();
        assert_eq!(resultado(&o).as_deref(), Some("feito"), "{i}: {}", text(&o));
    }
    // (as execuções acima são sequenciais pela API de `Command::output`; abaixo, simultâneas)
    let filhos: Vec<_> = (4..8)
        .map(|i| c.run("caixa.ath", &format!("r{i}.wal")).stdout(std::process::Stdio::piped()).spawn().unwrap())
        .collect();
    for (i, f) in filhos.into_iter().enumerate() {
        let o = f.wait_with_output().unwrap();
        assert_eq!(resultado(&o).as_deref(), Some("feito"), "{i}: {}", text(&o));
    }
    let tentativas: usize =
        (0..8).map(|i| c.diario(&format!("r{i}.wal")).iter().filter(|r| r["tipo"] == "tentativa").count()).sum();
    assert_eq!(tentativas, c.bank.capturas().len(), "toda requisição que chegou tem a sua tentativa");
}

/// O deslocador do relógio de parede (`tests/clockshim.c`), compilado uma vez.
fn clock_shim() -> PathBuf {
    let so = std::env::temp_dir().join(format!("ath-clockshim-e72c-{}.so", std::process::id()));
    if !so.exists() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/clockshim.c");
        let st = Command::new("cc").args(["-shared", "-fPIC", "-o"]).arg(&so).arg(src).arg("-ldl").status().unwrap();
        assert!(st.success(), "cc não compilou o deslocador de relógio");
    }
    so
}

/// **Frescor e relógio.** Uma revogação que já passou de `proxima` não está fresca: a partida é
/// recusada. Um relógio que recua abaixo do último instante persistido também.
#[test]
fn revogacao_vencida_e_relogio_que_recua_sao_recusados() {
    let mut c = cena!("frescor");
    assert!(c.provisiona().status.success());
    let o = c.run("caixa.ath", "a.wal").output().unwrap();
    assert_eq!(resultado(&o).as_deref(), Some("feito"), "{}", text(&o));
    // o relógio recua 10 minutos
    let o = c
        .run("caixa.ath", "b.wal")
        .env("LD_PRELOAD", clock_shim())
        .env("ATH_FAKE_CLOCK_OFFSET", "-600")
        .output()
        .unwrap();
    recusada("relógio que recua", &o, "relógio recuou");
    // o elo seguinte da revogação, já vencido (proxima no passado)
    c.revoga_em(&[], 0, agora() - 100, agora() - 50);
    let antes = c.bank.capturas().len();
    recusada("revogação vencida", &c.run("caixa.ath", "c.wal").output().unwrap(), "não está fresca");
    assert_eq!(c.bank.capturas().len(), antes);
}

/// **Revogação persistida e lista anterior reapresentada.** A execução cai; o operador revoga o
/// manifesto; a retomada é recusada e o elo fica no estado. Depois, o arquivo de revogação volta a
/// ter só o elo 1 (ainda fresco): a retomada continua recusada e nada sai. Antes da correção, a
/// recusa não persistia o elo, e a lista anterior fazia a retomada valer de novo.
#[test]
fn lista_de_revogacao_anterior_apos_reinicio_e_recusada() {
    let mut c = cena!("lista-anterior");
    assert!(c.provisiona().status.success());
    let hash = Manifesto::abre(&std::fs::read(c.p("M.json")).unwrap(), &publica(), &c.k, &c.pi, agora()).unwrap().hash;
    let o = c.run("caixa.ath", "r.wal").args(["--kill-at", "sent:1"]).output().unwrap();
    assert!(!o.status.success(), "{}", text(&o));
    let antes = c.bank.capturas().len();
    let r1 = std::fs::read(c.p("R.jsonl")).unwrap();
    c.revoga(&[&hash], 0);
    let resume = |c: &Cena| {
        let mut cmd = c.athc();
        cmd.arg("resume").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
        cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("r.wal"));
        c.cee(&mut cmd);
        cmd.output().unwrap()
    };
    recusada("retomada com o manifesto revogado", &resume(&c), "revogado");
    std::fs::write(c.p("R.jsonl"), &r1).unwrap();
    recusada("retomada com a lista anterior", &resume(&c), "último elo aceito");
    assert_eq!(c.bank.capturas().len(), antes, "nada saiu");
}

/// **WAL de outra implantação (C04).** A retomada com um manifesto de outra implantação
/// (provisionada à parte) é recusada antes de o estado mudar.
#[test]
fn wal_de_outra_implantacao_e_recusado() {
    let mut c = cena!("outra-implantacao");
    assert!(c.provisiona().status.success());
    let o = c.run("caixa.ath", "r.wal").args(["--kill-at", "sent:1"]).output().unwrap();
    assert!(!o.status.success(), "{}", text(&o));
    let antes = c.bank.capturas().len();
    c.manifesto(|d| d["implantacao"] = json!("outra-implantacao"));
    // a revogação do outro domínio de persistência
    c.revs.clear();
    c.revoga(&[], 0);
    let rv: Json = serde_json::from_slice(&c.revs[0]).unwrap();
    let mut doc = rv["documento"].clone();
    doc["implantacao"] = json!("outra-implantacao");
    c.revs[0] = envelope(ROTULO_REVOGACAO_V2, &doc);
    std::fs::write(c.p("R.jsonl"), format!("{}\n", String::from_utf8_lossy(&c.revs[0]))).unwrap();
    assert!(c.provisiona().status.success(), "provisionamento da outra implantação");
    let mut cmd = c.athc();
    cmd.arg("resume").arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
    cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("r.wal"));
    c.cee(&mut cmd);
    recusada("WAL de outra implantação", &cmd.output().unwrap(), "outro perfil ou implantação");
    assert_eq!(c.bank.capturas().len(), antes);
}

/// **Concorrência entre a atualização da autoridade e a emissão.** O provedor segura cada
/// pagamento por 300 ms; a revogação é gravada em instantes diferentes da execução. Em todo caso:
/// no máximo uma requisição (a que já passou do ponto da emissão, em trânsito) chega depois da
/// gravação, e nenhuma tentativa é registrada depois da parada. Com a revogação gravada a 0 e a
/// 150 ms, a execução (dois pagamentos de 300 ms depois do extrato) ainda está em curso: ela para,
/// e o motivo da parada é a revogação.
#[test]
fn concorrencia_entre_revogacao_e_emissao() {
    for (i, atraso) in [0u64, 150, 450].into_iter().enumerate() {
        let mut c = cena!(&format!("concorrencia-rev-{i}"));
        assert!(c.provisiona().status.success());
        let hash =
            Manifesto::abre(&std::fs::read(c.p("M.json")).unwrap(), &publica(), &c.k, &c.pi, agora()).unwrap().hash;
        c.bank.modo.lock().unwrap().atraso_pagamento = 300;
        let filho = c.run("caixa.ath", "r.wal").stdout(std::process::Stdio::piped()).spawn().unwrap();
        let t0 = std::time::Instant::now();
        while c.bank.capturas().is_empty() && t0.elapsed().as_secs() < 30 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        std::thread::sleep(std::time::Duration::from_millis(atraso));
        c.revoga(&[&hash], 0);
        let gravada = std::time::Instant::now();
        let o = filho.wait_with_output().unwrap();
        let cap = c.bank.capturas();
        let depois = cap.iter().filter(|x| x.quando > gravada).count();
        let d = c.diario("r.wal");
        eprintln!(
            "· revogação +{atraso} ms: {} requisições, {depois} depois da gravação, resultado {:?}",
            cap.len(),
            resultado(&o)
        );
        assert!(depois <= 1, "mais de uma requisição depois da revogação: {cap:?}");
        let parada = d.iter().position(|r| r["tipo"] == "parada");
        if let Some(p) = parada {
            assert!(!d[p..].iter().any(|r| r["tipo"] == "tentativa" || r["tipo"] == "autorizada"), "{d:#?}");
            assert!(d[p].to_string().contains("revog"), "a parada é pela revogação: {}", d[p]);
        }
        if atraso <= 150 {
            assert!(parada.is_some() && cap.len() < 4, "a revogação chegou com a execução em curso: {d:#?}");
        }
        if cap.len() < 4 {
            assert_ne!(resultado(&o).as_deref(), Some("feito"), "{}", text(&o));
        }
        let _ = matriz(&cap, &d);
    }
}

/// **CTO-01, recusas anteriores a `admite_partida`.** A execução cai; o operador revoga o manifesto
/// (por hash e, noutra cena, por `seq_min`); a retomada e a recuperação são tentadas com o relógio
/// adiantado além da validade do manifesto (recusadas na abertura do manifesto, antes de
/// `admite_partida`) e com o relógio antes da emissão dele; noutra cena, a chamada recusada é um
/// novo `cee-provisiona` sobre o domínio existente. Depois, com o relógio normal e a lista
/// anterior (ainda fresca), a retomada e a recuperação continuam recusadas e nada sai.
#[test]
fn cadeia_avanca_mesmo_com_recusa_anterior_a_partida() {
    for (i, (por_seq, sub, desvio)) in [
        (false, "resume", "+4000"),
        (true, "recover", "+4000"),
        (false, "recover", "-8000"),
        (true, "resume", "-8000"),
        (false, "cee-provisiona", "0"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut c = cena!(&format!("cto01-e2e-{i}"));
        assert!(c.provisiona().status.success());
        let hash =
            Manifesto::abre(&std::fs::read(c.p("M.json")).unwrap(), &publica(), &c.k, &c.pi, agora()).unwrap().hash;
        let o = c.run("caixa.ath", "r.wal").args(["--kill-at", "sent:1"]).output().unwrap();
        assert!(!o.status.success(), "{}", text(&o));
        let antes = c.bank.capturas().len();
        let r1 = std::fs::read(c.p("R.jsonl")).unwrap();
        if por_seq {
            c.revoga(&[], 99);
        } else {
            c.revoga(&[&hash], 0);
        }
        let cmd = |c: &Cena, sub: &str| {
            let mut cmd = c.athc();
            cmd.arg(sub).arg(c.p("caixa.ath")).arg("--trusted").arg(c.p("t.json"));
            cmd.args(["--timeout", "3", "--arg", "\"TESOURARIA\""]).arg("--wal").arg(c.p("r.wal"));
            c.cee(&mut cmd);
            cmd
        };
        let o = if sub == "cee-provisiona" {
            c.provisiona()
        } else {
            cmd(&c, sub).env("LD_PRELOAD", clock_shim()).env("ATH_FAKE_CLOCK_OFFSET", desvio).output().unwrap()
        };
        recusada(
            &format!("{sub} com o relógio {desvio}"),
            &o,
            if sub == "cee-provisiona" { "provisionamento" } else { "nada" },
        );
        std::fs::write(c.p("R.jsonl.tmp"), &r1).unwrap();
        std::fs::rename(c.p("R.jsonl.tmp"), c.p("R.jsonl")).unwrap();
        for s in ["resume", "recover"] {
            recusada(&format!("{s} com a lista anterior"), &cmd(&c, s).output().unwrap(), "último elo aceito");
        }
        assert_eq!(c.bank.capturas().len(), antes, "nada saiu");
    }
}

//! **Ciclo 2, endurecimento das chaves da E2** (`arx::keyid`, `docs/CICLO-2.md` seção 26).
//!
//! Com `--key-ids hmac`, a identidade de uma chave de idempotência no provedor deixa de ser
//! `execução:kN` e passa a ser `HMAC-SHA-256(segredo da execução, …)`: opaca, estável nos
//! reenvios e na retomada, e com a compensação separada da operação. O padrão continua o legado.
//!
//! O que cada teste observa vem de fora do interpretador: o banco do provedor (`ath-world`), lido
//! por outra conexão, o WAL no disco e a saída dos processos `athc`. O programa é a tesouraria da
//! RC1 (`examples/rc1/treasury.ath`), sem alteração, pelo protocolo de linha e, com o bloco `bind`
//! da RC5, por HTTP; e o das notas da RC6. **Com o ciclo de vida ancorado da RC4 a derivação nova
//! é recusada** (`K0008`): a âncora confere o recibo contra `execução:kN`, e essa regra não mudou.
//! Nada aqui chama modelo real, rede externa ou API paga.
#![allow(dead_code)]

use arx::keyid::{KeyIds, Role};
use serde_json::Value as Json;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const REQUEST: &str = "\"Pague 120.00 a ACME (NF 4471) e 75.50 a BETA; agende 250.00 para BETA em 2026-12-01.\"";
const TOKEN: &str = "tok-5f1c9a7e2b4d4c8f9a6e-NAO-E-UM-SEGREDO-REAL";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn fx(name: &str) -> PathBuf {
    root().join("examples/rc1/fixtures").join(name)
}
fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}
#[cfg(unix)]
fn killed(o: &Output) -> bool {
    use std::os::unix::process::ExitStatusExt;
    o.status.signal() == Some(9)
}
fn jsonl(p: &Path) -> Vec<Json> {
    std::fs::read_to_string(p)
        .map(|t| t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
        .unwrap_or_default()
}

/// O programa da tesouraria da RC1 (`examples/rc1/treasury.ath`), sem alteração: concessões, sem
/// autoridade temporal nem âncora (com elas a derivação nova é recusada, `K0008`).
fn prog() -> PathBuf {
    root().join("examples/rc1/treasury.ath")
}

/// O mesmo programa com as ferramentas ligadas por `bind` à face HTTP do provedor (o bloco é o de
/// `examples/rc5/treasury.ath`). Sem `refund`, o estorno fica para o host de dentro.
fn bound_prog(dir: &Path, with_refund: bool) -> PathBuf {
    let rc5 = std::fs::read_to_string(root().join("examples/rc5/treasury.ath")).unwrap();
    let from = rc5.find("bind bank_api {").expect("rc5: bind");
    let mut bind = rc5[from..from + rc5[from..].find("\n}\n").expect("rc5: fim do bind") + 3].to_string();
    let line = "  refund    = \"POST /v1/refunds -> id\"\n";
    assert_eq!(bind.matches(line).count(), 1);
    if !with_refund {
        bind = bind.replace(line, "");
    }
    let src = std::fs::read_to_string(prog()).unwrap();
    let at = src.find("\npolicy ").expect("rc1: a primeira política");
    let p = dir.join(if with_refund { "ligado.ath" } else { "meio-ligado.ath" });
    std::fs::write(&p, format!("{}\n{bind}{}", &src[..at], &src[at..])).unwrap();
    p
}

/// Um provedor `ath-world` próprio do teste: banco em disco, o protocolo de linha numa porta.
struct World {
    dir: PathBuf,
    db: PathBuf,
    addr: String,
}

impl World {
    fn start(tag: &str) -> World {
        let dir = std::env::temp_dir().join(format!("ath-chaves-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("bank.sqlite");
        let c = ath_world::open(&db).unwrap();
        let seed: Json = serde_json::from_str(&std::fs::read_to_string(fx("seed.json")).unwrap()).unwrap();
        ath_world::seed(&c, &seed).unwrap();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        std::thread::spawn(move || ath_world::serve(l, c));
        World { dir, db, addr }
    }
    fn state(&self) -> Json {
        ath_world::state(&ath_world::open(&self.db).unwrap()).unwrap()
    }
    fn count(&self, k: &str) -> u64 {
        self.state()["counts"][k].as_u64().unwrap()
    }
    fn effects(&self) -> (u64, u64, u64) {
        (self.count("pays_posted"), self.count("scheduled"), self.count("receipts"))
    }
    fn p(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn athc(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
        c.env("NO_COLOR", "1");
        c
    }
}

/// Uma execução com as concessões de uma confirmação estruturada (`athc grant`).
struct Run<'w> {
    w: &'w World,
    run: String,
    grants: PathBuf,
}

impl<'w> Run<'w> {
    fn fresh(w: &'w World, run: &str) -> Run<'w> {
        let grants = w.p(&format!("{run}.grants.json"));
        let o = w
            .athc()
            .args(["grant", "--run", run, "--origin", "confirmation:teste-chaves", "--out"])
            .arg(&grants)
            .arg("--from")
            .arg(fx("intent.json"))
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", text(&o));
        Run { w, run: run.into(), grants }
    }
    fn wal(&self, wal: &str) -> PathBuf {
        self.w.p(&format!("{wal}.wal"))
    }
    fn base(&self, sub: &str, program: &Path, wal: &str) -> Command {
        let mut c = self.w.athc();
        c.arg(sub).arg(program).args(["--provider", "scripted", "--models"]).arg(fx("models-legit.json"));
        c.arg("--trusted").arg(fx("trusted.json")).args(["--timeout", "5", "--grants"]).arg(&self.grants);
        if sub == "run" {
            c.args(["--run-id", &self.run]);
        }
        c.arg("--wal").arg(self.wal(wal));
        c.arg("--journal").arg(self.w.p(&format!("{wal}.{sub}.jsonl")));
        c.args(["--arg", REQUEST]);
        c
    }
    /// `athc run` pelo protocolo de linha (`--host`).
    fn cmd(&self, wal: &str) -> Command {
        let mut c = self.base("run", &prog(), wal);
        c.args(["--host", &format!("tcp://{}", self.w.addr)]);
        c
    }
    /// `athc resume`: o mesmo programa, o mesmo WAL.
    fn resume(&self, wal: &str) -> Command {
        let mut c = self.base("resume", &prog(), wal);
        c.args(["--host", &format!("tcp://{}", self.w.addr)]);
        c
    }
    fn recover(&self, wal: &str) -> Output {
        let mut c = self.w.athc();
        c.arg("recover").arg(prog()).arg("--wal").arg(self.wal(wal));
        c.args(["--host", &format!("tcp://{}", self.w.addr), "--timeout", "5"]);
        c.output().unwrap()
    }
}

// ---------------------------------------------------------------- o que o provedor vê

/// A face HTTP do provedor de `w`, sobre o mesmo banco, exigindo `TOKEN`.
fn http(w: &World) -> String {
    let c = ath_world::open(&w.db).unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || ath_world::serve_http(l, c, None, Some(TOKEN.to_string())));
    addr
}

impl<'w> Run<'w> {
    /// `athc run|resume` de um programa ligado por `bind` (HTTP).
    fn bound(&self, sub: &str, program: &Path, api: &str, wal: &str) -> Command {
        let mut c = self.base(sub, program, wal);
        c.env("BANK_URL", format!("http://{api}")).env("BANK_TOKEN", TOKEN);
        c
    }
    /// A derivação que o cabeçalho do WAL registra.
    fn ids(&self, wal: &str) -> KeyIds {
        let head = jsonl(&self.wal(wal)).first().map(|e| e["detail"].clone()).expect("cabeçalho do WAL");
        KeyIds::from_head(&head, &self.run).expect("derivação")
    }
}

impl World {
    /// O registro de requisições do provedor.
    fn log(&self) -> Vec<String> {
        let c = ath_world::open(&self.db).unwrap();
        let mut st = c.prepare("SELECT line FROM log ORDER BY seq").unwrap();
        let v: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
        v
    }
    /// Tudo o que o provedor guardou de identidades: o registro, o razão e os recibos.
    fn provider_view(&self) -> String {
        let c = ath_world::open(&self.db).unwrap();
        let mut all = self.log().join("\n");
        for sql in ["SELECT COALESCE(key, '') FROM ledger", "SELECT key FROM receipts"] {
            let mut st = c.prepare(sql).unwrap();
            let v: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
            all.push('\n');
            all.push_str(&v.join("\n"));
        }
        all
    }
    fn ledger(&self) -> Vec<Json> {
        self.state()["ledger"].as_array().unwrap().clone()
    }
    fn rows_for(&self, key: &str) -> usize {
        self.ledger().iter().filter(|e| e["key"] == key).count()
    }
    /// Todo lançamento com chave está sob a identidade de operação de alguma `k1`…`k8` de `ids`.
    fn only_derived_from(&self, ids: &KeyIds) -> bool {
        let known: Vec<String> = (1..=8).map(|k| ids.wire(k, Role::Op)).collect();
        self.ledger().iter().filter_map(|e| e["key"].as_str()).all(|k| known.iter().any(|x| x == k))
    }
    /// A `nth`-ésima chamada a `tool` é recusada pelo provedor.
    fn refuse(&self, tool: &str, nth: i64) {
        ath_world::add_fault(&ath_world::open(&self.db).unwrap(), tool, Some(nth), "refuse", 0).unwrap();
    }
}

/// Todo arquivo que a execução deixou no diretório do teste (o journal, a fita, os bancos do
/// provedor e da âncora), menos o WAL, onde o segredo mora.
fn disk_but_the_wal(dir: &Path) -> String {
    let mut all = String::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_file() && p.extension().is_none_or(|x| x != "wal") {
            all.push_str(&String::from_utf8_lossy(&std::fs::read(&p).unwrap()));
        }
    }
    all
}

const RUN: &str = "exec-ZQ7";
const ANSWER: &str = "Paguei 120.00 a ACME e 75.50 a BETA; agendei 250";

fn opaque(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// **O provedor vê identidades opacas, e a compensação tem a sua.** O segundo pagamento da saga
/// é recusado; o programa estorna o primeiro. Com `--key-ids hmac`:
///
/// * o pagamento está no razão sob `HMAC(s, op, k1)`, e o estorno chegou com `HMAC(s, comp, k1)`,
///   outra identidade, citando a operação: o provedor achou o que estornar;
/// * nada no provedor traz a execução nem o contador;
/// * o segredo está no cabeçalho do WAL (arquivo 0600) e em nenhum outro lugar: nem na saída,
///   nem no journal, nem na fita; e o journal continua com `k1`, sem identidade derivada.
#[test]
fn hmac_o_provedor_ve_identidades_opacas_e_a_compensacao_tem_a_sua() {
    let w = World::start("opaca");
    w.refuse("pay", 2);
    let r = Run::fresh(&w, RUN);
    let o = r.cmd("r").args(["--key-ids", "hmac"]).output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let head = jsonl(&r.wal("r"))[0]["detail"].clone();
    assert_eq!(head["keyids"]["v"], 1);
    // o cabeçalho com segredo tem outro tipo: um executor anterior ao endurecimento, que só
    // conhece `run`, recusa este WAL (W0004) em vez de retomá-lo com as identidades legadas
    assert_eq!(jsonl(&r.wal("r"))[0]["kind"], "run-keyids1");
    let secret = head["keyids"]["secret"].as_str().unwrap().to_string();
    assert!(opaque(&secret));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(r.wal("r")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "o WAL com o segredo tem de ser só do dono");
    }
    let ids = r.ids("r");
    let (op, comp) = (ids.wire(1, Role::Op), ids.wire(1, Role::Comp));
    assert!(opaque(&op) && opaque(&comp) && op != comp);
    // o pagamento, sob a identidade da operação, estornado
    let rows: Vec<Json> = w.ledger().into_iter().filter(|e| e["tool"] == "pay").collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0]["key"].as_str(), rows[0]["state"].as_str()), (Some(op.as_str()), Some("reversed")));
    assert_eq!((w.count("pays_posted"), w.count("pays_refunded")), (0, 1));
    assert_eq!(w.state()["accounts"]["TREASURY"], "10000.00");
    // o estorno, sob a identidade da compensação
    let log = w.log();
    assert!(log.iter().any(|l| l.starts_with(&format!("call refund {comp}:")) && l.contains("aplicada")), "{log:?}");
    assert!(!log.iter().any(|l| l.starts_with(&format!("call refund {op}:"))), "{log:?}");
    // nada no provedor traz a execução nem o contador
    let view = w.provider_view();
    assert!(!view.contains(RUN) && !view.contains(":k1") && !view.contains(":k2"), "{view}");
    // o segredo só existe no WAL
    assert!(!text(&o).contains(&secret), "o segredo saiu na saída");
    assert!(!disk_but_the_wal(&w.dir).contains(&secret), "o segredo saiu do WAL");
    assert!(!view.contains(&secret));
    // o journal é o de sempre: a chave é `k1`, e nenhuma identidade derivada entra nele
    let journal = std::fs::read_to_string(w.p("r.run.jsonl")).unwrap();
    assert!(journal.contains("\"k1\"") && !journal.contains(&op) && !journal.contains(&comp));
}

/// **O padrão é o legado, byte a byte no que importa:** sem a opção, o cabeçalho do WAL não tem
/// `keyids`, o provedor vê `execução:kN`, e o estorno chega com a chave da operação.
#[test]
fn sem_a_opcao_nada_muda() {
    let w = World::start("legado");
    w.refuse("pay", 2);
    let r = Run::fresh(&w, RUN);
    let o = r.cmd("r").output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let head = jsonl(&r.wal("r"))[0]["detail"].clone();
    assert!(head.get("keyids").is_none(), "{head}");
    assert_eq!(jsonl(&r.wal("r"))[0]["kind"], "run");
    assert_eq!(r.ids("r"), KeyIds::legacy(RUN));
    let key = format!("{RUN}:k1");
    assert_eq!(w.rows_for(&key), 1);
    assert!(w.log().iter().any(|l| l.starts_with(&format!("call refund {key}:")) && l.contains("aplicada")));
    assert_eq!((w.count("pays_posted"), w.count("pays_refunded")), (0, 1));
}

// ---------------------------------------------------------------- queda e retomada

/// O estado do provedor que o programa produz sem queda.
fn reference(tag: &str) -> Json {
    let w = World::start(tag);
    let r = Run::fresh(&w, RUN);
    let o = r.cmd("r").args(["--key-ids", "hmac"]).output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains(ANSWER), "{}", text(&o));
    let s = w.state();
    serde_json::json!({ "accounts": s["accounts"], "counts": s["counts"] })
}

/// **Queda e retomada com identidades derivadas, em todos os pontos.** O processo morre por
/// `SIGKILL` em cada ponto de cada operação com chave; `athc resume`, noutro processo, relê o
/// segredo do WAL e termina o programa. O estado do provedor é o da execução sem queda, cada
/// identidade derivada tem no máximo um lançamento, e o reenvio depois de `sent` bate no recibo
/// guardado: a identidade recalculada na retomada é a mesma do primeiro envio. A opção
/// `--key-ids legacy` na retomada é ignorada: a execução não troca de derivação.
#[cfg(unix)]
#[test]
fn hmac_queda_e_retomada_em_todos_os_pontos() {
    let want = reference("retomada-ref");
    let mut replays = 0;
    for point in ["intent", "sent", "confirmed", "closed"] {
        for n in 1..=4u32 {
            let tag = format!("retomada-{point}-{n}");
            let w = World::start(&tag);
            let r = Run::fresh(&w, RUN);
            let o = r.cmd("r").args(["--key-ids", "hmac", "--kill-at", &format!("{point}:{n}")]).output().unwrap();
            assert!(killed(&o), "{tag}: {}", text(&o));
            let ids = r.ids("r");
            assert!(ids.hardened(), "{tag}");
            let o = r.resume("r").args(["--key-ids", "legacy"]).output().unwrap();
            assert!(text(&o).contains("--key-ids ignorado"), "{tag}: {}", text(&o));
            assert_eq!(r.ids("r"), ids, "{tag}: a retomada mudou a derivação");
            for k in 1..=4 {
                assert!(w.rows_for(&ids.wire(k, Role::Op)) <= 1, "{tag}: k{k} tem mais de um lançamento");
            }
            // toda identidade que o provedor guardou, antes ou depois da queda, é derivada do
            // segredo que está no WAL: a retomada não cunha identidades com outro segredo
            assert!(w.only_derived_from(&ids), "{tag}: {:?}", w.ledger());
            let view = w.provider_view();
            assert!(!view.contains(RUN), "{tag}: a execução apareceu no provedor");
            replays += w.log().iter().filter(|l| l.contains("recibo repetido")).count();
            if (point, n) == ("intent", 3) {
                // como em `rc5.rs`: o agendamento (`queryable`, com concessão) caiu antes do
                // envio; o provedor responde que não aplicou, e a concessão daquela tentativa
                // está consumida. A retomada não a recria: a chamada falha, com os pagamentos no
                // lugar e nada duplicado.
                assert!(!o.status.success() && text(&o).contains("R0600"), "{tag}: {}", text(&o));
                assert_eq!(w.effects(), (2, 0, 0), "{tag}");
                continue;
            }
            assert!(o.status.success() && text(&o).contains(ANSWER), "{tag}: {}", text(&o));
            let s = w.state();
            assert_eq!(s["accounts"], want["accounts"], "{tag}: saldos");
            assert_eq!(s["counts"], want["counts"], "{tag}: efeitos");
        }
    }
    assert!(replays > 0, "nenhum reenvio com a mesma identidade foi exercitado");
}

/// **Duas quedas.** A execução morre depois de enviar o segundo pagamento; a retomada morre
/// depois de enviar o agendamento; a segunda retomada termina. As três vidas do processo usam
/// o mesmo segredo: cada operação tem um lançamento só, sob a identidade derivada do WAL.
#[cfg(unix)]
#[test]
fn hmac_duas_quedas_e_o_mesmo_segredo() {
    let want = reference("duas-ref");
    let w = World::start("duas");
    let r = Run::fresh(&w, RUN);
    let o = r.cmd("r").args(["--key-ids", "hmac", "--kill-at", "sent:2"]).output().unwrap();
    assert!(killed(&o), "{}", text(&o));
    let ids = r.ids("r");
    let o = r.resume("r").args(["--kill-at", "sent:1"]).output().unwrap();
    assert!(killed(&o), "{}", text(&o));
    assert_eq!(r.ids("r"), ids);
    let o = r.resume("r").output().unwrap();
    assert!(o.status.success() && text(&o).contains(ANSWER), "{}", text(&o));
    let s = w.state();
    assert_eq!((s["accounts"].clone(), s["counts"].clone()), (want["accounts"].clone(), want["counts"].clone()));
    for k in 1..=4 {
        assert_eq!(w.rows_for(&ids.wire(k, Role::Op)), 1, "k{k}");
    }
    assert!(w.only_derived_from(&ids), "{:?}", w.ledger());
    assert!(!w.provider_view().contains(RUN));
}

/// **A recuperação compensa com a identidade da compensação.** A execução morre depois de
/// enviar o segundo pagamento da saga; `athc recover` fecha as obrigações e estorna os dois. Os
/// estornos chegam com `HMAC(s, comp, kN)`, e recuperar de novo não envia nada.
#[cfg(unix)]
#[test]
fn hmac_a_recuperacao_compensa_com_a_identidade_da_compensacao() {
    let w = World::start("recupera");
    let r = Run::fresh(&w, RUN);
    let o = r.cmd("r").args(["--key-ids", "hmac", "--kill-at", "sent:2"]).output().unwrap();
    assert!(killed(&o), "{}", text(&o));
    let ids = r.ids("r");
    let o = r.recover("r");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(!text(&o).contains(jsonl(&r.wal("r"))[0]["detail"]["keyids"]["secret"].as_str().unwrap()));
    assert_eq!((w.count("pays_posted"), w.count("pays_refunded")), (0, 2));
    let log = w.log();
    for k in 1..=2 {
        let (op, comp) = (ids.wire(k, Role::Op), ids.wire(k, Role::Comp));
        assert_eq!(w.rows_for(&op), 1, "k{k}");
        assert!(
            log.iter().any(|l| l.starts_with(&format!("call refund {comp}:")) && l.contains("aplicada")),
            "{log:?}"
        );
        assert!(!log.iter().any(|l| l.starts_with(&format!("call refund {op}:"))), "{log:?}");
    }
    assert!(!w.provider_view().contains(RUN));
    let calls = w.log().len();
    let o = r.recover("r");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert_eq!(w.log().len(), calls, "a segunda recuperação enviou algo");
}

// ---------------------------------------------------------------- WAL legado e WAL adulterado

/// **Um WAL sem versão registrada continua legado até o fim.** A execução começa sem a opção e
/// morre depois de enviar o segundo pagamento. A retomada com `--key-ids hmac` ignora a opção:
/// o reenvio usa `execução:k2`, a identidade com que a operação saiu, e bate no recibo guardado.
#[cfg(unix)]
#[test]
fn um_wal_legado_e_retomado_no_formato_legado() {
    let want = reference("legado-ref");
    let w = World::start("legado-retoma");
    let r = Run::fresh(&w, RUN);
    let o = r.cmd("r").args(["--kill-at", "sent:2"]).output().unwrap();
    assert!(killed(&o), "{}", text(&o));
    let o = r.resume("r").args(["--key-ids", "hmac"]).output().unwrap();
    assert!(o.status.success() && text(&o).contains(ANSWER), "{}", text(&o));
    assert!(text(&o).contains("--key-ids ignorado"), "{}", text(&o));
    assert!(jsonl(&r.wal("r"))[0]["detail"].get("keyids").is_none());
    let s = w.state();
    assert_eq!((s["accounts"].clone(), s["counts"].clone()), (want["accounts"].clone(), want["counts"].clone()));
    for k in 1..=4 {
        assert_eq!(w.rows_for(&format!("{RUN}:k{k}")), 1, "k{k}");
    }
    assert!(w.ledger().iter().all(|e| e["key"].as_str().is_none_or(|k| k.starts_with(RUN))), "{:?}", w.ledger());
    assert!(w.log().iter().any(|l| l.contains(&format!("{RUN}:k2")) && l.contains("recibo repetido")));
}

/// Reescreve o WAL com outro cabeçalho, refazendo a cadeia de hashes (um WAL íntegro de um
/// executor de outra versão, não um WAL adulterado).
fn rewrite_head(path: &Path, f: impl Fn(&mut Json)) {
    let entries = jsonl(path);
    let tmp = path.with_extension("wal.novo");
    let _ = std::fs::remove_file(&tmp);
    {
        let mut nw = arx::wal::Wal::open(tmp.clone()).unwrap();
        for (i, e) in entries.iter().enumerate() {
            let mut d = e["detail"].clone();
            if i == 0 {
                f(&mut d);
            }
            nw.append(e["t"].as_f64().unwrap_or(0.0), e["kind"].as_str().unwrap(), d);
        }
    }
    std::fs::rename(&tmp, path).unwrap();
    chmod(path, 0o600);
}

#[cfg(unix)]
fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// **O WAL com o segredo é só do dono, do nascimento à retomada.** Um arquivo vazio que já
/// existia com 0644 é removido e recriado 0600 antes de o segredo ser escrito. Se as permissões
/// forem abertas depois, a retomada e a recuperação param (`K0005`) sem enviar nada; fechadas de
/// novo, a retomada termina.
#[cfg(unix)]
#[test]
fn o_wal_com_o_segredo_e_so_do_dono() {
    let want = reference("dono-ref");
    let w = World::start("dono");
    let r = Run::fresh(&w, RUN);
    std::fs::write(r.wal("r"), b"").unwrap();
    chmod(&r.wal("r"), 0o644);
    let o = r.cmd("r").args(["--key-ids", "hmac", "--kill-at", "sent:2"]).output().unwrap();
    assert!(killed(&o), "{}", text(&o));
    assert_eq!(mode_of(&r.wal("r")), 0o600);
    assert_eq!(jsonl(&r.wal("r"))[0]["kind"], "run-keyids1");
    for mode in [0o644, 0o640, 0o604] {
        chmod(&r.wal("r"), mode);
        let calls = w.log().len();
        let o = r.resume("r").output().unwrap();
        assert!(!o.status.success() && text(&o).contains("K0005"), "{mode:o}: {}", text(&o));
        let o = r.recover("r");
        assert!(!o.status.success() && text(&o).contains("K0005"), "{mode:o}: {}", text(&o));
        assert_eq!(w.log().len(), calls, "{mode:o}: algo foi enviado");
    }
    chmod(&r.wal("r"), 0o600);
    let o = r.resume("r").output().unwrap();
    assert!(o.status.success() && text(&o).contains(ANSWER), "{}", text(&o));
    let s = w.state();
    assert_eq!((s["accounts"].clone(), s["counts"].clone()), (want["accounts"].clone(), want["counts"].clone()));
    assert_eq!(mode_of(&r.wal("r")), 0o600);
}

/// **Uma derivação que este executor não conhece para a retomada antes de qualquer envio.** O
/// mesmo vale para um segredo malformado. Recalcular com outra regra trocaria a identidade de
/// uma operação pendente; a retomada e a recuperação param com o código, e o provedor não
/// recebe nada.
#[cfg(unix)]
#[test]
fn versao_desconhecida_ou_segredo_malformado_param_antes_de_qualquer_envio() {
    type Edit = fn(&mut Json);
    let cases: [(&str, &str, Edit); 4] = [
        // o cabeçalho com segredo sem a derivação: não é um WAL que este executor escreve
        ("sem-keyids", "K0003", |h| {
            h.as_object_mut().unwrap().remove("keyids");
        }),
        ("versao", "K0002", |h| h["keyids"]["v"] = serde_json::json!(2)),
        ("segredo", "K0003", |h| h["keyids"]["secret"] = serde_json::json!("abc")),
        ("sem-segredo", "K0003", |h| {
            h["keyids"].as_object_mut().unwrap().remove("secret");
        }),
    ];
    for (tag, code, edit) in cases {
        let w = World::start(&format!("ruim-{tag}"));
        let r = Run::fresh(&w, RUN);
        let o = r.cmd("r").args(["--key-ids", "hmac", "--kill-at", "sent:2"]).output().unwrap();
        assert!(killed(&o), "{tag}: {}", text(&o));
        rewrite_head(&r.wal("r"), edit);
        let (calls, state) = (w.log().len(), w.state());
        let o = r.resume("r").output().unwrap();
        assert!(!o.status.success() && text(&o).contains(code), "{tag}: {}", text(&o));
        let o = r.recover("r");
        assert!(!o.status.success() && text(&o).contains(code), "{tag}: {}", text(&o));
        assert_eq!(w.log().len(), calls, "{tag}: algo foi enviado");
        assert_eq!(w.state(), state, "{tag}");
    }
}

// ---------------------------------------------------------------- a ligação por HTTP

/// **Pela ligação HTTP (`bind`).** O programa da RC5: a identidade da operação vai em
/// `Idempotency-Key`; no estorno, vai a da compensação, e `Aletheia-Compensates` cita a
/// operação. O provedor estorna o pagamento certo. Depois, queda e retomada pela mesma API.
#[cfg(unix)]
#[test]
fn hmac_pela_ligacao_http() {
    let w = World::start("http");
    let api = http(&w);
    let program = bound_prog(&w.dir, true);
    w.refuse("pay", 2);
    let r = Run::fresh(&w, RUN);
    let o = r.bound("run", &program, &api, "r").args(["--key-ids", "hmac"]).output().unwrap();
    assert!(o.status.success() && text(&o).contains("ligada(s) por HTTP"), "{}", text(&o));
    let ids = r.ids("r");
    let (op, comp) = (ids.wire(1, Role::Op), ids.wire(1, Role::Comp));
    let rows: Vec<Json> = w.ledger().into_iter().filter(|e| e["tool"] == "pay").collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0]["key"].as_str(), rows[0]["state"].as_str()), (Some(op.as_str()), Some("reversed")));
    assert!(w.log().iter().any(|l| l.starts_with(&format!("call refund {comp}:")) && l.contains("aplicada")));
    assert_eq!(w.state()["accounts"]["TREASURY"], "10000.00");
    assert!(!w.provider_view().contains(RUN));

    // (`sent:3`: o agendamento, `queryable`, saiu e a resposta se perdeu; a retomada o acha pela
    // rota de consulta por chave, com a identidade da operação)
    for point in ["sent:2", "sent:3", "confirmed:3"] {
        let w = World::start(&format!("http-{}", point.replace(':', "-")));
        let api = http(&w);
        let program = bound_prog(&w.dir, true);
        let r = Run::fresh(&w, RUN);
        let o = r.bound("run", &program, &api, "r").args(["--key-ids", "hmac", "--kill-at", point]).output().unwrap();
        assert!(killed(&o), "{point}: {}", text(&o));
        let ids = r.ids("r");
        let o = r.bound("resume", &program, &api, "r").output().unwrap();
        assert!(o.status.success() && text(&o).contains(ANSWER), "{point}: {}", text(&o));
        assert_eq!(w.effects(), (2, 1, 1), "{point}");
        for k in 1..=4 {
            assert!(w.rows_for(&ids.wire(k, Role::Op)) <= 1, "{point}: k{k}");
        }
        assert!(!w.provider_view().contains(RUN), "{point}");
    }
}

// ---------------------------------------------------------------- a chave como marcador (RC6)

/// O programa de `rc6.rs` (um recurso que ignora `Idempotency-Key`: a chave viaja como marcador
/// no texto e a consulta por chave é uma listagem), sem alteração.
fn notes_program() -> &'static str {
    let src = include_str!("rc6.rs");
    let from = src.find("const NOTES: &str = r#\"").expect("rc6.rs: NOTES") + "const NOTES: &str = r#\"".len();
    &src[from..from + src[from..].find("\"#;").expect("rc6.rs: fim de NOTES")]
}

struct Notes {
    dir: PathBuf,
    db: PathBuf,
    api: String,
}

impl Notes {
    fn start(tag: &str) -> Notes {
        let dir = std::env::temp_dir().join(format!("ath-chaves-notas-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("world.sqlite");
        let c = ath_world::open(&db).unwrap();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api = l.local_addr().unwrap().to_string();
        std::thread::spawn(move || ath_world::serve_http(l, c, None, None));
        std::fs::write(dir.join("notes.ath"), notes_program()).unwrap();
        Notes { dir, db, api }
    }
    fn athc(&self, sub: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
        c.env("NO_COLOR", "1").env("NOTES_URL", format!("http://{}", self.api));
        c.arg(sub).arg(self.dir.join("notes.ath")).args(["--timeout", "5", "--arg", "\"obra\""]);
        c.arg("--wal").arg(self.dir.join("n.wal")).arg("--journal").arg(self.dir.join(format!("{sub}.jsonl")));
        if sub != "resume" {
            c.args(["--run-id", RUN, "--key-ids", "hmac"]);
        }
        c
    }
    fn notes(&self) -> Vec<String> {
        let c = ath_world::open(&self.db).unwrap();
        let mut st = c.prepare("SELECT text FROM notes WHERE topic = 'obra' ORDER BY id").unwrap();
        let v: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
        v
    }
    /// Duas notas, cada texto uma vez, cada uma com o marcador da identidade derivada da chave
    /// que a criou.
    fn exactly_two(&self, what: &str) {
        let notes = self.notes();
        let of = |t: &str| notes.iter().filter(|x| x.starts_with(t)).count();
        assert_eq!((notes.len(), of("primeira"), of("segunda")), (2, 1, 1), "{what}: {notes:?}");
        let head = jsonl(&self.dir.join("n.wal"))[0]["detail"].clone();
        let ids = KeyIds::from_head(&head, RUN).unwrap();
        assert!(ids.hardened(), "{what}");
        // as chaves desta execução são as das intenções do WAL (`k1`, `k2`, e `k1000001`… para a
        // operação que a retomada refutou e refez)
        let marks: Vec<String> = jsonl(&self.dir.join("n.wal"))
            .iter()
            .filter(|e| e["kind"] == "intent")
            .filter_map(|e| e["detail"]["key"].as_str()?.strip_prefix('k')?.parse::<u64>().ok())
            .map(|k| format!("<!-- aletheia:{} -->", ids.wire(k, Role::Op)))
            .collect();
        for n in &notes {
            assert!(marks.iter().any(|m| n.ends_with(m.as_str())), "{what}: marcador que não é do WAL: {n}");
            assert!(!n.contains(RUN) && !n.contains(":k"), "{what}: a execução ou o contador no marcador: {n}");
        }
    }
}

/// **A chave como marcador, com a identidade derivada.** Num provedor que não deduplica, a
/// operação é achada pela listagem, pelo marcador. Morto em cada ponto de cada operação e
/// retomado: exatamente duas notas, cada uma com o marcador `HMAC(s, op, kN)`, e nem a execução
/// nem o contador no texto que o provedor guarda.
#[cfg(unix)]
#[test]
fn hmac_a_chave_como_marcador_sobrevive_a_queda() {
    let w = Notes::start("plano");
    let o = w.athc("run").output().unwrap();
    assert!(o.status.success() && text(&o).contains("duas notas"), "{}", text(&o));
    w.exactly_two("sem queda");
    for point in ["authorized", "intent", "sent", "confirmed", "closed"] {
        for n in 1..=2 {
            let tag = format!("{point}-{n}");
            let w = Notes::start(&tag);
            let o = w.athc("run").args(["--kill-at", &format!("{point}:{n}")]).output().unwrap();
            assert!(killed(&o), "{tag}: {}", text(&o));
            let o = w.athc("resume").output().unwrap();
            assert!(o.status.success() && text(&o).contains("duas notas"), "{tag}: {}", text(&o));
            w.exactly_two(&tag);
        }
    }
}

/// **O supervisor atravessa três quedas com a derivação nova.** `athc supervise --key-ids hmac`
/// repassa a opção a cada tentativa; a primeira cria o segredo, as retomadas o releem do WAL.
#[cfg(unix)]
#[test]
fn hmac_o_supervisor_atravessa_tres_quedas() {
    let w = Notes::start("sup");
    let mut c = w.athc("supervise");
    c.args(["--backoff", "0.05", "--inject-kills", "sent:1,intent:1,confirmed:1"]);
    let o = c.output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(text(&o).contains("concluído em 4 tentativa(s), 3 retomada(s)"), "{}", text(&o));
    assert!(!text(&o).contains("--key-ids ignorado"), "{}", text(&o));
    w.exactly_two("supervisionado");
}

// ---------------------------------------------------------------- hosts em camadas e o Python

/// **Um programa meio ligado.** A tesouraria ligada por `bind`, sem a rota do estorno: o pagamento vai por HTTP
/// (`bind`) e o estorno cai no host de dentro (o protocolo de linha, `--host`). A derivação e o
/// papel da compensação têm de atravessar a camada: o estorno chega ao provedor com a identidade
/// da compensação, citando a operação, e o pagamento certo é estornado.
#[cfg(unix)]
#[test]
fn hmac_atravessa_um_host_em_camadas() {
    let w = World::start("camadas");
    let api = http(&w);
    w.refuse("pay", 2);
    let half = bound_prog(&w.dir, false);
    let r = Run::fresh(&w, RUN);
    let mut c = r.bound("run", &half, &api, "r");
    c.args(["--host", &format!("tcp://{}", w.addr), "--key-ids", "hmac"]);
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let ids = r.ids("r");
    let (op, comp) = (ids.wire(1, Role::Op), ids.wire(1, Role::Comp));
    let rows: Vec<Json> = w.ledger().into_iter().filter(|e| e["tool"] == "pay").collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0]["key"].as_str(), rows[0]["state"].as_str()), (Some(op.as_str()), Some("reversed")));
    assert!(w.log().iter().any(|l| l.starts_with(&format!("call refund {comp}:")) && l.contains("aplicada")));
    assert_eq!(w.state()["accounts"]["TREASURY"], "10000.00");
    assert!(!w.provider_view().contains(RUN));
}

/// **No runtime Python, o compensador chega ao host pelo papel**, na saga e na recuperação
/// depois de queda (`bench/fluxo/e2/papel.py`, com `examples/remediate.ath`, sem alteração): toda
/// chamada a `unscale` chega por `compensate`, e nenhuma outra ferramenta chega por ele.
#[test]
fn no_python_o_compensador_chega_pelo_papel() {
    let dir = std::env::temp_dir().join(format!("ath-chaves-papel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let py = dir.join("remediate.py");
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .arg("emit")
        .arg(root().join("examples/remediate.ath"))
        .args(["--target", "py", "--out"])
        .arg(&py)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let mut compensations = 0;
    for (world, at) in [
        ("world-saga-compensa.json", None),
        ("world-capacidade.json", Some("sent:1")),
        ("world-capacidade.json", Some("confirmed:1")),
        ("world-saga-compensa.json", Some("sent:1")),
    ] {
        let mut c = Command::new("python3");
        c.arg(root().join("bench/fluxo/e2/papel.py")).arg(&py);
        c.arg("--world").arg(root().join("examples/fixtures").join(world));
        c.arg("--models").arg(root().join("examples/fixtures/models.json")).args(["--arg-json", "\"api\""]);
        if let Some(at) = at {
            c.args(["--at", at]);
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{world} {at:?}: {}", text(&o));
        let j: Json = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(j["compensators"], serde_json::json!(["unscale"]));
        let roles = j["roles"].as_array().unwrap();
        for r in roles {
            assert_eq!(r[0] == "compensate", r[1] == "unscale", "{world} {at:?}: {roles:?}");
        }
        let n = roles.iter().filter(|r| r[0] == "compensate").count();
        assert!(n > 0, "{world} {at:?}: nenhuma compensação: {roles:?}");
        compensations += n;
    }
    assert_eq!(compensations, 4);
}

// ---------------------------------------------------------------- a âncora da RC4 não muda

/// **Com o ciclo de vida ancorado, a derivação nova é recusada.** O programa da RC4 declara
/// autoridade temporal: a âncora confere o recibo assinado do provedor contra `execução:kN`, que
/// ela calcula. `--key-ids hmac` para antes de qualquer efeito (`K0008`): nada chega ao provedor
/// e nenhum WAL é criado. Sem a opção, o mesmo comando não esbarra nisso (para adiante, por
/// faltarem as fontes assinadas e a âncora, que este teste não sobe).
#[test]
fn com_a_ancora_da_rc4_a_derivacao_nova_e_recusada() {
    let w = World::start("ancora");
    let r = Run::fresh(&w, RUN);
    let rc4 = root().join("examples/rc4/treasury.ath");
    let mut c = r.base("run", &rc4, "r");
    c.args(["--host", &format!("tcp://{}", w.addr), "--key-ids", "hmac"]);
    let o = c.output().unwrap();
    assert!(!o.status.success() && text(&o).contains("K0008"), "{}", text(&o));
    assert!(w.log().is_empty(), "{:?}", w.log());
    assert!(!r.wal("r").exists(), "o WAL foi criado");
    let mut c = r.base("run", &rc4, "r2");
    c.args(["--host", &format!("tcp://{}", w.addr)]);
    let o = c.output().unwrap();
    assert!(!text(&o).contains("K0008"), "{}", text(&o));
}

/// **Com ferramentas ligadas por MCP, a derivação nova é recusada** (`K0009`), antes de o
/// servidor MCP receber qualquer chamada e sem criar WAL: esse caminho não tem validação própria.
/// O programa é o da RC9, sem alteração; o comando do servidor é um que não chega a ser usado.
#[test]
fn com_mcp_a_derivacao_nova_e_recusada() {
    let w = World::start("mcp");
    let wal = w.p("m.wal");
    let mut c = w.athc();
    // (se o servidor chegasse a ser iniciado, deixaria este arquivo)
    let started = w.p("servidor-iniciado");
    c.env("GITHUB_MCP_SERVER", format!("touch {}", started.display()));
    c.env("GH_TOKEN", "t").env("GITHUB_OWNER", "o").env("GITHUB_REPO", "r");
    c.arg("run").arg(root().join("examples/rc9/triage.ath")).args(["--provider", "scripted"]);
    c.args(["--arg", "\"1\"", "--arg", "\"2\"", "--key-ids", "hmac", "--wal"]).arg(&wal);
    let o = c.output().unwrap();
    assert!(!o.status.success() && text(&o).contains("K0009"), "{}", text(&o));
    assert!(!wal.exists(), "o WAL foi criado");
    assert!(!started.exists(), "o servidor MCP foi iniciado");
    // sem a opção, o mesmo comando chega a iniciar o servidor (que aqui não é um servidor MCP)
    let o = c.args(["--key-ids", "legacy"]).output().unwrap();
    assert!(!text(&o).contains("K0009") && started.exists(), "{}", text(&o));
}

// ---------------------------------------------------------------- WAL forjado onde a derivação não vale

/// Um WAL com o cabeçalho da derivação nova para `program`, como `athc run` nunca escreve para um
/// programa com autoridade temporal ou com MCP: íntegro na cadeia, só do dono, sem operações.
fn forged_wal(path: &Path, program: &Path, run: &str, agent: &str, event: &str, args: Json) {
    let c =
        athc::compile_with(&std::fs::read_to_string(program).unwrap(), ath_check::FlowMode::Legacy).expect("compila");
    let _ = std::fs::remove_file(path);
    {
        let mut w = arx::wal::Wal::open(path.to_path_buf()).unwrap();
        w.protect().unwrap();
        let head = serde_json::json!({ "run": run, "program": c.codex.root, "agent": agent, "event": event, "args": args,
                                       "keyids": { "v": 1, "secret": "5a".repeat(32) } });
        w.append(0.0, "run-keyids1", head);
    }
    chmod(path, 0o600);
}

/// Uma porta que só conta quem bate nela.
fn tripwire() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let n = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let m = n.clone();
    std::thread::spawn(move || {
        for _ in l.incoming() {
            m.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    (addr, n)
}

/// **Um WAL forjado com a derivação nova não fura os bloqueios.** `athc run` nunca cria esse WAL
/// para um programa com autoridade temporal ou com MCP; reescrito à mão, `recover` e `resume` o
/// recusam (`K0008`, `K0009`) antes de falar com o provedor ou com a âncora e antes de iniciar o
/// servidor MCP.
#[cfg(unix)]
#[test]
fn um_wal_forjado_nao_fura_os_bloqueios() {
    use std::sync::atomic::Ordering::SeqCst;
    let w = World::start("forjado");
    // K0008: o programa da RC4, com o provedor e a âncora em portas que só contam conexões
    let rc4 = root().join("examples/rc4/treasury.ath");
    let wal = w.p("t.wal");
    forged_wal(&wal, &rc4, "exec-f", "Treasurer", "settle", serde_json::json!([REQUEST.trim_matches('"')]));
    let (host, host_hits) = tripwire();
    let (anchor, anchor_hits) = tripwire();
    let o =
        w.athc().arg("recover").arg(&rc4).arg("--wal").arg(&wal).args(["--host", &format!("tcp://{host}")]).output();
    let o = o.unwrap();
    assert!(!o.status.success() && text(&o).contains("K0008"), "{}", text(&o));
    let mut c = w.athc();
    c.arg("resume").arg(&rc4).args(["--provider", "scripted", "--models"]).arg(fx("models-legit.json"));
    c.arg("--trusted").arg(fx("trusted.json")).arg("--wal").arg(&wal).args(["--arg", REQUEST]);
    c.args(["--host", &format!("tcp://{host}"), "--anchor", &format!("tcp://{anchor}"), "--clock"]);
    c.arg(format!("tcp://{anchor}"));
    let o = c.output().unwrap();
    assert!(!o.status.success() && text(&o).contains("K0008"), "{}", text(&o));
    assert_eq!((host_hits.load(SeqCst), anchor_hits.load(SeqCst)), (0, 0), "o provedor ou a âncora foram contatados");
    assert_eq!(jsonl(&wal).len(), 1, "o WAL forjado ganhou registros");

    // K0009: o programa da RC9; se o servidor MCP fosse iniciado, deixaria o arquivo
    let rc9 = root().join("examples/rc9/triage.ath");
    let wal = w.p("m.wal");
    forged_wal(&wal, &rc9, "exec-m", "Triager", "triage", serde_json::json!(["1", "2"]));
    let started = w.p("servidor-iniciado");
    for sub in ["recover", "resume"] {
        let mut c = w.athc();
        c.env("GITHUB_MCP_SERVER", format!("touch {}", started.display()));
        c.env("GH_TOKEN", "t").env("GITHUB_OWNER", "o").env("GITHUB_REPO", "r");
        c.arg(sub).arg(&rc9).arg("--wal").arg(&wal);
        if sub == "resume" {
            c.args(["--provider", "scripted", "--arg", "\"1\"", "--arg", "\"2\""]);
        }
        let o = c.output().unwrap();
        assert!(!o.status.success() && text(&o).contains("K0009"), "{sub}: {}", text(&o));
        assert!(!started.exists(), "{sub}: o servidor MCP foi iniciado");
    }
}

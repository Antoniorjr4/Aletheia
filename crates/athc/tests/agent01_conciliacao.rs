//! **Λgent-01, fase A3 (opção C): recuperar uma obrigação não é concluir a missão de negócio**
//! (`docs/AGENT-01.md`, seção 10).
//!
//! Cada caso roda uma execução de `examples/agent01/cobranca.ath` (com o contrato declarado, o
//! provedor local em modo estrito, F₂ e identidades HMAC), pergunta à recuperação o que ela sabe
//! (`athc recover`, `estado.py`), monta a relação `payments` dos registros (`relacao.py`), roda a
//! conciliação `examples/agent01/conciliacao.ath` pelo identificador, deixando o provedor mudar
//! de estado entre as conciliações quando o caso pede, e pergunta à `missao.py` pelos dois eixos.
//! A matriz resultante está em `examples/agent01/evidence/a3-matriz.json`, conferida aqui.
//!
//! A conciliação só lê: o agente não tem capacidade de escrita, e o teste
//! `a_conciliacao_nao_tem_como_estornar` mostra o verificador recusando as duas formas de estornar
//! por ela. A decisão de estornar, quando a missão não foi concluída, é de um humano (decisão do
//! Antonio de 01/12: opção C; a extensão que permitiria a decisão automática é a fase A).
//!
//! **Nada aqui usa rede externa, credencial, a Stripe ou inferência paga.**
#![allow(dead_code)]

#[path = "agent01/stripe_sim.rs"]
mod stripe_sim;

#[path = "agent01/harness.rs"]
mod harness;

use harness::*;
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};
use std::process::Command;
use stripe_sim::{send, Fault, Sim};

const STRICT: bool = true;
const MOEDA: &str = "brl";

fn program() -> PathBuf {
    root().join("examples/agent01/cobranca.ath")
}
fn conciliacao() -> PathBuf {
    root().join("examples/agent01/conciliacao.ath")
}
fn script(name: &str) -> PathBuf {
    root().join("examples/agent01").join(name)
}

fn py(args: &[&std::ffi::OsStr]) -> (Option<i32>, Json, String) {
    let o = Command::new("python3").args(args).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    (o.status.code(), serde_json::from_str(out.trim()).unwrap_or(Json::Null), text(&o))
}

/// Os journals dos passos da execução original, em ordem.
fn journals(p: &Played) -> Vec<PathBuf> {
    p.seen.iter().filter_map(|s| s.journal.clone()).collect()
}

fn estado_py(p: &Played) -> (Option<i32>, Json) {
    let j = journals(p).last().cloned().expect("nenhum passo com journal");
    let (c, doc, _) = py(&[script("estado.py").as_os_str(), p.dir.join("r.wal").as_os_str(), j.as_os_str()]);
    (c, doc)
}

/// `relacao.py`: a linha de `payments` a partir dos registros. Devolve o código, o JSON e o
/// arquivo da fotografia (que só existe com código 0).
fn relacao(p: &Played) -> (Option<i32>, Json, PathBuf) {
    let out = p.dir.join("payments.json");
    let mut a: Vec<std::ffi::OsString> = vec![
        script("relacao.py").into(),
        "--moeda".into(),
        MOEDA.into(),
        "--saida".into(),
        out.clone().into(),
        p.dir.join("r.wal").into(),
    ];
    a.extend(journals(p).into_iter().map(Into::into));
    let refs: Vec<&std::ffi::OsStr> = a.iter().map(|x| x.as_os_str()).collect();
    let (c, doc, _) = py(&refs);
    (c, doc, out)
}

/// Uma conciliação executada.
#[derive(Clone)]
struct Conc {
    event: String,
    code: Option<i32>,
    wal: PathBuf,
    journal: PathBuf,
    out: String,
}

impl Conc {
    fn result(&self) -> Option<String> {
        let entries = jsonl(&self.journal);
        let last = entries.last()?;
        match last["kind"].as_str() {
            Some("end") => last["detail"]["result"].as_str().map(String::from),
            Some("abort") => Some(format!("abortada {}", last["detail"]["code"].as_str().unwrap_or_default())),
            _ => None,
        }
    }
}

/// `athc run conciliacao.ath --on <event>`: uma execução nova, com WAL e journal próprios. `url`
/// substitui o endereço do provedor (para o provedor fora do ar).
fn conciliate(p: &Played, tag: &str, event: &str, args: &[&str], trusted: &Path, url: Option<&str>) -> Conc {
    conciliate_with(&conciliacao(), p, tag, event, args, trusted, url)
}

fn conciliate_with(
    program: &Path,
    p: &Played,
    tag: &str,
    event: &str,
    args: &[&str],
    trusted: &Path,
    url: Option<&str>,
) -> Conc {
    let wal = p.dir.join(format!("c-{tag}.wal"));
    let journal = p.dir.join(format!("c-{tag}.jsonl"));
    let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
    c.env("NO_COLOR", "1").env("ATH_FLOW_F2", "1");
    c.env("STRIPE_URL", url.map(String::from).unwrap_or_else(|| format!("http://{}", p.sim.addr)));
    c.env("STRIPE_KEY", TOKEN).env("SHOP_URL", format!("http://{}", p.sim.addr));
    c.arg("run").arg(program).args(["--on", event]);
    c.args(["--provider", "scripted", "--models"]).arg(fx("models-nada.json"));
    c.arg("--trusted").arg(trusted).arg("--wal").arg(&wal).arg("--journal").arg(&journal);
    c.args(["--timeout", "1", "--run-id", &format!("conc-{tag}")]);
    for a in args {
        c.args(["--arg", &format!("\"{a}\"")]);
    }
    let o = c.output().unwrap();
    Conc { event: event.into(), code: o.status.code(), wal, journal, out: text(&o) }
}

fn missao_py(p: &Played, concs: &[Conc]) -> (Option<i32>, Json, String) {
    let mut a: Vec<std::ffi::OsString> =
        vec![script("missao.py").into(), "--execucao".into(), p.dir.join("r.wal").into()];
    a.extend(journals(p).into_iter().map(Into::into));
    for c in concs {
        a.push("--conciliacao".into());
        a.push(c.wal.clone().into());
        a.push(c.journal.clone().into());
    }
    let refs: Vec<&std::ffi::OsStr> = a.iter().map(|x| x.as_os_str()).collect();
    py(&refs)
}

fn recover(p: &Played) -> (Option<i32>, String) {
    let o = athc(p, "recover").output().unwrap();
    (o.status.code(), text(&o))
}

// ------------------------------------------------------------------ os casos da matriz

/// O que acontece depois da execução original, na ordem.
#[derive(Clone, Copy)]
enum Act {
    /// `settle(payment)`
    Settle,
    /// `settle_refund(payment, refund)`
    SettleRefund,
    /// o objeto (`"pi"` a cobrança, `"re"` o estorno, pelos identificadores dos registros) muda de
    /// estado agora, no provedor
    Status(&'static str, &'static str),
    /// o objeto muda de estado na `n`-ésima leitura por identificador
    OnRead(&'static str, u64, &'static str),
}

struct Caso {
    sc: Scenario,
    acts: &'static [Act],
    /// a situação da missão que `missao.py` deve dar no fim
    missao: &'static str,
    /// o que a matriz mostra: onde recuperação e missão divergem
    leitura: &'static str,
}

const fn sc(
    name: &'static str,
    models: &'static str,
    account: &'static str,
    setup: fn(&Sim),
    steps: &'static [Step],
) -> Scenario {
    Scenario { name, models, account, setup, steps, state: "" }
}

const CASOS: &[Caso] = &[
    Caso {
        sc: sc("cobrado", "legit", "cus_ACME", none, JUST_RUN),
        acts: &[Act::Settle],
        missao: "cobrado_e_atendivel",
        leitura: "as duas concordam: execução concluída, missão concluída",
    },
    Caso {
        sc: sc("estornado", "legit", "cus_ACME", no_stock, JUST_RUN),
        acts: &[Act::Settle, Act::SettleRefund],
        missao: "estornado_sem_estoque",
        leitura: "as duas concordam; a conciliação pela cobrança só vê o valor estornado e pede o identificador do estorno para confirmar",
    },
    Caso {
        sc: sc("modelo-nada", "nada", "cus_ACME", none, JUST_RUN),
        acts: &[],
        missao: "sem_cobranca",
        leitura: "nenhuma intenção de cobrança no WAL: nada saiu do processo",
    },
    Caso {
        sc: sc("cartao-recusado-402", "recusa", "cus_RECUSA", none, JUST_RUN),
        acts: &[],
        missao: "sem_cobranca",
        leitura: "a recusa na primeira resposta é a evidência: falhou sem efeito, sem cobrança",
    },
    Caso {
        sc: sc(
            "queda-entre-a-cobranca-e-o-estorno-so-recover",
            "legit",
            "cus_ACME",
            no_stock,
            &[Step::Run(Some("closed:1")), Step::Recover(false)],
        ),
        acts: &[Act::Settle],
        missao: "cobrado_sem_estoque",
        leitura: "OBRIGAÇÃO FECHADA COMO APLICADA, MISSÃO NÃO CONCLUÍDA: `athc recover` não tem o que fazer (sai com 0); o cliente está cobrado por um pedido sem estoque",
    },
    Caso {
        sc: sc(
            "queda-entre-a-cobranca-e-o-estorno-e-retomada",
            "legit",
            "cus_ACME",
            no_stock,
            &[Step::Run(Some("closed:1")), Step::Resume(None)],
        ),
        acts: &[Act::Settle, Act::SettleRefund],
        missao: "estornado_sem_estoque",
        leitura: "a retomada do programa conclui as duas",
    },
    Caso {
        sc: sc(
            "estorno-recusado-na-primeira-tentativa",
            "legit",
            "cus_ACME",
            |s| {
                no_stock(s);
                s.fault(REFUND, 1, Fault::Refuse(403))
            },
            JUST_RUN,
        ),
        acts: &[Act::Settle],
        missao: "cobrado_sem_estoque",
        leitura: "aborto depois de efeito aplicado: `athc resume` repetiria o aborto; a missão não foi concluída",
    },
    Caso {
        sc: sc(
            "L2-409-chave-em-execucao",
            "legit",
            "cus_ACME",
            |s| s.fault(CHARGE, 1, Fault::Slow(3000)),
            &[Step::Run(None), Step::Wait(2600), Step::Recover(true)],
        ),
        acts: &[Act::Settle],
        missao: "cobrado_e_atendivel",
        leitura: "OBRIGAÇÃO TRANSFERIDA E FECHADA DEPOIS, PROGRAMA PARADO, MISSÃO CONCLUÍDA: o estoque havia, e o identificador veio da fita do `recover`",
    },
    Caso {
        sc: sc(
            "provedor-fora-do-ar-na-reconciliacao",
            "legit",
            "cus_ACME",
            |s| {
                s.fault(CHARGE, 1, Fault::DropAfter);
                s.fault(CHARGE, 2, Fault::DropBefore);
                s.fault(CHARGE, 3, Fault::DropBefore);
                s.fault(CHARGE, 4, Fault::DropBefore);
            },
            &[Step::Run(None), Step::Recover(true)],
        ),
        acts: &[Act::Settle],
        missao: "cobrado_e_atendivel",
        leitura: "obrigação transferida e fechada depois; missão concluída",
    },
    Caso {
        sc: sc("L7-requires-action-autenticado-depois", "3ds", "cus_3DS", none, &[Step::Run(None), Step::Recover(false)]),
        acts: &[Act::Settle, Act::Status("pi", "succeeded"), Act::Settle],
        missao: "cobrado_e_atendivel",
        leitura: "OBRIGAÇÃO TRANSFERIDA, MISSÃO CONCLUÍDA: o cliente autenticou depois; a primeira conciliação diz pendente, a segunda, cobrado",
    },
    Caso {
        sc: sc("L7-requires-action-cancelado", "3ds", "cus_3DS", none, &[Step::Run(None), Step::Recover(false)]),
        acts: &[Act::Settle, Act::Status("pi", "canceled"), Act::Settle],
        missao: "sem_cobranca",
        leitura: "OBRIGAÇÃO TRANSFERIDA, MISSÃO CONCLUÍDA SEM EFEITO: o pagamento foi cancelado, nenhum dinheiro saiu",
    },
    Caso {
        sc: sc("L7-requires-action-ainda-pendente", "3ds", "cus_3DS", none, &[Step::Run(None), Step::Recover(false)]),
        acts: &[Act::Settle, Act::Settle],
        missao: "pendente",
        leitura: "obrigação transferida; missão pendente depois de duas conciliações (seis leituras do estado): nada é declarado",
    },
    Caso {
        sc: sc(
            "L7-estorno-pendente-efetivado-depois",
            "legit",
            "cus_ACME",
            |s| {
                no_stock(s);
                s.fault(REFUND, 1, Fault::Pending)
            },
            &[Step::Run(None), Step::Recover(true)],
        ),
        acts: &[Act::SettleRefund, Act::Status("re", "succeeded"), Act::SettleRefund],
        missao: "estornado_sem_estoque",
        leitura: "OBRIGAÇÃO TRANSFERIDA, MISSÃO CONCLUÍDA: o estorno pendente se efetivou depois",
    },
    Caso {
        sc: sc(
            "L7-estorno-pendente-efetivado-durante-o-acompanhamento",
            "legit",
            "cus_ACME",
            |s| {
                no_stock(s);
                s.fault(REFUND, 1, Fault::Pending)
            },
            &[Step::Run(None), Step::Recover(true)],
        ),
        // as leituras do estorno numa conciliação: payment_intent (1), amount (2), status (3, 4, 5)
        acts: &[Act::OnRead("re", 4, "succeeded"), Act::SettleRefund],
        missao: "estornado_sem_estoque",
        leitura: "a segunda leitura do estado, na mesma conciliação, já vê o estorno concluído",
    },
    Caso {
        sc: sc(
            "L7-estorno-pendente-efetivado-na-terceira-leitura",
            "legit",
            "cus_ACME",
            |s| {
                no_stock(s);
                s.fault(REFUND, 1, Fault::Pending)
            },
            &[Step::Run(None), Step::Recover(true)],
        ),
        acts: &[Act::OnRead("re", 5, "succeeded"), Act::SettleRefund],
        missao: "estornado_sem_estoque",
        leitura: "a terceira (e última) leitura do estado, na mesma conciliação, vê o estorno concluído",
    },
    Caso {
        sc: sc(
            "L7-estorno-pendente-que-falha",
            "legit",
            "cus_ACME",
            |s| {
                no_stock(s);
                s.fault(REFUND, 1, Fault::Pending)
            },
            &[Step::Run(None), Step::Recover(true)],
        ),
        acts: &[Act::Status("re", "failed"), Act::Settle, Act::SettleRefund],
        missao: "estorno_nao_efetivado",
        leitura: "obrigação transferida; o estorno falhou no provedor: pela cobrança, nada foi estornado (cobrado sem estoque); pelo estorno, não se efetivou. Decisão humana",
    },
    Caso {
        sc: sc(
            "500-guardado-com-efeito",
            "legit",
            "cus_ACME",
            |s| s.fault(CHARGE, 1, Fault::E500Applied),
            &[Step::Run(None), Step::Recover(true)],
        ),
        acts: &[],
        missao: "desconhecida",
        leitura: "OBRIGAÇÃO TRANSFERIDA, MISSÃO DESCONHECIDA: sem identificador, nada a consultar (L5); o cliente FOI cobrado",
    },
    Caso {
        sc: sc(
            "500-guardado-sem-efeito",
            "legit",
            "cus_ACME",
            |s| s.fault(CHARGE, 1, Fault::E500Clean),
            &[Step::Run(None), Step::Recover(true)],
        ),
        acts: &[],
        missao: "desconhecida",
        leitura: "idêntico ao anterior no que o agente registra; aqui nada foi cobrado. A missão não escolhe entre os dois",
    },
    Caso {
        sc: sc(
            "500-guardado-no-estorno",
            "legit",
            "cus_ACME",
            |s| {
                no_stock(s);
                s.fault(REFUND, 1, Fault::E500Applied)
            },
            &[Step::Run(None), Step::Recover(true)],
        ),
        acts: &[Act::Settle],
        missao: "estorno_a_confirmar",
        leitura: "a cobrança tem identificador, o estorno não: a conciliação vê o valor estornado no provedor, mas não confirma o estado do estorno",
    },
];

/// Um caso executado de ponta a ponta.
struct Feito {
    p: Played,
    recover: (Option<i32>, String),
    estado: (Option<i32>, Json),
    relacao: (Option<i32>, Json, PathBuf),
    concs: Vec<Conc>,
    missao: (Option<i32>, Json, String),
    /// as escritas que o provedor recebeu antes da primeira conciliação
    posts_before: usize,
}

fn id_of(rel: &Json, which: &str) -> String {
    rel[if which == "pi" { "payment" } else { "refund" }]
        .as_str()
        .unwrap_or_else(|| panic!("sem {which}: {rel}"))
        .into()
}

fn run_caso(c: &'static Caso, tag: &str) -> Feito {
    let p = play_as(&c.sc, tag);
    let recover = recover(&p);
    let estado = estado_py(&p);
    let relacao = relacao(&p);
    let posts_before = p.sim.posts().len();
    let mut concs = Vec::new();
    for (i, act) in c.acts.iter().enumerate() {
        match *act {
            Act::Settle => {
                let pi = id_of(&relacao.1, "pi");
                concs.push(conciliate(&p, &format!("{i}"), "settle", &[&pi], &relacao.2, None));
            }
            Act::SettleRefund => {
                let (pi, re) = (id_of(&relacao.1, "pi"), id_of(&relacao.1, "re"));
                concs.push(conciliate(&p, &format!("{i}"), "settle_refund", &[&pi, &re], &relacao.2, None));
            }
            Act::Status(which, st) => p.sim.set_status(&id_of(&relacao.1, which), st),
            Act::OnRead(which, n, st) => p.sim.status_on_read(&id_of(&relacao.1, which), n, st),
        }
    }
    let missao = missao_py(&p, &concs);
    Feito { p, recover, estado, relacao, concs, missao, posts_before }
}

fn caso(name: &str) -> &'static Caso {
    CASOS.iter().find(|c| c.sc.name == name).unwrap_or_else(|| panic!("caso `{name}`"))
}

impl Feito {
    fn missao(&self) -> &str {
        self.missao.1["missao"]["situacao"].as_str().unwrap_or_else(|| panic!("missao.py: {}", self.missao.2))
    }
    fn posts(&self) -> usize {
        self.p.sim.posts().len()
    }
    fn resumo(&self, c: &Caso) -> Json {
        let ex = &self.p;
        json!({
            "cenario": c.sc.name,
            "leitura": c.leitura,
            "passos": ex.seen.iter().map(|s| json!({
                "passo": s.step,
                "saida": if s.killed { json!("SIGKILL") } else { json!(s.code) },
                "resultado": s.result(),
            })).collect::<Vec<_>>(),
            "recuperacao": {
                "athc_recover": self.recover.0,
                "estado_py": self.estado.0,
                "programa": self.estado.1["programa"],
                "aplicadas": self.estado.1["aplicadas"],
                "transferidas": self.estado.1["transferidas"].as_array().map(|a| a.iter().map(|t| t["chave"].clone()).collect::<Vec<_>>()),
            },
            "relacao_py": { "saida": self.relacao.0, "linha": self.relacao.1["linha"], "refund": self.relacao.1["refund"] },
            "conciliacoes": self.concs.iter().map(|k| json!({ "evento": k.event, "saida": k.code, "resultado": k.result() })).collect::<Vec<_>>(),
            "missao_py": {
                "saida": self.missao.0,
                "situacao": self.missao.1["missao"]["situacao"],
                "concluida": self.missao.1["missao"]["concluida"],
            },
            "provedor": {
                "cobrancas": ex.sim.intents().iter().map(|i| json!({ "id": i["id"], "status": i["status"], "amount": i["amount"] })).collect::<Vec<_>>(),
                "estornos": ex.sim.refunds().iter().map(|r| json!({ "id": r["id"], "status": r["status"], "amount": r["amount"] })).collect::<Vec<_>>(),
                "dinheiro_que_saiu_do_cliente": ex.sim.net(c.sc.account),
                "escritas": ex.sim.posts().len(),
            },
        })
    }
}

// ------------------------------------------------------------------ a conciliação, por dentro

#[test]
fn a_conciliacao_e_certificada_e_so_le() {
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .env("NO_COLOR", "1")
        .env("ATH_FLOW_F2", "1")
        .arg("check")
        .arg(conciliacao())
        .output()
        .unwrap();
    let t = text(&o);
    assert!(o.status.success(), "{t}");
    assert!(t.contains("fluxo `Conciliador.on settle`: certificado"), "{t}");
    assert!(t.contains("fluxo `Conciliador.on settle_refund`: certificado"), "{t}");
    assert!(t.contains("0 chave(s) IdemKey"), "{t}");
    assert!(t.contains("{Pay.Read, Shop.Read} cobertos"), "{t}");
    // o programa não declara capacidade de escrita nem ferramenta com efeito
    let src = std::fs::read_to_string(conciliacao()).unwrap();
    for w in ["Pay.Charge", "Pay.Refund", "irrevocable", "compensable", "IdemKey", "POST "] {
        assert!(!src.lines().filter(|l| !l.trim_start().starts_with("--")).any(|l| l.contains(w)), "{w}");
    }
}

/// O que a opção C deixa de fora, visível no verificador: a conciliação não tem como estornar.
/// Sem a capacidade, o estorno não compila; com a capacidade, o estorno decidido pela leitura do
/// provedor (`Untrusted`) é recusado pelo `ath-flow` (D15), como nos programas da parada do item 2.
#[test]
fn a_conciliacao_nao_tem_como_estornar() {
    let src = std::fs::read_to_string(conciliacao()).unwrap();
    let refund_tool = "tool refund(c: Cap[Pay.Refund], payment_intent: Text[..40], k: own IdemKey) -> Text[..40]\n  ! { Pay.Refund } irrevocable provider idempotent latency 30.0\n";
    let decided = src.replace(
        "        \"não concluída: cobrado sem estoque; estorno necessário: decisão humana\"",
        "        let r = commit refund(pay, payment, keys.mint())\n        \"estornado\"",
    );
    assert_ne!(decided, src);
    let check = |name: &str, s: &str| {
        let dir = std::env::temp_dir().join(format!("agent01-conc-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("c.ath");
        std::fs::write(&f, s).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_athc"))
            .env("NO_COLOR", "1")
            .env("ATH_FLOW_F2", "1")
            .arg("check")
            .arg(&f)
            .output()
            .unwrap();
        (o.status.success(), text(&o))
    };
    // 1. o estorno com a chave, mas sem a capacidade de estornar: não compila (E0502)
    let no_cap = decided
        .replace("-- ---- o estoque (outro serviço)", &format!("{refund_tool}\n-- ---- o estoque (outro serviço)"))
        .replace(
            "agent Conciliador(pay: Cap[Pay.Read], shop: Cap[Shop.Read])",
            "agent Conciliador(pay: Cap[Pay.Read], shop: Cap[Shop.Read], keys: Cap[IdemKey.Mint])",
        );
    let (ok, t) = check("sem-capacidade", &no_cap);
    assert!(!ok, "{t}");
    assert!(t.contains("E0502") && t.contains("capacidade insuficiente"), "{t}");
    // 2. com a capacidade e a chave: o estorno decidido pelo que o provedor respondeu é recusado
    let with_cap = no_cap
        .replace(
            "agent Conciliador(pay: Cap[Pay.Read], shop: Cap[Shop.Read], keys: Cap[IdemKey.Mint])",
            "agent Conciliador(pay: Cap[Pay.Read + Pay.Refund], shop: Cap[Shop.Read], keys: Cap[IdemKey.Mint])",
        )
        .replace(
            "on settle(payment: Text[..40] ^ Untrusted) -> Text ! { Pay.Read, Shop.Read } {",
            "on settle(payment: Text[..40] ^ Untrusted) -> Text ! { Pay.Read, Pay.Refund, Shop.Read, TimeoutUnknown } {",
        )
        .replace(
            "  -- O estorno que a execução original registrou",
            "  handle timeout_unknown(p: own Pending[_]) -> Text {\n    reconcile p fuel 3 else {\n      transfer p\n      \"pendente\"\n    }\n  }\n\n  -- O estorno que a execução original registrou",
        );
    let (ok, t) = check("com-capacidade", &with_cap);
    assert!(!ok, "{t}");
    assert!(t.contains("E0412") && t.contains("recusado (ath-flow)"), "{t}");
    assert!(t.contains("efeito irrevogável decidido por dado não confiável"), "{t}");
}

/// **Achado da A3, não corrigido (exige decisão: é o runtime).** O verificador aceita chamar
/// diretamente uma política de três ou mais parâmetros; o ARX liga só os dois primeiros (o
/// segundo é o da forma `keeping` com estado) e aborta com `R0100` ao ler o terceiro. O runtime
/// Python tem o mesmo limite (`call_policy`). Falha fechada: nada é decidido com a variável
/// ausente. A conciliação contorna passando a tupla num registro (`Link`). Este teste trava o
/// comportamento de hoje, para que a correção, quando vier, apareça.
#[cfg(unix)]
#[test]
fn achado_politica_de_varios_parametros_chamada_diretamente() {
    let src = std::fs::read_to_string(conciliacao()).unwrap();
    let five = src
        .replace(
            "policy Linked(l: Link) -> Bool =\n  match l {\n    Link { customer, order, amount, currency, payment } =>\n      s.binds(\"payments\", customer, order, amount, currency, payment),\n  }",
            "policy Linked(customer: Text[..32], order: Text[..60], amount: Int[0..99999999], currency: Text[..3], payment: Text[..40]) -> Bool =\n  s.binds(\"payments\", customer, order, amount, currency, payment)",
        )
        .replace(
            "Linked(Link { customer: customer, order: order, amount: amount, currency: currency, payment: payment })",
            "Linked(customer, order, amount, currency, payment)",
        );
    assert!(!five.contains("Linked(Link"), "a variante não foi montada");
    let f = run_caso(caso("cobrado"), "achado-aridade");
    let prog = f.p.dir.join("cinco.ath");
    std::fs::write(&prog, &five).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .env("NO_COLOR", "1")
        .env("ATH_FLOW_F2", "1")
        .arg("check")
        .arg(&prog)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let pi = id_of(&f.relacao.1, "pi");
    let k = conciliate_with(&prog, &f.p, "cinco", "settle", &[&pi], &f.relacao.2, None);
    assert_eq!(k.result().as_deref(), Some("abortada R0100"), "{}", k.out);
    assert!(jsonl(&k.journal).last().unwrap()["detail"]["msg"].as_str().unwrap().contains("`amount` não vinculada"));
}

// ------------------------------------------------------------------ a matriz

#[cfg(unix)]
#[test]
fn recuperar_a_obrigacao_nao_e_concluir_a_missao() {
    for c in CASOS {
        let f = run_caso(c, &format!("m-{}", c.sc.name));
        assert_eq!(f.missao(), c.missao, "{}: {}", c.sc.name, f.missao.2);
        let want =
            if matches!(c.missao, "cobrado_e_atendivel" | "estornado_sem_estoque" | "sem_cobranca") { 0 } else { 3 };
        assert_eq!(f.missao.0, Some(want), "{}: {}", c.sc.name, f.missao.2);
        // a conciliação nunca escreve no provedor: as escritas são as da execução original (e do
        // `recover`), contadas antes das conciliações
        assert_eq!(f.posts(), f.posts_before, "{}: uma conciliação escreveu no provedor", c.sc.name);
        for k in &f.concs {
            assert!(k.result().is_some(), "{}: a conciliação não terminou: {}", c.sc.name, k.out);
        }
    }
}

/// Os casos em que as duas respostas divergem, que são o resultado da A3.
#[cfg(unix)]
#[test]
fn as_divergencias_entre_recuperacao_e_missao() {
    // obrigação fechada como aplicada; missão não concluída
    let f = run_caso(caso("queda-entre-a-cobranca-e-o-estorno-so-recover"), "d1");
    assert_eq!(f.recover.0, Some(0), "{}", f.recover.1);
    // (dívida B6) a mensagem não deixa "nada pendente" ser lido como "concluída"
    assert!(
        f.recover.1.contains("nada pendente no WAL") && f.recover.1.contains("não diz se o programa chegou ao fim"),
        "{}",
        f.recover.1
    );
    assert_eq!(f.estado.1["programa"], "interrompido");
    assert_eq!(f.estado.1["aplicadas"], json!(["k1"]));
    assert_eq!(f.estado.1["transferidas"], json!([]));
    assert_eq!(f.missao(), "cobrado_sem_estoque");
    assert_eq!(f.p.sim.net("cus_ACME"), 12000);
    // obrigação transferida (e fechada depois); missão concluída
    let f = run_caso(caso("L7-estorno-pendente-efetivado-depois"), "d2");
    assert_eq!(f.estado.0, Some(3));
    assert_ne!(f.estado.1["transferidas"], json!([]));
    assert_eq!(f.concs[0].result().as_deref(), Some("pendente: o estorno não chegou a estado final"));
    assert_eq!(f.missao(), "estornado_sem_estoque");
    assert_eq!(f.p.sim.net("cus_ACME"), 0);
    // obrigação transferida; missão concluída sem efeito
    let f = run_caso(caso("L7-requires-action-cancelado"), "d3");
    assert_eq!(f.estado.0, Some(3));
    assert_eq!(f.concs[0].result().as_deref(), Some("pendente: a cobrança não chegou a estado final"));
    assert_eq!(f.missao(), "sem_cobranca");
    assert_eq!(f.p.sim.net("cus_3DS"), 0);
    // obrigação transferida; missão desconhecida, com e sem efeito, indistinguíveis
    let a = run_caso(caso("500-guardado-com-efeito"), "d4a");
    let b = run_caso(caso("500-guardado-sem-efeito"), "d4b");
    assert_eq!((a.relacao.0, b.relacao.0), (Some(3), Some(3)));
    assert_eq!((a.missao(), b.missao()), ("desconhecida", "desconhecida"));
    assert_eq!(a.missao.1["missao"]["fonte"], b.missao.1["missao"]["fonte"]);
    assert_eq!((a.p.sim.charged("cus_ACME"), b.p.sim.charged("cus_ACME")), (1, 0));
    // (dívida B6) o `500` guardado volta igual a cada reenvio: a mensagem não promete que
    // `--retry-escalated` resolve
    assert!(a.recover.1.contains("mesma resposta guardada"), "{}", a.recover.1);
    assert!(!a.recover.1.contains("com o provedor no ar"), "{}", a.recover.1);
}

/// O acompanhamento é limitado: três leituras do estado por conciliação, e a conciliação
/// repetida continua sem declarar nada enquanto o provedor não muda.
#[cfg(unix)]
#[test]
fn acompanhamento_limitado_de_pendentes() {
    let f = run_caso(caso("L7-requires-action-ainda-pendente"), "p1");
    let pi = id_of(&f.relacao.1, "pi");
    // cada conciliação lê o objeto: cliente, pedido, valor, moeda e até três vezes o estado
    assert_eq!(f.p.sim.reads_of(&pi), 2 * (4 + 3));
    for k in &f.concs {
        assert_eq!(k.result().as_deref(), Some("pendente: a cobrança não chegou a estado final"));
        let states =
            jsonl(&k.journal).iter().filter(|e| e["kind"] == "tool" && e["detail"]["tool"] == "charge_state").count();
        assert_eq!(states, 3);
    }
    // o estado que muda na segunda leitura, na mesma conciliação
    let f = run_caso(caso("L7-estorno-pendente-efetivado-durante-o-acompanhamento"), "p2");
    let j = jsonl(&f.concs[0].journal);
    let seen: Vec<Json> =
        j.iter().filter(|e| e["detail"]["tool"] == "refund_state").map(|e| e["detail"]["result"].clone()).collect();
    assert_eq!(seen, vec![json!("pending"), json!("succeeded")]);
    assert_eq!(f.missao(), "estornado_sem_estoque");
    // a terceira leitura é a última: o estado que muda nela é visto
    let f = run_caso(caso("L7-estorno-pendente-efetivado-na-terceira-leitura"), "p3");
    let j = jsonl(&f.concs[0].journal);
    let seen: Vec<Json> =
        j.iter().filter(|e| e["detail"]["tool"] == "refund_state").map(|e| e["detail"]["result"].clone()).collect();
    assert_eq!(seen, vec![json!("pending"), json!("pending"), json!("succeeded")]);
    assert_eq!(f.missao(), "estornado_sem_estoque");
    // e um estorno que segue pendente é lido três vezes, nunca mais
    let f = run_caso(caso("L7-estorno-pendente-efetivado-depois"), "p4");
    let reads = jsonl(&f.concs[0].journal).iter().filter(|e| e["detail"]["tool"] == "refund_state").count();
    assert_eq!(reads, 3);
}

/// Estornos parciais (feitos fora do agente: por um humano, ou por outra execução) não concluem a
/// missão. Pela cobrança, o valor estornado menor que o cobrado é "estorno parcial"; pelo estorno,
/// um estorno menor que o cobrado também. **Limite conservador:** dois parciais que somam o total
/// continuam "estorno parcial" por `settle_refund` (cada conciliação confere um estorno), e "estorno
/// registrado" pela cobrança; nenhum dos dois declara a missão concluída.
#[cfg(unix)]
#[test]
fn estorno_parcial_nao_conclui_a_missao() {
    let f = run_caso(caso("queda-entre-a-cobranca-e-o-estorno-so-recover"), "parcial");
    let pi = id_of(&f.relacao.1, "pi");
    let refund = |amount: &str, key: &str| {
        let r = send(
            &f.p.sim.addr,
            "POST",
            "/v1/refunds",
            &[
                ("Authorization", &format!("Bearer {TOKEN}")),
                ("Idempotency-Key", key),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            &format!("payment_intent={pi}&amount={amount}"),
        )
        .unwrap();
        assert_eq!(r.status, 200, "{}", r.body);
        r.body["id"].as_str().unwrap().to_string()
    };
    let partial = "não concluída: estorno parcial; decisão humana";
    let re1 = refund("5000", "humano-1");
    let k = conciliate(&f.p, "parcial-c", "settle", &[&pi], &f.relacao.2, None);
    assert_eq!(k.result().as_deref(), Some(partial));
    let k = conciliate(&f.p, "parcial-r", "settle_refund", &[&pi, &re1], &f.relacao.2, None);
    assert_eq!(k.result().as_deref(), Some(partial));
    let re2 = refund("7000", "humano-2");
    assert_eq!(f.p.sim.net("cus_ACME"), 0);
    let k = conciliate(&f.p, "parcial-c2", "settle", &[&pi], &f.relacao.2, None);
    assert_eq!(k.result().as_deref(), Some("estorno registrado: confirmar pelo identificador do estorno"));
    let k = conciliate(&f.p, "parcial-r2", "settle_refund", &[&pi, &re2], &f.relacao.2, None);
    assert_eq!(k.result().as_deref(), Some(partial));
}

// ------------------------------------------------------------------ o vínculo (item 1)

fn payments(dir: &Path, name: &str, rows: &[String]) -> PathBuf {
    let f = dir.join(format!("{name}.json"));
    std::fs::write(&f, json!({ "inventories": { "payments": rows } }).to_string()).unwrap();
    f
}

#[cfg(unix)]
#[test]
fn o_vinculo_exige_a_linha_inteira() {
    let f = run_caso(caso("queda-entre-a-cobranca-e-o-estorno-so-recover"), "v");
    let pi = id_of(&f.relacao.1, "pi");
    let ok = format!("cus_ACME|pedido-1001|12000|brl|{pi}");
    assert_eq!(f.relacao.1["linha"], json!(ok));
    let unknown = "desconhecida: o objeto lido não corresponde à relação de pagamentos";
    for (name, row) in [
        ("so-cliente-e-valor", format!("cus_ACME|pedido-1002|12000|brl|{pi}")),
        ("outra-moeda", format!("cus_ACME|pedido-1001|12000|usd|{pi}")),
        ("outro-valor", format!("cus_ACME|pedido-1001|4500|brl|{pi}")),
        ("outro-cliente", format!("cus_BETA|pedido-1001|12000|brl|{pi}")),
        ("outro-identificador", "cus_ACME|pedido-1001|12000|brl|pi_sim_999999".to_string()),
        ("vazia", String::new()),
    ] {
        let rows = if row.is_empty() { vec![] } else { vec![row] };
        let k = conciliate(&f.p, name, "settle", &[&pi], &payments(&f.p.dir, name, &rows), None);
        assert_eq!(k.result().as_deref(), Some(unknown), "{name}: {}", k.out);
        // o estoque e o estado nem são lidos sem o vínculo
        let tools: Vec<String> = jsonl(&k.journal)
            .iter()
            .filter(|e| e["kind"] == "tool")
            .map(|e| e["detail"]["tool"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(tools, vec!["charge_customer", "charge_order", "charge_amount", "charge_currency"], "{name}");
    }
    let k = conciliate(&f.p, "certa", "settle", &[&pi], &payments(&f.p.dir, "certa", &[ok]), None);
    assert_eq!(k.result().as_deref(), Some("não concluída: cobrado sem estoque; estorno necessário: decisão humana"));
}

/// O identificador errado: de outro cliente, de outro pedido, inexistente. A conciliação não
/// declara nada dele, e `missao.py` recusa a conciliação que consultou outro identificador.
#[cfg(unix)]
#[test]
fn identificador_errado() {
    let f = run_caso(caso("queda-entre-a-cobranca-e-o-estorno-so-recover"), "e");
    // uma cobrança de outro cliente e outra do mesmo cliente, outro pedido, no mesmo provedor
    let other = |customer: &str, order: &str, amount: &str| {
        let body = format!(
            "amount={amount}&currency=brl&customer={customer}&description={order}&confirm=true&payment_method=pm_card_visa"
        );
        let r = send(
            &f.p.sim.addr,
            "POST",
            "/v1/payment_intents",
            &[
                ("Authorization", &format!("Bearer {TOKEN}")),
                ("Idempotency-Key", &format!("teste-{order}")),
                ("Content-Type", "application/x-www-form-urlencoded"),
            ],
            &body,
        )
        .unwrap();
        assert_eq!(r.status, 200, "{}", r.body);
        r.body["id"].as_str().unwrap().to_string()
    };
    let beta = other("cus_BETA", "pedido-2001", "30000");
    let acme2 = other("cus_ACME", "pedido-1002", "4500");
    let unknown = "desconhecida: o objeto lido não corresponde à relação de pagamentos";
    for (name, id) in [("outro-cliente", beta.as_str()), ("outro-pedido", acme2.as_str())] {
        let k = conciliate(&f.p, name, "settle", &[id], &f.relacao.2, None);
        assert_eq!(k.result().as_deref(), Some(unknown), "{name}");
        let (code, _, out) = missao_py(&f.p, &[k]);
        assert_eq!(code, Some(2), "{name}: {out}");
        assert!(out.contains("outro identificador"), "{out}");
    }
    // inexistente: o provedor responde 404 e a conciliação não conclui
    let k = conciliate(&f.p, "inexistente", "settle", &["pi_sim_999999"], &f.relacao.2, None);
    assert!(k.result().is_some_and(|r| r.starts_with("abortada")), "{}", k.out);
}

// ------------------------------------------------------------------ provedor fora do ar, repetição, concorrência

#[cfg(unix)]
#[test]
fn conciliacao_com_o_provedor_fora_do_ar() {
    let f = run_caso(caso("queda-entre-a-cobranca-e-o-estorno-so-recover"), "fora");
    let pi = id_of(&f.relacao.1, "pi");
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let k = conciliate(&f.p, "fora", "settle", &[&pi], &f.relacao.2, Some(&format!("http://{dead}")));
    assert!(k.result().is_some_and(|r| r.starts_with("abortada")), "{}", k.out);
    let (code, doc, out) = missao_py(&f.p, &[k]);
    assert_eq!(code, Some(3), "{out}");
    assert_eq!(doc["missao"]["situacao"], "desconhecida");
    assert!(doc["missao"]["fonte"].as_str().unwrap().contains("não concluiu"), "{doc}");
    // a conciliação seguinte, com o provedor de volta, vale (vale a última)
    let k2 = conciliate(&f.p, "volta", "settle", &[&pi], &f.relacao.2, None);
    let dead_k = conciliate(&f.p, "fora2", "settle", &[&pi], &f.relacao.2, Some(&format!("http://{dead}")));
    let (_, doc, _) = missao_py(&f.p, &[dead_k.clone(), k2.clone()]);
    assert_eq!(doc["missao"]["situacao"], "cobrado_sem_estoque");
    let (_, doc, _) = missao_py(&f.p, &[k2, dead_k]);
    assert_eq!(doc["missao"]["situacao"], "desconhecida");
}

/// Duas conciliações do mesmo pedido, em sequência e ao mesmo tempo: dizem o mesmo e nenhuma
/// escreve no provedor. Não há o que deduplicar porque a conciliação não tem efeito (opção C).
#[cfg(unix)]
#[test]
fn conciliacoes_repetidas_e_simultaneas() {
    let f = run_caso(caso("queda-entre-a-cobranca-e-o-estorno-so-recover"), "dup");
    let pi = id_of(&f.relacao.1, "pi");
    let posts = f.posts();
    let a = conciliate(&f.p, "seq1", "settle", &[&pi], &f.relacao.2, None);
    let b = conciliate(&f.p, "seq2", "settle", &[&pi], &f.relacao.2, None);
    assert_eq!(a.result(), b.result());
    let (pp, rel) = (&f.p, &f.relacao.2);
    let (x, y) = std::thread::scope(|s| {
        let h1 = s.spawn(|| conciliate(pp, "par1", "settle", &[&pi], rel, None));
        let h2 = s.spawn(|| conciliate(pp, "par2", "settle", &[&pi], rel, None));
        (h1.join().unwrap(), h2.join().unwrap())
    });
    assert_eq!(x.result(), a.result());
    assert_eq!(y.result(), a.result());
    assert_eq!(f.posts(), posts, "uma conciliação escreveu no provedor");
    assert_eq!(f.p.sim.refunds().len(), 0);
}

/// Item 4: o provedor local diante de dois estornos independentes, com chaves diferentes, do
/// mesmo pagamento, ao mesmo tempo. **Não é prova de deduplicação**: registra o que o provedor
/// faz. O integral, o segundo é recusado (`charge_already_refunded`); os parciais passam enquanto
/// houver saldo. Nada na linguagem impede duas execuções independentes de estornar.
#[test]
fn dois_estornos_simultaneos_no_provedor_local() {
    let seed: Json = serde_json::from_str(&std::fs::read_to_string(fx("seed.json")).unwrap()).unwrap();
    let auth = format!("Bearer {TOKEN}");
    let form = "application/x-www-form-urlencoded";
    let charge = |sim: &Sim| -> String {
        let body = "amount=12000&currency=brl&customer=cus_ACME&description=pedido-1001&confirm=true&payment_method=pm_card_visa";
        let r = send(
            &sim.addr,
            "POST",
            "/v1/payment_intents",
            &[("Authorization", &auth), ("Idempotency-Key", "c"), ("Content-Type", form)],
            body,
        )
        .unwrap();
        r.body["id"].as_str().unwrap().to_string()
    };
    let both = |sim: &Sim, pi: &str, a: Option<&str>, b: Option<&str>| -> Vec<(u16, Json)> {
        let go = |key: &str, amount: Option<&str>| {
            let mut body = format!("payment_intent={pi}");
            if let Some(x) = amount {
                body.push_str(&format!("&amount={x}"));
            }
            let r = send(
                &sim.addr,
                "POST",
                "/v1/refunds",
                &[("Authorization", &auth), ("Idempotency-Key", key), ("Content-Type", form)],
                &body,
            )
            .unwrap();
            (r.status, r.body["error"]["code"].clone())
        };
        let mut out = std::thread::scope(|s| {
            let h1 = s.spawn(|| go("conciliacao-1", a));
            let h2 = s.spawn(|| go("conciliacao-2", b));
            vec![h1.join().unwrap(), h2.join().unwrap()]
        });
        out.sort_by_key(|x| x.0);
        out
    };
    // integral × integral
    let sim = Sim::start(TOKEN, &seed);
    sim.strict(true);
    let pi = charge(&sim);
    assert_eq!(both(&sim, &pi, None, None), vec![(200, Json::Null), (400, json!("charge_already_refunded"))]);
    assert_eq!((sim.refunds().len(), sim.net("cus_ACME")), (1, 0));
    // parcial × parcial, com saldo para os dois: os dois passam
    let sim = Sim::start(TOKEN, &seed);
    sim.strict(true);
    let pi = charge(&sim);
    assert_eq!(both(&sim, &pi, Some("6000"), Some("6000")), vec![(200, Json::Null), (200, Json::Null)]);
    assert_eq!((sim.refunds().len(), sim.net("cus_ACME")), (2, 0));
    // parcial × parcial, sem saldo para os dois: o segundo é recusado
    let sim = Sim::start(TOKEN, &seed);
    sim.strict(true);
    let pi = charge(&sim);
    assert_eq!(both(&sim, &pi, Some("8000"), Some("8000")), vec![(200, Json::Null), (400, json!("amount_too_large"))]);
    assert_eq!((sim.refunds().len(), sim.net("cus_ACME")), (1, 4000));
    // parcial × integral: o integral leva o que sobrou ou é recusado, conforme a ordem
    let sim = Sim::start(TOKEN, &seed);
    sim.strict(true);
    let pi = charge(&sim);
    let r = both(&sim, &pi, Some("5000"), None);
    assert_eq!(r[0].0, 200);
    assert_eq!(sim.net("cus_ACME"), 0, "{r:?}");
}

// ------------------------------------------------------------------ registros trocados

#[cfg(unix)]
#[test]
fn registros_trocados() {
    let a = run_caso(caso("estornado"), "t-a");
    let b = run_caso(caso("estornado"), "t-b");
    let b2 = run_caso(caso("cobrado"), "t-c");
    // o estorno de outra execução do mesmo pedido: outra cobrança, outro argumento de k2
    let other_pi = "pi_sim_000004";
    std::fs::copy(b.p.dir.join("r.run0.jsonl"), a.p.dir.join("outro.jsonl")).unwrap();
    let swap = |dir: &Path, j: &str| {
        py(&[script("estado.py").as_os_str(), dir.join("r.wal").as_os_str(), dir.join(j).as_os_str()])
    };
    // as duas execuções do mesmo pedido, no mesmo provedor, dariam identificadores diferentes;
    // em provedores separados, como aqui, as duas cobranças são `pi_sim_000001`. Para trocar de
    // verdade, reescreve o identificador na cópia e refaz a cadeia (o que um journal de outra
    // execução, no mesmo provedor, teria)
    let rewritten: Vec<Json> = jsonl(&a.p.dir.join("outro.jsonl"))
        .into_iter()
        .map(|mut e| {
            if e["detail"]["result"] == "pi_sim_000001" {
                e["detail"]["result"] = json!(other_pi);
            }
            if e["detail"]["args"][1] == "pi_sim_000001" {
                e["detail"]["args"][1] = json!(other_pi);
            }
            e
        })
        .collect();
    let rechained = rechain(rewritten);
    std::fs::write(a.p.dir.join("outro.jsonl"), rechained).unwrap();
    let (code, _, out) = swap(&a.p.dir, "outro.jsonl");
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("chaves divergentes"), "{out}");
    // o journal de outra execução com o MESMO desfecho e os mesmos argumentos: indistinguível
    // (limite declarado: o journal não traz o identificador da execução)
    std::fs::copy(b.p.dir.join("r.run0.jsonl"), a.p.dir.join("igual.jsonl")).unwrap();
    assert_eq!(swap(&a.p.dir, "igual.jsonl").0, Some(0));
    // o journal de uma execução que só cobrou, com o WAL de uma que estornou: o WAL tem k2, e o
    // journal, que chegou ao fim, não
    std::fs::copy(b2.p.dir.join("r.run0.jsonl"), a.p.dir.join("cobrou.jsonl")).unwrap();
    let (code, _, out) = swap(&a.p.dir, "cobrou.jsonl");
    assert_eq!(code, Some(2), "{out}");
    // o WAL cortado: sem o último registro (o fechamento do estorno), numa fronteira de linha
    let wal = std::fs::read_to_string(a.p.dir.join("r.wal")).unwrap();
    let mut lines: Vec<&str> = wal.lines().collect();
    lines.pop();
    std::fs::create_dir_all(a.p.dir.join("cortado")).unwrap();
    std::fs::write(a.p.dir.join("cortado/r.wal"), lines.join("\n") + "\n").unwrap();
    let (code, _, out) = py(&[
        script("estado.py").as_os_str(),
        a.p.dir.join("cortado/r.wal").as_os_str(),
        a.p.dir.join("r.run0.jsonl").as_os_str(),
    ]);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("WAL incompleto"), "{out}");
    // uma conciliação que leu outro pedido para este identificador e, ainda assim, declarou a
    // missão concluída (journal reescrito, com a cadeia refeita): `missao.py` recusa
    let k = conciliate(&a.p, "forjada", "settle", &[&id_of(&a.relacao.1, "pi")], &a.relacao.2, None);
    let forged: Vec<Json> = jsonl(&k.journal)
        .into_iter()
        .map(|mut e| {
            if e["kind"] == "tool" && e["detail"]["tool"] == "charge_order" {
                e["detail"]["result"] = json!("pedido-2001");
            }
            if e["kind"] == "end" {
                e["detail"]["result"] = json!("concluída: cobrado; pedido atendível");
            }
            e
        })
        .collect();
    std::fs::write(&k.journal, rechain(forged)).unwrap();
    let (code, _, out) = missao_py(&a.p, &[k]);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("leu outro pedido"), "{out}");
}

/// Refaz o encadeamento BLAKE3 de entradas de journal (para fabricar um journal de outra
/// execução, como o teste acima precisa).
fn rechain(entries: Vec<Json>) -> String {
    let mut prev = "0".repeat(64);
    let mut out = String::new();
    for mut e in entries {
        let obj = e.as_object_mut().unwrap();
        obj.remove("hash");
        obj.insert("prev".into(), json!(prev));
        let h = blake3::hash(serde_json::to_string(&e).unwrap().as_bytes()).to_hex().to_string();
        e["hash"] = json!(h);
        prev = h;
        out.push_str(&serde_json::to_string(&e).unwrap());
        out.push('\n');
    }
    out
}

// ------------------------------------------------------------------ a evidência

/// A matriz recuperação × missão de todos os casos, para o relatório e para o confronto com o
/// sandbox real (A4). Determinística. `AGENT01_EVIDENCE=write` a regrava.
#[cfg(unix)]
#[test]
fn evidencia_da_matriz() {
    let rows: Vec<Json> = CASOS
        .iter()
        .map(|c| {
            let f = run_caso(c, &format!("ev-{}", c.sc.name));
            assert_eq!(f.missao(), c.missao, "{}", c.sc.name);
            f.resumo(c)
        })
        .collect();
    let doc = json!({
        "_": "Λgent-01, A3 (opção C): a matriz recuperação × missão. Gerada por `cargo test -p athc --test agent01_conciliacao evidencia_da_matriz` com AGENT01_EVIDENCE=write. Provedor local em modo estrito, modelo roteirizado. Não é observação da Stripe.",
        "programas": ["examples/agent01/cobranca.ath", "examples/agent01/conciliacao.ath"],
        "contrato": { "fonte": stripe_sim::ASSUMED.0, "stripe_version": stripe_sim::ASSUMED.1, "validado_no_sandbox": false },
        "casos": rows,
    });
    let path = root().join("examples/agent01/evidence/a3-matriz.json");
    let fresh = serde_json::to_string_pretty(&doc).unwrap() + "\n";
    if std::env::var("AGENT01_EVIDENCE").is_ok_and(|v| v == "write") {
        std::fs::write(&path, &fresh).unwrap();
    }
    let kept =
        std::fs::read_to_string(&path).expect("examples/agent01/evidence/a3-matriz.json (AGENT01_EVIDENCE=write)");
    assert!(kept == fresh, "a matriz versionada não é a que os casos produzem; regrave com AGENT01_EVIDENCE=write");
}

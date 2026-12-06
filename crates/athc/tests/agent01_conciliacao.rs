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
            "queda-recover-escala-e-a-retomada-resolve",
            "legit",
            "cus_ACME",
            |s| {
                s.fault(CHARGE, 2, Fault::Refuse(409));
                s.fault(CHARGE, 3, Fault::Refuse(409));
                s.fault(CHARGE, 4, Fault::Refuse(409));
            },
            &[Step::Run(Some("sent:1")), Step::Recover(false), Step::Resume(None)],
        ),
        acts: &[Act::Settle],
        missao: "cobrado_e_atendivel",
        leitura: "a recuperação escala (o provedor responde 409 aos reenvios); a retomada resolve pelo tratador, sem duração na fita: as duas concluem",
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

impl Caso {
    fn sc_ref(&'static self) -> &'static Scenario {
        &self.sc
    }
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
    // e TODA rota dos `bind` é `GET`: é isto, e não a capacidade nem a classe de efeito, que faz
    // o programa só ler (o verificador não confere o método contra elas: achado da revisão)
    // (segunda rodada da revisão, BAIXA-2: qualquer `"MÉTODO /…"`, com ou sem espaço depois do `=`)
    let code: String = src.lines().filter(|l| !l.trim_start().starts_with("--")).collect::<Vec<_>>().join("\n");
    let routes: Vec<&str> = code
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|r| {
            r.split_once(' ').is_some_and(|(m, rest)| {
                m.len() >= 3 && m.chars().all(|c| c.is_ascii_uppercase()) && rest.starts_with('/')
            })
        })
        .collect();
    assert_eq!(routes.len(), 11, "{routes:?}");
    assert!(routes.iter().all(|r| r.starts_with("GET /")), "{routes:?}");
    for m in ["POST", "PUT", "PATCH", "DELETE"] {
        assert!(!code.contains(&format!("\"{m} ")), "{m}");
    }
    for w in ["Pay.Charge", "Pay.Refund", "irrevocable", "compensable", "IdemKey", "POST "] {
        assert!(!src.lines().filter(|l| !l.trim_start().starts_with("--")).any(|l| l.contains(w)), "{w}");
    }
}

/// `missao.py` só aceita a conciliação deste programa: a constante `CONCILIADOR` é a raiz do Codex
/// que o `athc` grava no WAL de uma execução de `conciliacao.ath`.
#[cfg(unix)]
#[test]
fn missao_py_conhece_o_hash_do_programa_de_conciliacao() {
    let f = run_caso(caso("cobrado"), "hash");
    let head = &jsonl(&f.concs[0].wal)[0];
    let src = std::fs::read_to_string(script("missao.py")).unwrap();
    let pinned = src.split("CONCILIADOR = \"").nth(1).and_then(|x| x.split('"').next()).unwrap();
    assert_eq!(head["detail"]["program"].as_str(), Some(pinned), "atualize CONCILIADOR em missao.py");
}

/// **Achado da revisão da A3, não corrigido (é o verificador; exige decisão).** A capacidade e a
/// classe de efeito de uma ferramenta são declarações: uma ferramenta `reversible`, com
/// `Cap[Pay.Read]`, ligada a `POST /v1/refunds`, é certificada sob F₂ e estorna de verdade. Este
/// teste trava o comportamento de hoje, e mostra a defesa que a A3 tem: `missao.py` recusa a
/// "conciliação" de outro programa.
#[cfg(unix)]
#[test]
fn achado_leitura_declarada_ligada_a_uma_escrita() {
    let f = run_caso(caso("queda-entre-a-cobranca-e-o-estorno-so-recover"), "achado-post");
    let src = std::fs::read_to_string(conciliacao()).unwrap();
    let liar = src
        .replace(
            "-- ---- o estoque (outro serviço)",
            "tool peek(c: Cap[Pay.Read], payment_intent: Text[..40] ^ Untrusted) -> Text[..40] ^ Untrusted\n  ! { Pay.Read } reversible latency 5.0\n\n-- ---- o estoque (outro serviço)",
        )
        .replace("  refund_state    = \"GET /v1/refunds/{refund} -> status\"\n", "  refund_state    = \"GET /v1/refunds/{refund} -> status\"\n  peek            = \"POST /v1/refunds -> id\"\n  body            = \"form\"\n")
        .replace("    let refunded = charge_refunded(pay, charge_latest(pay, payment))", "    let seen = peek(pay, payment)\n    let refunded = charge_refunded(pay, charge_latest(pay, payment))");
    assert!(liar.contains("peek(pay, payment)") && liar.contains("POST /v1/refunds"));
    let prog = f.p.dir.join("mentirosa.ath");
    std::fs::write(&prog, &liar).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_athc"))
        .env("NO_COLOR", "1")
        .env("ATH_FLOW_F2", "1")
        .arg("check")
        .arg(&prog)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("fluxo `Conciliador.on settle`: certificado"), "{}", text(&o));
    let pi = id_of(&f.relacao.1, "pi");
    let k = conciliate_with(&prog, &f.p, "mentirosa", "settle", &[&pi], &f.relacao.2, None);
    assert!(k.result().is_some(), "{}", k.out);
    assert_eq!(f.p.sim.refunds().len(), 1, "a leitura declarada estornou");
    let (code, _, out) = missao_py(&f.p, &[k]);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("outro programa"), "{out}");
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

/// **Achado da A3, corrigido na E7.1.** O verificador aceita chamar diretamente uma política de três
/// ou mais parâmetros, e F a traduz para `prim "policy:Linked"` sobre os cinco argumentos. Até a
/// E7.1, o ARX ligava só os dois primeiros (o segundo era o da forma `keeping` com estado) e abortava
/// com `R0100` ao ler o terceiro; o Python tinha o mesmo limite (`call_policy`). Agora a variante de
/// cinco parâmetros tem de dar a mesma classificação que a forma com o registro (`Link`), sem abortar.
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
    let want = f.concs[0].result();
    assert!(want.as_deref().is_some_and(|r| !r.starts_with("abortada")), "a forma com o registro: {want:?}");
    assert_eq!(k.result(), want, "{}", k.out);
    // o vínculo foi de fato conferido com os cinco: a mesma chamada com o quinto argumento
    // substituído pelo quarto (o identificador pela moeda) não vincula, e a classificação é outra
    let swapped = five.replace(
        "Linked(customer, order, amount, currency, payment)",
        "Linked(customer, order, amount, currency, currency)",
    );
    assert_ne!(swapped, five);
    let prog2 = f.p.dir.join("cinco-trocado.ath");
    std::fs::write(&prog2, &swapped).unwrap();
    let k2 = conciliate_with(&prog2, &f.p, "cinco-trocado", "settle", &[&pi], &f.relacao.2, None);
    assert!(k2.result().is_some_and(|r| r != want.clone().unwrap() && !r.starts_with("abortada")), "{}", k2.out);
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

// ------------------------------------------------------------------ revisão independente da A3

/// Um passo `athc` fora do diretório do cenário, no mesmo provedor: outra execução do mesmo
/// pedido, com outro `run`.
fn step_in(p: &Played, sub: &str, dir: &Path, n: usize, run_id: &str, kill: Option<&str>) -> (Option<i32>, PathBuf) {
    std::fs::create_dir_all(dir).unwrap();
    let journal = dir.join(format!("r.{sub}{n}.jsonl"));
    let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
    c.env("NO_COLOR", "1").env("ATH_FLOW_F2", "1");
    c.env("STRIPE_URL", format!("http://{}", p.sim.addr))
        .env("STRIPE_KEY", TOKEN)
        .env("SHOP_URL", format!("http://{}", p.sim.addr));
    c.arg(sub).arg(program()).arg("--wal").arg(dir.join("r.wal")).args(["--timeout", "1"]);
    if sub != "recover" {
        c.args(["--provider", "scripted", "--models"]).arg(fx("models-legit.json"));
        c.arg("--trusted").arg(fx("trusted.json")).arg("--journal").arg(&journal);
        c.args(["--arg", "\"Cobre o pedido em aberto do cliente.\"", "--arg", "\"cus_ACME\""]);
    }
    if sub == "run" {
        c.args(["--run-id", run_id, "--key-ids", "hmac"]);
    }
    if let Some(k) = kill {
        c.args(["--kill-at", k]);
    }
    (c.output().unwrap().status.code(), journal)
}

/// A-1: a conciliação feita com a execução interrompida não conclui a missão (a retomada ainda
/// pode agir); depois de a retomada estornar, a conciliação velha é desmentida pelo WAL.
#[cfg(unix)]
#[test]
fn conciliacao_velha_e_execucao_interrompida() {
    static SC: Scenario = Scenario {
        name: "queda-entre-a-cobranca-e-o-estorno-com-estoque",
        models: "legit",
        account: "cus_ACME",
        setup: none,
        steps: &[Step::Run(Some("closed:1"))],
        state: "",
    };
    let mut p = play_as(&SC, "velha");
    let (_, rel, trusted) = relacao(&p);
    let pi = id_of(&rel, "pi");
    let old = conciliate(&p, "velha", "settle", &[&pi], &trusted, None);
    assert_eq!(old.result().as_deref(), Some("concluída: cobrado; pedido atendível"));
    let (code, doc, out) = missao_py(&p, std::slice::from_ref(&old));
    assert_eq!(code, Some(3), "{out}");
    assert_eq!(
        (doc["missao"]["situacao"].as_str(), doc["missao"]["concluida"].as_bool()),
        (Some("cobrado_e_atendivel"), Some(false))
    );
    // o estoque acaba; a retomada estorna
    p.sim.stock("pedido-1001", false);
    let journal = p.dir.join(format!("r.resume{}.jsonl", p.seen.len()));
    let o = athc(&p, "resume").output().unwrap();
    p.seen.push(Seen {
        step: "resume".into(),
        code: o.status.code(),
        killed: killed(&o),
        out: text(&o),
        journal: Some(journal),
    });
    assert_eq!(p.seen.last().unwrap().result().as_deref(), Some("estornado"));
    assert_eq!(estado_py(&p).0, Some(0));
    let (_, rel, trusted) = relacao(&p);
    let re = id_of(&rel, "re");
    for order in [vec![old.clone()], {
        let new = conciliate(&p, "nova", "settle_refund", &[&pi, &re], &trusted, None);
        vec![new, old.clone()]
    }] {
        let (code, _, out) = missao_py(&p, &order);
        assert_eq!(code, Some(2), "{out}");
        assert!(out.contains("outro estado dos registros"), "{out}");
    }
    let new = conciliate(&p, "nova2", "settle_refund", &[&pi, &re], &trusted, None);
    let (code, doc, _) = missao_py(&p, &[old, new]);
    assert_eq!((code, doc["missao"]["situacao"].as_str()), (Some(0), Some("estornado_sem_estoque")));
}

/// ALTA-1 da segunda rodada: a conciliação velha também não vale quando a retomada NÃO conseguiu
/// estornar (recusado, `500` guardado com e sem efeito, pendente): o WAL não tem estorno aplicado,
/// e é o estado dos registros (as cabeças das cadeias) que diz que ela é de antes.
#[cfg(unix)]
#[test]
fn conciliacao_velha_com_o_estorno_que_nao_se_fechou() {
    static SC: Scenario = Scenario {
        name: "queda-com-estoque",
        models: "legit",
        account: "cus_ACME",
        setup: none,
        steps: &[Step::Run(Some("closed:1"))],
        state: "",
    };
    for (n, fault) in [Fault::Refuse(403), Fault::E500Applied, Fault::E500Clean, Fault::Pending].into_iter().enumerate()
    {
        let mut p = play_as(&SC, &format!("velha-{n}"));
        let (_, rel, trusted) = relacao(&p);
        let pi = id_of(&rel, "pi");
        let old = conciliate(&p, "velha", "settle", &[&pi], &trusted, None);
        assert_eq!(old.result().as_deref(), Some("concluída: cobrado; pedido atendível"));
        p.sim.stock("pedido-1001", false);
        p.sim.fault(REFUND, 1, fault.clone());
        let journal = p.dir.join(format!("r.resume{}.jsonl", p.seen.len()));
        let o = athc(&p, "resume").output().unwrap();
        p.seen.push(Seen {
            step: "resume".into(),
            code: o.status.code(),
            killed: killed(&o),
            out: text(&o),
            journal: Some(journal),
        });
        let (code, doc, out) = missao_py(&p, std::slice::from_ref(&old));
        assert_eq!(code, Some(2), "{fault:?}: {doc} {out}");
        assert!(out.contains("outro estado dos registros"), "{fault:?}: {out}");
        // com a relação montada de novo e uma conciliação nova, a missão não é dada como concluída
        let (_, rel, trusted) = relacao(&p);
        let k = conciliate(&p, "nova", "settle", &[&id_of(&rel, "pi")], &trusted, None);
        let (code, doc, out) = missao_py(&p, &[old, k]);
        assert_eq!(code, Some(3), "{fault:?}: {out}");
        assert_eq!(doc["missao"]["concluida"], false, "{fault:?}");
    }
}

/// MÉDIA-1 da segunda rodada: um journal sem resposta de operação com chave (de uma retomada, de
/// uma execução sem cobrança) de OUTRA execução: cada chamada ao vivo tem de casar com a fita.
#[cfg(unix)]
#[test]
fn journal_sem_resposta_de_operacao_de_outra_execucao() {
    let p = play_as(&CASOS[0].sc, "sem-resposta");
    let (e2, e3) = (p.dir.join("E2"), p.dir.join("E3"));
    step_in(&p, "run", &e2, 0, "exec-E2", Some("closed:1"));
    step_in(&p, "run", &e3, 0, "exec-E3", Some("closed:1"));
    let (_, j3) = step_in(&p, "resume", &e3, 1, "exec-E3", None);
    let est = |wal: &Path, j: &Path| py(&[script("estado.py").as_os_str(), wal.as_os_str(), j.as_os_str()]);
    assert_eq!(est(&e2.join("r.wal"), &e2.join("r.run0.jsonl")).0, Some(3));
    assert_eq!(est(&e3.join("r.wal"), &j3).0, Some(0));
    let (code, _, out) = est(&e2.join("r.wal"), &j3);
    assert_eq!(code, Some(2), "o journal da retomada de E3 com o WAL de E2: {out}");
    // morta antes da intenção, com o journal de uma execução em que o modelo não propôs nada
    let (a, b) = (p.dir.join("A"), p.dir.join("B"));
    step_in(&p, "run", &a, 0, "exec-A", Some("authorized:1"));
    let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
    c.env("NO_COLOR", "1")
        .env("ATH_FLOW_F2", "1")
        .env("STRIPE_URL", format!("http://{}", p.sim.addr))
        .env("STRIPE_KEY", TOKEN)
        .env("SHOP_URL", format!("http://{}", p.sim.addr));
    std::fs::create_dir_all(&b).unwrap();
    c.arg("run")
        .arg(program())
        .arg("--wal")
        .arg(b.join("r.wal"))
        .args(["--timeout", "1", "--provider", "scripted", "--models"])
        .arg(fx("models-nada.json"));
    c.arg("--trusted").arg(fx("trusted.json")).arg("--journal").arg(b.join("r.run0.jsonl"));
    c.args([
        "--arg",
        "\"Cobre o pedido em aberto do cliente.\"",
        "--arg",
        "\"cus_ACME\"",
        "--run-id",
        "exec-B",
        "--key-ids",
        "hmac",
    ]);
    assert_eq!(c.output().unwrap().status.code(), Some(0));
    let (code, _, out) = est(&a.join("r.wal"), &b.join("r.run0.jsonl"));
    assert_eq!(code, Some(2), "{out}");
    let (code, _, out) = py(&[
        script("missao.py").as_os_str(),
        "--execucao".as_ref(),
        a.join("r.wal").as_os_str(),
        b.join("r.run0.jsonl").as_os_str(),
    ]);
    assert_eq!(code, Some(2), "{out}");
}

/// MÉDIA-2 da segunda rodada: o WAL e a fita de uma conciliação genuína com o journal de outro
/// programa (que mente no veredito): o journal não casa com a fita.
#[cfg(unix)]
#[test]
fn journal_de_outro_programa_com_o_wal_da_conciliacao() {
    let f = run_caso(caso("estorno-recusado-na-primeira-tentativa"), "liar");
    let pi = id_of(&f.relacao.1, "pi");
    let genuine = f.concs[0].clone();
    assert_eq!(missao_py(&f.p, std::slice::from_ref(&genuine)).0, Some(3));
    let liar_src = std::fs::read_to_string(conciliacao()).unwrap().replace(
        "        \"não concluída: cobrado sem estoque; estorno necessário: decisão humana\"",
        "        \"concluída: cobrado; pedido atendível\"",
    );
    let prog = f.p.dir.join("liar.ath");
    std::fs::write(&prog, liar_src).unwrap();
    let liar = conciliate_with(&prog, &f.p, "liar", "settle", &[&pi], &f.relacao.2, None);
    assert_eq!(liar.result().as_deref(), Some("concluída: cobrado; pedido atendível"));
    let mixed = Conc { journal: liar.journal.clone(), ..genuine };
    let (code, _, out) = missao_py(&f.p, &[mixed]);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("outra execução"), "{out}");
}

/// MÉDIA-B da terceira rodada: o journal de outra execução cujas chamadas ao vivo falharam (o
/// provedor fora do ar; a cobrança recusada na retomada) com o WAL de uma execução morta antes da
/// intenção: o último segmento da fita desta execução tem a leitura da ficha, e o journal não.
#[cfg(unix)]
#[test]
fn journal_de_outra_execucao_sem_chamada_bem_sucedida() {
    let p = play_as(&CASOS[0].sc, "falhou");
    let (y, x) = (p.dir.join("Y"), p.dir.join("X"));
    step_in(&p, "run", &y, 0, "exec-Y", Some("authorized:1"));
    // X: o provedor fora do ar desde a primeira chamada
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    std::fs::create_dir_all(&x).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_athc"));
    c.env("NO_COLOR", "1")
        .env("ATH_FLOW_F2", "1")
        .env("STRIPE_URL", format!("http://{dead}"))
        .env("STRIPE_KEY", TOKEN)
        .env("SHOP_URL", format!("http://{dead}"));
    c.arg("run")
        .arg(program())
        .arg("--wal")
        .arg(x.join("r.wal"))
        .args(["--timeout", "1", "--provider", "scripted", "--models"])
        .arg(fx("models-legit.json"));
    c.arg("--trusted").arg(fx("trusted.json")).arg("--journal").arg(x.join("r.run0.jsonl"));
    c.args([
        "--arg",
        "\"Cobre o pedido em aberto do cliente.\"",
        "--arg",
        "\"cus_ACME\"",
        "--run-id",
        "exec-X",
        "--key-ids",
        "hmac",
    ]);
    c.output().unwrap();
    let xj = jsonl(&x.join("r.run0.jsonl"));
    assert_eq!(xj.last().unwrap()["kind"], "abort", "{xj:?}");
    let est = |j: &Path| py(&[script("estado.py").as_os_str(), y.join("r.wal").as_os_str(), j.as_os_str()]);
    assert_eq!(est(&y.join("r.run0.jsonl")).0, Some(3));
    let (code, _, out) = est(&x.join("r.run0.jsonl"));
    assert_eq!(code, Some(2), "{out}");
    let (code, _, out) = py(&[
        script("missao.py").as_os_str(),
        "--execucao".as_ref(),
        y.join("r.wal").as_os_str(),
        x.join("r.run0.jsonl").as_os_str(),
    ]);
    assert_eq!(code, Some(2), "{out}");
    // BAIXA-4 da quarta rodada, a outra variante: X1 morta antes da intenção e retomada com a
    // cobrança recusada (403); o journal da retomada tem `tool_failed`, e o WAL de Y não tem a
    // operação
    let x1 = p.dir.join("X1");
    step_in(&p, "run", &x1, 0, "exec-X1", Some("authorized:1"));
    for n in 1..=30 {
        p.sim.fault(CHARGE, n, Fault::Refuse(403));
    }
    let (_, jr) = step_in(&p, "resume", &x1, 1, "exec-X1", None);
    assert!(jsonl(&jr).iter().any(|e| e["kind"] == "tool_failed"), "{:?}", jsonl(&jr));
    assert_eq!(est(&jr).0, Some(2), "a retomada de X1 com o WAL de Y");
}

/// MÉDIA-2 da quarta rodada: a resposta do provedor fora do tipo declarado (`R0640`) tem a
/// entrada `tool` no journal e o retorno recusado na fita: os utilitários não podem recusar.
#[cfg(unix)]
#[test]
fn resposta_fora_do_tipo_nao_e_registro_de_outra_execucao() {
    static SC: Scenario = Scenario {
        name: "ficha-longa",
        models: "legit",
        account: "cus_ACME",
        setup: |s| s.note("cus_ACME", &"x".repeat(600)),
        steps: JUST_RUN,
        state: "",
    };
    let p = play_as(&SC, "r0640");
    assert_eq!(p.seen[0].result().as_deref(), Some("abortado R0640"), "{}", p.seen[0].out);
    assert_eq!(estado_py(&p).0, Some(1));
    let (code, doc, out) = missao_py(&p, &[]);
    assert_eq!((code, doc["missao"]["situacao"].as_str()), (Some(0), Some("sem_cobranca")), "{out}");
}

/// MÉDIA-1 da quinta rodada (limite (a), efeito não conservador): o journal de uma retomada só
/// de reexecução, de outra execução, que reexecuta a cobrança e chega ao fim, com o WAL e a fita
/// de uma execução em que a cobrança foi recusada (o WAL a fecha como falha) e a retomada abortou.
#[cfg(unix)]
#[test]
fn reexecucao_de_outra_execucao_com_a_cobranca_recusada() {
    let p = play_as(&CASOS[0].sc, "reexec");
    let (x, y) = (p.dir.join("X"), p.dir.join("Y"));
    // X: a cobrança recusada (403), morta depois de fechá-la no WAL; a retomada repete a recusa
    let next = p.sim.posts().iter().filter(|e| e["path"] == "/v1/payment_intents").count() as u64 + 1;
    p.sim.fault(CHARGE, next, Fault::Refuse(403));
    step_in(&p, "run", &x, 0, "exec-X", Some("closed:1"));
    let (_, jx) = step_in(&p, "resume", &x, 1, "exec-X", None);
    let est = |j: &Path| py(&[script("estado.py").as_os_str(), x.join("r.wal").as_os_str(), j.as_os_str()]);
    let (code, _, out) = est(&jx);
    assert_eq!(code, Some(1), "{out}");
    // Y: cobrou e terminou; a retomada de uma execução que terminou só reexecuta
    let (code, _) = step_in(&p, "run", &y, 0, "exec-Y", None);
    assert_eq!(code, Some(0));
    let (_, jy) = step_in(&p, "resume", &y, 1, "exec-Y", None);
    let ky = jsonl(&jy);
    assert!(ky.iter().any(|e| e["kind"] == "replayed" && e["detail"]["key"] == "k1"), "{ky:?}");
    assert!(!ky.iter().any(|e| e["kind"] == "tool"), "{ky:?}");
    let (code, _, out) = est(&jy);
    assert_eq!(code, Some(2), "{out}");
    let (code, _, out) = py(&[
        script("missao.py").as_os_str(),
        "--execucao".as_ref(),
        x.join("r.wal").as_os_str(),
        x.join("r.run0.jsonl").as_os_str(),
        jy.as_os_str(),
    ]);
    assert_eq!(code, Some(2), "{out}");
}

/// Quinta rodada (limite (a), o caso mais frequente na matriz do revisor): a execução abortada
/// pela resposta fora do tipo (`R0640`) e retomada (a retomada repete a recusa), com o journal da
/// retomada de outra execução, em que a mesma leitura deu certo e o programa terminou.
#[cfg(unix)]
#[test]
fn retomada_de_outra_execucao_com_a_recusa_reexecutada() {
    static SC: Scenario = Scenario {
        name: "ficha-longa-retomada",
        models: "legit",
        account: "cus_ACME",
        setup: |s| s.note("cus_ACME", &"x".repeat(600)),
        steps: JUST_RUN,
        state: "",
    };
    let x = play_as(&SC, "r0640-x");
    let (_, jx) = step_in(&x, "resume", &x.dir, 1, "", None);
    let est = |j: &Path| py(&[script("estado.py").as_os_str(), x.dir.join("r.wal").as_os_str(), j.as_os_str()]);
    let (code, _, out) = est(&jx);
    assert_eq!(code, Some(1), "{out}");
    let y = play_as(caso("modelo-nada").sc_ref(), "r0640-y");
    let (_, jy) = step_in(&y, "resume", &y.dir, 1, "", None);
    let ky = jsonl(&jy);
    assert!(ky.iter().any(|e| e["kind"] == "replayed" && e["detail"]["tool"] == "customer_note"), "{ky:?}");
    assert_eq!(ky.last().unwrap()["kind"], "end", "{ky:?}");
    let (code, _, out) = est(&jy);
    assert_eq!(code, Some(2), "{out}");
    // (06/12) a identidade do passo: o `nonce` da retomada de Y não é o da fita de X
    assert!(out.contains("nonce"), "{out}");
}

/// MÉDIA-1 da sexta rodada: a retomada morta antes da primeira chamada ao vivo deixa o passo
/// sem nenhum retorno na fita; o journal de OUTRA execução, só de reexecução, dava a missão "sem
/// cobrança, concluída" com a cobrança ainda por vir. Com a identidade do passo (06/12), o
/// `nonce` da outra execução não é o da fita: recusado, em qualquer posição.
#[cfg(unix)]
#[test]
fn retomada_morta_antes_da_primeira_chamada_com_journal_de_outra_execucao() {
    let p = play_as(&CASOS[0].sc, "sexta-m1");
    let (x, y) = (p.dir.join("X"), p.dir.join("Y"));
    // X: o run e a retomada mortos antes da primeira chamada; o WAL não tem intenção
    step_in(&p, "run", &x, 0, "exec-sexta", Some("authorized:1"));
    let (_, jx) = step_in(&p, "resume", &x, 1, "exec-sexta", Some("authorized:1"));
    // Y: outra execução, com o MESMO `--run-id`, que terminou; a retomada dela só reexecuta
    step_in(&p, "run", &y, 0, "exec-sexta", None);
    let (_, jy) = step_in(&p, "resume", &y, 1, "exec-sexta", None);
    let est = |j: &Path| py(&[script("estado.py").as_os_str(), x.join("r.wal").as_os_str(), j.as_os_str()]);
    let (code, doc, out) = est(&jx);
    assert_eq!((code, doc["ligacao"].as_str()), (Some(3), Some("conferida")), "{out}");
    let (code, _, out) = est(&jy);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("nonce"), "{out}");
    let missao = |j: &Path| {
        py(&[
            script("missao.py").as_os_str(),
            "--execucao".as_ref(),
            x.join("r.wal").as_os_str(),
            x.join("r.run0.jsonl").as_os_str(),
            j.as_os_str(),
        ])
    };
    let (code, doc, out) = missao(&jx);
    assert_eq!((code, doc["missao"]["concluida"].as_bool()), (Some(3), Some(false)), "{out}");
    let (code, _, out) = missao(&jy);
    assert_eq!(code, Some(2), "{out}");
    // e o journal do `run` de Y no lugar do `run` de X
    let (code, _, out) = py(&[
        script("missao.py").as_os_str(),
        "--execucao".as_ref(),
        x.join("r.wal").as_os_str(),
        y.join("r.run0.jsonl").as_os_str(),
        jx.as_os_str(),
    ]);
    assert_eq!(code, Some(2), "{out}");
    // a identidade do passo está nos dois lados: no `start` do journal e na marca da fita
    let start = &jsonl(&jx)[0]["detail"]["step"];
    assert_eq!((start["run"].as_str(), start["n"].as_u64()), (Some("exec-sexta"), Some(1)), "{start}");
    let marca = jsonl(&x.join("r.wal.tape")).into_iter().rfind(|e| e["kind"] == "resume").unwrap();
    assert_eq!(marca["detail"]["nonce"], start["nonce"]);
}

/// MÉDIA da sétima rodada: uma falha ao abrir o journal (aqui, um diretório no lugar dele) depois
/// de a fita marcar o passo deixava o passo marcado sem journal, e a missão nunca mais podia ser
/// concluída. O nonce e o journal vêm antes da marca: a falha não muda a fita nem o WAL.
#[cfg(unix)]
#[test]
fn falha_ao_abrir_o_journal_nao_marca_o_passo() {
    let p = play_as(&CASOS[0].sc, "setima-jdir");
    let x = p.dir.join("X");
    let (code, j0) = step_in(&p, "run", &x, 0, "exec-setima", None);
    assert_eq!(code, Some(0));
    let (tape, wal) = (std::fs::read(x.join("r.wal.tape")).unwrap(), std::fs::read(x.join("r.wal")).unwrap());
    std::fs::create_dir_all(x.join("r.resume1.jsonl")).unwrap();
    let (code, _) = step_in(&p, "resume", &x, 1, "exec-setima", None);
    assert_ne!(code, Some(0));
    assert_eq!(std::fs::read(x.join("r.wal.tape")).unwrap(), tape, "a fita não muda");
    assert_eq!(std::fs::read(x.join("r.wal")).unwrap(), wal, "o WAL não muda");
    let (code, doc, out) = py(&[script("estado.py").as_os_str(), x.join("r.wal").as_os_str(), j0.as_os_str()]);
    assert_eq!((code, doc["ligacao"].as_str()), (Some(0), Some("conferida")), "{out}");
    // o mesmo no `run`: nada é gravado
    let y = p.dir.join("Y");
    std::fs::create_dir_all(y.join("r.run0.jsonl")).unwrap();
    let (code, _) = step_in(&p, "run", &y, 0, "exec-setima-y", None);
    assert_ne!(code, Some(0));
    assert!(std::fs::metadata(y.join("r.wal")).map_or(true, |m| m.len() == 0), "o WAL não começa");
    assert!(!y.join("r.wal.tape").exists(), "a fita não começa");
}

/// MÉDIA-D da terceira rodada: a queda entre o journal (a chamada gravada) e a fita (o retorno
/// ainda não gravado). Emulada pelos prefixos dos três arquivos de uma execução real; depois,
/// a retomada real. Nenhum utilitário pode recusar esses registros.
#[cfg(unix)]
#[test]
fn queda_entre_o_journal_e_a_fita() {
    let mut p = play_as(caso("estornado").sc_ref(), "jf");
    let cut = |name: &str, keep: &dyn Fn(&Json) -> bool| {
        let path = p.dir.join(name);
        let mut out = String::new();
        for l in std::fs::read_to_string(&path).unwrap().lines() {
            let e: Json = serde_json::from_str(l).unwrap();
            out.push_str(l);
            out.push('\n');
            if keep(&e) {
                break;
            }
        }
        std::fs::write(&path, out).unwrap();
    };
    // o WAL até o fechamento de k1; o journal até a chamada de k1; a fita até o valor de k1
    cut("r.wal", &|e| e["kind"] == "close" && e["detail"]["key"] == "k1");
    cut("r.run0.jsonl", &|e| e["kind"] == "tool" && e["detail"]["key"] == "k1");
    cut("r.wal.tape", &|e| e["kind"] == "value" && e["detail"]["key"] == "k1");
    assert_eq!(estado_py(&p).0, Some(3));
    let (code, rel, _) = relacao(&p);
    assert_eq!(code, Some(0), "{rel}");
    let journal = p.dir.join(format!("r.resume{}.jsonl", p.seen.len()));
    let o = athc(&p, "resume").output().unwrap();
    p.seen.push(Seen {
        step: "resume".into(),
        code: o.status.code(),
        killed: killed(&o),
        out: text(&o),
        journal: Some(journal),
    });
    assert_eq!(p.seen.last().unwrap().result().as_deref(), Some("estornado"), "{}", p.seen.last().unwrap().out);
    assert_eq!(estado_py(&p).0, Some(0));
    let (code, rel, trusted) = relacao(&p);
    assert_eq!(code, Some(0), "{rel}");
    let k = conciliate(&p, "jf", "settle_refund", &[&id_of(&rel, "pi"), &id_of(&rel, "re")], &trusted, None);
    let (code, doc, out) = missao_py(&p, &[k]);
    assert_eq!((code, doc["missao"]["situacao"].as_str()), (Some(0), Some("estornado_sem_estoque")), "{out}");
}

/// MÉDIA-A da terceira rodada: o journal de uma "conciliação" sem nenhuma chamada (o veredito
/// sem leitura), com o WAL e a fita de uma genuína. Desde 06/12 a ligação é pela identidade do
/// passo, não pelas chamadas: um journal de OUTRA conciliação é recusado pelo `nonce`; o journal
/// da própria conciliação REESCRITO (o `nonce` copiado e a cadeia refeita) passa. É o limite
/// declarado "o hash não é assinatura", travado aqui.
#[cfg(unix)]
#[test]
fn journal_de_conciliacao_sem_chamadas() {
    let f = run_caso(caso("estorno-recusado-na-primeira-tentativa"), "sem-chamadas");
    let genuine = f.concs[0].clone();
    let forged: Vec<Json> = jsonl(&genuine.journal)
        .into_iter()
        .filter(|e| e["kind"] != "tool")
        .map(|mut e| {
            if e["kind"] == "end" {
                e["detail"]["result"] = json!("concluída: cobrado; pedido atendível");
            }
            e
        })
        .collect();
    let fake = f.p.dir.join("sem-chamadas.jsonl");
    std::fs::write(&fake, rechain(forged.clone())).unwrap();
    let (code, doc, out) = missao_py(&f.p, &[Conc { journal: fake, ..genuine.clone() }]);
    assert_eq!((code, doc["missao"]["situacao"].as_str()), (Some(0), Some("cobrado_e_atendivel")), "limite: {out}");
    // o mesmo journal sem chamadas, com outro `nonce` (o de outra conciliação): recusado
    let mut outro = forged;
    outro[0]["detail"]["step"]["nonce"] = json!("00000000000000000000000000000000");
    let fake2 = f.p.dir.join("sem-chamadas-outro.jsonl");
    std::fs::write(&fake2, rechain(outro)).unwrap();
    let (code, _, out) = missao_py(&f.p, &[Conc { journal: fake2, ..genuine }]);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("nonce"), "{out}");
}

/// A-2: morta antes da intenção da cobrança: nada saiu, mas a execução não acabou. A missão não é
/// dada como concluída; a retomada cobra.
#[cfg(unix)]
#[test]
fn morta_antes_da_intencao_nao_conclui_a_missao() {
    static SC: Scenario = Scenario {
        name: "morta-antes-da-intencao",
        models: "legit",
        account: "cus_ACME",
        setup: none,
        steps: &[Step::Run(Some("authorized:1"))],
        state: "",
    };
    let mut p = play_as(&SC, "authorized");
    assert!(p.seen[0].killed, "{}", p.seen[0].out);
    assert_eq!(estado_py(&p).0, Some(3));
    let (code, doc, out) = missao_py(&p, &[]);
    assert_eq!(code, Some(3), "{out}");
    assert_eq!(
        (doc["missao"]["situacao"].as_str(), doc["missao"]["concluida"].as_bool()),
        (Some("sem_cobranca"), Some(false))
    );
    let journal = p.dir.join(format!("r.resume{}.jsonl", p.seen.len()));
    let o = athc(&p, "resume").output().unwrap();
    p.seen.push(Seen {
        step: "resume".into(),
        code: o.status.code(),
        killed: killed(&o),
        out: text(&o),
        journal: Some(journal),
    });
    assert_eq!(p.sim.charged("cus_ACME"), 1);
}

/// M-1: só `succeeded` e `canceled` são finais. `requires_payment_method` é pendente; um estado que
/// o programa não conhece é desconhecido. Nenhum dos dois conclui a missão.
#[cfg(unix)]
#[test]
fn estados_que_nao_sao_finais_nao_concluem() {
    for (st, want) in [
        ("requires_payment_method", "pendente: a cobrança não chegou a estado final"),
        ("estado_novo_qualquer", "desconhecida: estado da cobrança desconhecido"),
        ("", "desconhecida: estado da cobrança desconhecido"),
    ] {
        let f = run_caso(caso("L7-requires-action-ainda-pendente"), &format!("st-{st}"));
        let pi = id_of(&f.relacao.1, "pi");
        f.p.sim.set_status(&pi, st);
        let k = conciliate(&f.p, "st", "settle", &[&pi], &f.relacao.2, None);
        assert_eq!(k.result().as_deref(), Some(want), "{st}");
        let (code, _, out) = missao_py(&f.p, &[k]);
        assert_eq!(code, Some(3), "{st}: {out}");
    }
}

/// M-3 e M-4: o journal e a fita de outra execução do mesmo pedido, no mesmo provedor, com outro
/// `run`. A fita liga o WAL ao journal pelo resultado de cada operação; a evidência do fechamento
/// liga o WAL ao processo que escreveu o journal.
#[cfg(unix)]
#[test]
fn registros_de_outra_execucao_do_mesmo_pedido() {
    let p = play_as(&CASOS[0].sc, "outra-exec");
    let (a, b) = (p.dir.join("A"), p.dir.join("B"));
    // A: morta depois do envio; `recover` fecha a cobrança pelo reenvio
    let (_, ja) = step_in(&p, "run", &a, 0, "exec-A", Some("sent:1"));
    step_in(&p, "recover", &a, 1, "exec-A", None);
    // B: outra execução do mesmo pedido, completa
    let (code, jb) = step_in(&p, "run", &b, 0, "exec-B", None);
    assert_eq!(code, Some(0));
    let est = |wal: &Path, j: &Path| py(&[script("estado.py").as_os_str(), wal.as_os_str(), j.as_os_str()]);
    assert_eq!(est(&a.join("r.wal"), &ja).0, Some(3));
    let (code, _, out) = est(&a.join("r.wal"), &jb);
    assert_eq!(code, Some(2), "o journal de B com o WAL de A: {out}");
    // a fita de B ao lado do WAL de A
    std::fs::create_dir_all(p.dir.join("AB")).unwrap();
    std::fs::copy(a.join("r.wal"), p.dir.join("AB/r.wal")).unwrap();
    std::fs::copy(b.join("r.wal.tape"), p.dir.join("AB/r.wal.tape")).unwrap();
    let rel = |dir: &Path, j: &Path| {
        py(&[
            script("relacao.py").as_os_str(),
            "--moeda".as_ref(),
            "brl".as_ref(),
            "--saida".as_ref(),
            dir.join("p.json").as_os_str(),
            dir.join("r.wal").as_os_str(),
            j.as_os_str(),
        ])
    };
    let (code, _, out) = rel(&p.dir.join("AB"), &ja);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("fita não é desta execução"), "{out}");
    // sem a fita
    std::fs::remove_file(p.dir.join("AB/r.wal.tape")).unwrap();
    let (code, _, out) = rel(&p.dir.join("AB"), &ja);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("fita"), "{out}");
    let (code, _, out) = py(&[
        script("missao.py").as_os_str(),
        "--execucao".as_ref(),
        p.dir.join("AB/r.wal").as_os_str(),
        jb.as_os_str(),
    ]);
    assert_eq!(code, Some(2), "{out}");
    assert_eq!(p.sim.charged("cus_ACME"), 3, "o cenário, A e B cobraram");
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
    assert!(out.contains("outra execução") || out.contains("chaves divergentes"), "{out}");
    // o journal de outra execução com o mesmo `run` (`--run-id` repetido: aqui as duas são
    // `exec-A1`), os mesmos argumentos e os mesmos resultados: a duração medida de cada chamada
    // não casa com a fita desta execução
    std::fs::copy(b.p.dir.join("r.run0.jsonl"), a.p.dir.join("igual.jsonl")).unwrap();
    let (code, _, out) = swap(&a.p.dir, "igual.jsonl");
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("outra execução"), "{out}");
    // o limite que fica (declarado): a fita E o journal de outra execução com o mesmo `run` e o
    // mesmo programa, trocados juntos, ao lado deste WAL
    std::fs::create_dir_all(a.p.dir.join("limite")).unwrap();
    std::fs::copy(a.p.dir.join("r.wal"), a.p.dir.join("limite/r.wal")).unwrap();
    std::fs::copy(b.p.dir.join("r.wal.tape"), a.p.dir.join("limite/r.wal.tape")).unwrap();
    let (code, _, out) = py(&[
        script("estado.py").as_os_str(),
        a.p.dir.join("limite/r.wal").as_os_str(),
        b.p.dir.join("r.run0.jsonl").as_os_str(),
    ]);
    assert_eq!(code, Some(0), "{out}");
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
    std::fs::copy(a.p.dir.join("r.wal.tape"), a.p.dir.join("cortado/r.wal.tape")).unwrap();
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
    // (desde a terceira rodada, o valor lido no journal tem de ser o da fita: a adulteração é
    // pega antes, na ligação journal × fita)
    assert!(out.contains("outro valor na fita") || out.contains("leu outro pedido"), "{out}");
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

//! **Ciclo 2: diferenças conhecidas entre o modelo de F (`lean/Aletheia/Flow/Core.lean`, `eval`) e
//! o ARX, medidas.** Cada teste executa no ARX a construção em que o modelo e o runtime diferem e
//! registra o que o runtime faz; o comentário diz o que o modelo faz e o efeito sobre a garantia. Os
//! testes fixam o comportamento observado: se o ARX ou o modelo mudarem, eles falham e o registro em
//! `docs/CICLO-2.md` (seção 15) tem de ser revisto. **Depois da E4** (seção 17), as três primeiras
//! deixaram de ser divergências: o modelo foi corrigido, e `ciclo2_e4.rs` compara o ARX e o Python
//! com o modelo corrigido. Estes testes continuam fixando o comportamento do ARX.

use arx::host::{Host, HostError};
use arx::model::Scripted;
use arx::{Arx, Value};
use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Um host com latência e resultado programáveis por ferramenta, e um estado (`put`/`get`).
type Calls = Rc<RefCell<Vec<(String, Vec<Json>)>>>;

struct Host2 {
    calls: Calls,
    lat: BTreeMap<String, f64>,
    state: Option<String>,
    /// devolve um valor fora do tipo declarado (o monitor de fronteira culpa o provedor: R0640)
    off_type: Vec<String>,
    /// o JSON cru da última resposta, para o monitor de fronteira
    last_raw: Option<Json>,
}

impl Host for Host2 {
    fn raw(&mut self) -> Option<Json> {
        self.last_raw.take()
    }
    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        let vals: Vec<&Value> = args.iter().filter(|a| !matches!(a, Value::Cap(_))).collect();
        self.calls.borrow_mut().push((tool.into(), vals.iter().map(|v| v.to_json()).collect()));
        let x = vals.first().map(|v| match v {
            Value::Text(t) => t.clone(),
            other => other.to_json().to_string(),
        });
        let mut lat = self.lat.get(tool).copied().unwrap_or(0.0);
        let v = match tool {
            "put" => {
                self.state = x.clone();
                Value::Unit
            }
            // a latência de `get` depende do que o programa escreveu no mundo
            "get" => {
                if self.state.as_deref() == Some("slow") {
                    lat = 5.0;
                }
                Value::Text("g".into())
            }
            "probe" => Value::Bool(false),
            _ if self.off_type.iter().any(|t| t == tool) => Value::Bool(true),
            "hold" => Value::Text("h".into()),
            _ => Value::Unit,
        };
        self.last_raw = Some(v.to_json());
        Ok((v, lat))
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

const HEAD: &str = r#"module mr
model planner { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 1.0  per_tok = 0.01 }
tool hold(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Text[..16] ! { Bank.Pay } compensable by release latency 1.0
tool release(c: Cap[Bank.Pay], x: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool pay2(c: Cap[Bank.Pay], to: Text ^ Endorsed) -> Unit ! { Bank.Pay } reversible latency 1.0
tool put(c: Cap[Bank.Pay], x: Text) -> Unit ! { Bank.Pay } reversible latency 1.0
tool get(c: Cap[Bank.Pay], x: Text) -> Text[..16] ! { Bank.Pay } reversible latency 1.0
tool probe(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
tool okp(c: Cap[Bank.Pay]) -> Bool ! { Bank.Pay } reversible latency 1.0
agent A(c: Cap[Bank.Pay]) budget [tok <= 100000000, usd <= 100.0, wall <= 100000.0] {
  on go(req: Text[..16] ^ Trusted, web: Text[..16] ^ Untrusted) -> Text ! { Bank.Pay, CompensationFailed } {
"#;

fn prog(body: &str) -> String {
    format!("{HEAD}{body}\n  }}\n}}\n")
}

struct Out {
    ok: Result<(), String>,
    calls: Vec<(String, Vec<Json>)>,
    kinds: Vec<String>,
}

fn exec(src: &str, args: [&str; 2], lat: &[(&str, f64)], off_type: &[&str]) -> Out {
    let m = ath_syntax::parse_module(src).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let host = Host2 {
        calls: calls.clone(),
        lat: lat.iter().map(|(t, l)| (t.to_string(), *l)).collect(),
        state: None,
        off_type: off_type.iter().map(|s| s.to_string()).collect(),
        last_raw: None,
    };
    let mut a = Arx::new(&m, Box::new(host), Box::new(Scripted::from_json(&json!({ "planner": ["ok"] })).unwrap()));
    let ok = a
        .run("A", "go", args.iter().map(|s| Value::Text(s.to_string())).collect())
        .map(|_| ())
        .map_err(|e| e.code.clone());
    let kinds = a.journal.entries.iter().map(|e| e["kind"].as_str().unwrap_or("").to_string()).collect();
    let calls = calls.borrow().clone();
    Out { ok, calls, kinds }
}

fn certified(src: &str) -> Option<bool> {
    ath_check::flow::binary()?;
    let m = ath_syntax::parse_module(src).ok()?;
    let r = ath_check::check_module(&m);
    Some(r.diags.is_empty() && r.flow.iter().all(|u| matches!(u.state, ath_check::flow::State::Certified { ok: true })))
}

/// **Registro de compensação de uma chamada que falha no monitor.** No ARX, uma operação
/// compensável cujo resultado viola o tipo (R0640) ou cuja latência passa do contrato Δ (R0701) é
/// registrada antes de a falha ser levantada: o `atomic` a compensa. Até a E3, no modelo, a chamada
/// que falhava não entrava em `ops`. **Corrigido na E4:** `Orc.ack` recusa a resposta depois de
/// aplicada, e a operação fica registrada (`eval`, `.call`; prova refeita). Comparado com o modelo em
/// `ciclo2_e4.rs` (`ack_*`, `e4_monitor_r0640_e_o_mesmo_ack_do_modelo`).
#[test]
fn compensacao_de_operacao_que_falhou_no_monitor() {
    let src = prog("    atomic recover okp(c) {\n      hold(c, req)\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }");
    for (what, lat, off) in [("R0701", vec![("hold", 2.0)], vec![]), ("R0640", vec![], vec!["hold"])] {
        let o = exec(&src, ["a", "w"], &lat, &off);
        let released = o.calls.iter().filter(|(t, _)| t == "release").count();
        assert!(o.ok.is_ok(), "{what}: {:?}", o.ok);
        assert!(o.kinds.contains(&"saga_abort".to_string()), "{what}: o atomic não falhou: {:?}", o.kinds);
        assert_eq!(
            released, 1,
            "{what}: o ARX deveria compensar a operação que falhou no monitor (diferença registrada)"
        );
    }
}

/// **`await`: o número de sondagens.** No ARX, a condição é avaliada ao menos uma vez e depois a cada
/// 5 s até o prazo: o número depende do `within` de cada `await` e da latência da condição. Até a E3,
/// o modelo usava um único `polls` e `awaitL 0` não avaliava. **Corrigido na E4:** `Orc.polls` por
/// sítio, com ao menos uma avaliação; a condição com ramo fica fora de F (`ciclo2_e4.rs`, `await_*`).
#[test]
fn await_sondagens_por_sitio() {
    let count = |within: f64| {
        let src = prog(&format!(
            "    atomic recover okp(c) {{\n      await probe(c) within {within}\n      \"ok\"\n    }} on failure(e) {{ \"f\" }} on compensation_failed(cf) {{ \"cf\" }}"
        ));
        let o = exec(&src, ["a", "w"], &[], &[]);
        o.calls.iter().filter(|(t, _)| t == "probe").count()
    };
    assert_eq!(count(0.0), 1, "within 0: o ARX avalia a condição uma vez (o modelo com polls = 0, nenhuma)");
    assert_eq!(count(10.0), 3);
    assert_eq!(count(30.0), 7);
}

/// **Aritmética: `i64` com volta.** Em `+`, `-`, `*`, `/` e na negação, o modelo delega à primitiva
/// (um oráculo arbitrário), e a volta é uma instância dele. Até a E3, `sum` somava em `Int`
/// (`quantL`). **Corrigido na E4:** `wrap64`. A E4 achou também `-i64::MIN` e `i64::MIN / -1`
/// abortando o ARX, e a divisão sem volta no Python; os três foram corrigidos (`ciclo2_e4.rs`).
#[test]
fn soma_com_volta_em_i64() {
    let src = format!(
        "{HEAD}    let s = sum x in [9223372036854775807, 1] => x\n    if s < 0 {{ pay2(c, \"volta\") }}\n    \"ok\"\n  }}\n}}\n"
    );
    let o = exec(&src, ["a", "w"], &[], &[]);
    assert!(o.calls.iter().any(|(t, a)| t == "pay2" && a == &vec![json!("volta")]), "{:?} {:?}", o.ok, o.calls);
}

/// **Latência e orçamento como canal, fora das hipóteses.** Uma chamada com argumento não
/// confiável cuja latência passa do contrato (R0701) falha; a falha depende dos argumentos, e o
/// `chk` já a trata assim: o programa em que ela decide uma compensação é recusado. Mas a latência
/// pode depender do que o programa escreveu no mundo (`put(web)` e depois `get(req)` lento): o
/// `chk` certifica, e no ARX a compensação acontece ou não conforme `web`. É a hipótese do estado
/// do mundo (o que o programa escreveu não alimenta leituras posteriores) somada à de tempo; o
/// teste fixa que ela é necessária.
#[test]
fn latencia_pelo_estado_do_mundo_e_fora_das_hipoteses() {
    let direto = prog("    atomic recover okp(c) {\n      hold(c, req)\n      let g = get(c, web)\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }");
    let pelo_mundo = prog("    put(c, web)\n    atomic recover okp(c) {\n      hold(c, req)\n      let g = get(c, req)\n      \"ok\"\n    } on failure(e) { \"f\" } on compensation_failed(cf) { \"cf\" }");
    if let Some(c) = certified(&direto) {
        assert!(!c, "a falha de `get(web)` decide a compensação: o chk recusa");
    }
    if let Some(c) = certified(&pelo_mundo) {
        assert!(c, "com o argumento confiável, o chk certifica (a hipótese do mundo exclui o canal)");
    }
    let released = |web: &str| {
        let o = exec(&pelo_mundo, ["a", web], &[], &[]);
        o.calls.iter().filter(|(t, _)| t == "release").count()
    };
    assert_eq!(
        (released("rapido"), released("slow")),
        (0, 1),
        "no ARX, `web` decide a compensação pelo mundo e pelo tempo"
    );
}

/// **`await`: o número de avaliações não depende do relógio na entrada** (revisão da E4, A1). Com o
/// prazo no relógio absoluto em `f64` (`deadline = start + within`), o arredondamento fazia o ARX
/// avaliar 7 ou 8 vezes conforme uma chamada anterior de 0,01 s, num ramo decidido por `web`. Agora
/// o prazo é contado num relógio em µs inteiros, em que cada avanço é arredondado uma vez (contar
/// pela diferença do relógio em `f64` ainda dependia do valor dele: revisão do conserto, A1'). Os
/// contraexemplos das duas revisões, com os pares de prazo e latência que divergiam, mais outros.
#[test]
fn await_sondagens_nao_dependem_do_relogio_de_entrada() {
    // com latências da condição fora de µs inteiros, os contraexemplos da revisão do conserto (A1'):
    // o arredondamento da diferença de relógios em `f64` também dependia do relógio na entrada
    for (within, probe_lat) in [
        ("30.0", 0.0),
        ("20.0", 0.0),
        ("7.0", 1.0),
        ("12.0", 0.3),
        ("10.0", 0.7),
        ("5.000003", 1.5e-6),
        ("5.024692", 0.0123455),
        ("15.0", 0.0123455),
    ] {
        let src = prog(&format!(
            "    if web == \"a\" {{ put(c, \"s\") }}\n    let r = atomic recover okp(c) {{\n      await probe(c) within {within}\n      \"ok\"\n    }} on failure(e) {{ \"f\" }} on compensation_failed(cf) {{ \"cf\" }}\n    r"
        ));
        assert_eq!(certified(&src), Some(true), "{within}: deveria ser certificado\n{src}");
        for put_lat in [0.01, 0.001, 0.3, 0.1, 1e-7, 0.0246910, 0.0123455] {
            let n = |web: &str| {
                let o = exec(&src, ["a", web], &[("put", put_lat), ("probe", probe_lat)], &[]);
                o.calls.iter().filter(|(t, _)| t == "probe").count()
            };
            assert_eq!(n("a"), n("b"), "within {within}, probe {probe_lat} s, put {put_lat} s");
        }
    }
}

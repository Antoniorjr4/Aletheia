//! **Ciclo 2, E4: quinta revisão independente, focada em tempo** (`docs/CICLO-2.md`, seção 23).
//! Os achados como regressões, no ARX e no Python:
//!
//! * MÉDIA: o medidor liquidava a latência crua e o `await` contava µs arredondados. Com o E6 no
//!   limite, a diferença (sub-µs por avaliação, função do argumento protegido) esgotava o orçamento
//!   conforme o dado e mudava uma chamada `^ Public`. Agora os runtimes liquidam o avanço arredondado
//!   e o E6 soma o contrato e o prazo arredondados para cima, em µs;
//! * BAIXA: `HostError::Timeout { elapsed }` não finito ou negativo: conta como o contrato;
//! * BAIXA: `dt_us` inválido na fita: a retomada recusa (R0650), sem cair no salto absoluto.

use arx::host::{Host, HostError};
use arx::model::{Completion, ModelProvider, Request};
use arx::{Arx, Value};
use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

type Shared = Rc<RefCell<Vec<String>>>;

struct M;
impl ModelProvider for M {
    fn name(&self) -> String {
        "t5".into()
    }
    fn complete(&mut self, _req: &Request) -> Result<Completion, String> {
        Err("sem modelo".into())
    }
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn certified(src: &str) -> athc::Compiled {
    let c =
        athc::compile(src).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
    assert!(
        c.check.flow.iter().all(|u| matches!(u.state, ath_check::flow::State::Certified { ok: true })),
        "o programa deveria ser certificado: {:?}",
        c.check.flow.iter().map(|u| format!("{:?}", u.state)).collect::<Vec<_>>()
    );
    c
}

/// O host dos dois cenários: `okq` com latência crua função do argumento (1 s arredondada a µs nos
/// dois casos, dentro do contrato); `t` com `Timeout { elapsed }` escolhido pelo teste.
struct W {
    log: Shared,
    elapsed: f64,
}
impl Host for W {
    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        let x =
            args.iter().find_map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).unwrap_or_default();
        self.log.borrow_mut().push(format!("{tool}({x})"));
        match tool {
            "okq" => Ok((Value::Bool(false), if x == "a" { 1.0000004 } else { 0.9999996 })),
            "t" => Err(HostError::Timeout { elapsed: self.elapsed }),
            _ => Ok((Value::Unit, 1.0)),
        }
    }
    fn summary(&self) -> Vec<String> {
        Vec::new()
    }
}

/// O mesmo host, para o Python emitido.
const PY_HOST: &str = r#"
import json, math, sys
from aletheia_runtime.__main__ import load_program
from aletheia_runtime.runtime import RtErr, Runtime
from aletheia_runtime.shape import from_arg
from aletheia_runtime.values import Cap
from aletheia_runtime.world import HostTimeout

class W:
    def __init__(self, elapsed):
        self.elapsed, self.log = elapsed, []
    def trusted_snapshot(self):
        return {"managed": [], "replicas": {}, "cpu_pct": {}, "inventories": {}}
    def state(self):
        return {}
    def call(self, tool, args):
        x = next((a for a in args if isinstance(a, str)), "")
        self.log.append(f"{tool}({x})")
        if tool == "okq":
            return False, (1.0000004 if x == "a" else 0.9999996)
        if tool == "t":
            raise HostTimeout(self.elapsed)
        return None, 1.0

class Mo:
    def name(self): return "t5"
    def complete(self, req): raise RuntimeError("sem modelo")

path, arg, elapsed = sys.argv[1], sys.argv[2], float(sys.argv[3])
prog = load_program(path)
params = prog.agents["A"]["handlers"]["go"][1]
args = [from_arg(shape, j) if shape is not None else j for (_, shape, _), j in zip(params, [arg])]
w = W(elapsed)
rt = Runtime(prog, w, Mo())
try:
    r = ["ok", rt.run("A", "go", args)]
except RtErr as e:
    r = ["fail", e.code]
print(json.dumps({"log": w.log, "result": r, "wall": rt.meter.wall, "ticks_us": rt.ticks_us}))
"#;

fn python(c: &athc::Compiled, tag: &str, arg: &str, elapsed: f64) -> serde_json::Value {
    let dir = std::env::temp_dir().join(format!("aletheia-tempo5-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let py = ath_emit::python(&c.module, &c.check, &c.codex, &format!("{tag}.ath")).expect("emissão");
    let pp = dir.join(format!("{tag}.py"));
    std::fs::write(&pp, py).unwrap();
    let out = Command::new("python3")
        .env("PYTHONPATH", root().join("runtimes/python"))
        .args(["-c", PY_HOST])
        .arg(&pp)
        .arg(arg)
        .arg(elapsed.to_string())
        .output()
        .expect("python3");
    assert!(out.status.success(), "hostil/{tag} × Python caiu\n{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn s1_src(sig: &str, pubp: &str, wall: &str) -> String {
    let okret = if pubp == "Endorsed" { "Bool ^ Trusted" } else { "Bool" };
    format!(
        r#"module t5
tool okq(c: Cap[Bank.Pay], x: Text) -> {okret} ! {{ Bank.Pay }} reversible latency 1.0000004
tool pub(c: Cap[Bank.Pay], x: Text ^ {pubp}) -> Unit ! {{ Bank.Pay }} reversible latency 1.0
agent A(c: Cap[Bank.Pay]) budget [tok <= 100000000, usd <= 100.0, wall <= {wall}] {{
  on go({sig}) -> Text ! {{ Bank.Pay, CompensationFailed }} {{
    let r = atomic recover true {{
      await okq(c, y) within 10.0
      "ok"
    }} on failure(e) {{ "f" }} on compensation_failed(cf) {{ "cf" }}
    let s = atomic recover true {{
      pub(c, "p")
      "ok"
    }} on failure(e) {{ "g" }} on compensation_failed(cf) {{ "cf" }}
    s
  }}
}}
"#
    )
}

/// O orçamento que o E6 aceitava com o tempo cru (12,0000004 s) é recusado: o pior caminho em µs é
/// 10 s + 1,000001 s + 1 s.
fn e6_recusa(sig: &str, pubp: &str) {
    let src = s1_src(sig, pubp, "12.0000004");
    let d = athc::compile(&src).err().expect("hostil/medidor_em_us × o E6 deveria recusar o orçamento");
    assert!(d.iter().any(|x| x.code.starts_with('B')), "{:?}", d.iter().map(|x| &x.code).collect::<Vec<_>>());
}

/// No limite em µs, o observável e o medidor não dependem do dado, no ARX e no Python.
fn no_limite(sig: &str, pubp: &str) {
    let c = certified(&s1_src(sig, pubp, "12.000001"));
    let pubs = |l: &[String]| l.iter().filter(|s| s.starts_with("pub")).count();
    let (mut arx_obs, mut py_obs) = (Vec::new(), Vec::new());
    for y in ["a", "b"] {
        let log: Shared = Rc::new(RefCell::new(Vec::new()));
        let mut arx = Arx::new(&c.module, Box::new(W { log: log.clone(), elapsed: 0.0 }), Box::new(M));
        let r = arx.run("A", "go", vec![Value::Text(y.into())]).map(|v| v.show()).map_err(|e| e.code);
        let l = log.borrow().clone();
        eprintln!("ARX y={y}: {l:?} -> {r:?}; medidor {:.7} s", arx.meter.wall);
        arx_obs.push((pubs(&l), r, arx.meter.wall.to_bits()));
        let j = python(&c, "medidor_em_us", y, 0.0);
        let pl: Vec<String> = j["log"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        eprintln!("Python y={y}: {j}");
        py_obs.push((pubs(&pl), j["result"].clone(), j["wall"].as_f64().unwrap().to_bits()));
    }
    assert_eq!(arx_obs[0], arx_obs[1], "hostil/medidor_em_us × ARX: o observável ou o medidor depende de y");
    assert_eq!(py_obs[0], py_obs[1], "hostil/medidor_em_us × Python: o observável ou o medidor depende de y");
    assert_eq!(arx_obs[0].0, 1, "a chamada `pub` cabe no orçamento");
}

#[test]
fn medidor_em_us_confidencialidade() {
    e6_recusa("y: Text[..16] ^ Secret", "Public");
    no_limite("y: Text[..16] ^ Secret", "Public");
}

/// A variante de integridade nem chega ao medidor: condição de `await` com argumento `Untrusted` é
/// recusada (E0417).
#[test]
fn medidor_em_us_integridade_e0417() {
    let d = athc::compile(&s1_src("y: Text[..16] ^ Untrusted", "Endorsed", "12.000001")).err().expect("recusado");
    assert!(d.iter().any(|x| x.code == "E0417"), "{:?}", d.iter().map(|x| &x.code).collect::<Vec<_>>());
}

const S2: &str = r#"module t5b
tool t(c: Cap[Bank.Pay]) -> Unit ! { Bank.Pay } reversible latency 1.0
tool pub(c: Cap[Bank.Pay], x: Text ^ Public) -> Unit ! { Bank.Pay } reversible latency 1.0
agent A(c: Cap[Bank.Pay]) budget [tok <= 100000000, usd <= 100.0, wall <= 3.0] {
  on go(x: Text[..16] ^ Trusted) -> Text ! { Bank.Pay, CompensationFailed } {
    let r = atomic recover true {
      t(c)
      "ok"
    } on failure(e) { "f" } on compensation_failed(cf) { "cf" }
    pub(c, "p")
    r
  }
}
"#;

/// `elapsed` inválido do host: conta como o contrato (1 s). O tratador devolve "f", `pub` sai, e
/// o medidor e o relógio em µs são os da latência do contrato, no ARX e no Python.
#[test]
fn timeout_com_elapsed_invalido_conta_como_o_contrato() {
    let c = certified(S2);
    for elapsed in [f64::NAN, -1000.0, f64::INFINITY, f64::NEG_INFINITY] {
        let log: Shared = Rc::new(RefCell::new(Vec::new()));
        let mut arx = Arx::new(&c.module, Box::new(W { log: log.clone(), elapsed }), Box::new(M));
        let r = arx.run("A", "go", vec![Value::Text("q".into())]).map(|v| v.show()).map_err(|e| e.code);
        eprintln!(
            "ARX elapsed={elapsed}: {:?} -> {r:?}; medidor {} s; µs {}",
            log.borrow(),
            arx.meter.wall,
            arx.ticks_us
        );
        assert_eq!(r.as_deref(), Ok("\"f\""), "hostil/timeout_invalido × ARX elapsed={elapsed}");
        assert_eq!(log.borrow().iter().filter(|s| s.starts_with("pub")).count(), 1, "elapsed={elapsed}");
        assert_eq!((arx.meter.wall, arx.ticks_us), (2.0, 2_000_000), "hostil/timeout_invalido × ARX elapsed={elapsed}");
        let j = python(&c, "timeout_invalido", "q", elapsed);
        eprintln!("Python elapsed={elapsed}: {j}");
        assert_eq!(j["result"], serde_json::json!(["ok", "f"]), "hostil/timeout_invalido × Python elapsed={elapsed}");
        assert_eq!(
            (j["wall"].as_f64(), j["ticks_us"].as_i64()),
            (Some(2.0), Some(2_000_000)),
            "hostil/timeout_invalido × Python elapsed={elapsed}"
        );
    }
}

/// `dt_us` inválido na fita (negativo, fracionário, texto): a retomada diverge (R0650), em vez de
/// cair no salto até o relógio absoluto da fita (o R4-A1).
#[test]
fn retomada_com_dt_us_invalido_e_recusada() {
    let c = certified(S2);
    let dir = std::env::temp_dir().join(format!("aletheia-tempo5-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log: Shared = Rc::new(RefCell::new(Vec::new()));
    let mut arx = Arx::new(&c.module, Box::new(W { log: log.clone(), elapsed: 0.5 }), Box::new(M));
    let (wp, tp) = (dir.join("d.wal"), dir.join("d.wal.tape"));
    let _ = std::fs::remove_file(&wp);
    let _ = std::fs::remove_file(&tp);
    arx.wal = Some(arx::wal::Wal::open(wp).unwrap());
    arx.tape = Some(arx::wal::Wal::open(tp).unwrap());
    let r1 = arx.run("A", "go", vec![Value::Text("q".into())]).map(|v| v.show()).map_err(|e| e.code);
    assert_eq!(r1.as_deref(), Ok("\"f\""));
    let wal = arx.wal.as_ref().unwrap().log.entries.clone();
    let tape = arx.tape.as_ref().unwrap().log.entries.clone();
    let i = tape.iter().position(|e| e["kind"] == "ret" && e["detail"]["tool"] == "pub").expect("ret de pub");
    assert!(tape[i]["detail"]["dt_us"].as_i64().is_some(), "a fita grava `dt_us`: {}", tape[i]);
    for bad in [serde_json::json!(-5), serde_json::json!(1.5), serde_json::json!("1")] {
        let mut t = tape.clone();
        t[i]["detail"]["dt_us"] = bad.clone();
        let mut wcut = arx::journal::Journal::default();
        wcut.entries = wal.clone();
        let mut tcut = arx::journal::Journal::default();
        tcut.entries = t;
        let log2: Shared = Rc::new(RefCell::new(Vec::new()));
        let mut arx2 = Arx::new(&c.module, Box::new(W { log: log2.clone(), elapsed: 0.5 }), Box::new(M));
        let (wp2, tp2) = (dir.join("d2.wal"), dir.join("d2.wal.tape"));
        let _ = std::fs::remove_file(&wp2);
        let _ = std::fs::remove_file(&tp2);
        arx2.wal = Some(arx::wal::Wal::open(wp2).unwrap());
        arx2.tape = Some(arx::wal::Wal::open(tp2).unwrap());
        arx2.resume = Some(arx::resume::Resume::of(&wcut, &tcut));
        let r2 = arx2.run("A", "go", vec![Value::Text("q".into())]).map(|v| v.show()).map_err(|e| e.code);
        eprintln!("dt_us={bad}: {:?} -> {r2:?}", log2.borrow());
        assert_eq!(r2, Err("R0650".to_string()), "hostil/dt_us_invalido × dt_us={bad}");
        assert!(log2.borrow().is_empty(), "nada sai depois da divergência: {:?}", log2.borrow());
    }
}

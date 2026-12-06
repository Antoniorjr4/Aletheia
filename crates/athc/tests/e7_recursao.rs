//! **E7.1-R: política recursiva (Policy Recursion Safety).**
//!
//! **Causa raiz.** O detector de ciclos é o do Codex (`ath_codex::address`, `visit`): uma busca em
//! profundidade sobre o grafo de dependências entre definições, que recusa com `C0001` quando
//! reencontra uma definição em visita. Antes de montar o grafo, `address` tirava de cada definição a
//! referência a si mesma (`d.retain(|n| n != item.name())`), porque um tipo pode citar a si mesmo.
//! A mesma linha tirava a aresta `P → P` de uma política que chama a si mesma: o `visit` nunca a via.
//! Ciclos de duas ou mais políticas sempre foram recusados. Nos runtimes, a política recursiva
//! estourava a pilha do processo (ARX) ou saía com `RecursionError` fora do protocolo (Python).
//!
//! **Correção.** A política que chama a si mesma é recusada (`C0001`). Cadeia acíclica mais funda que
//! `POLICY_DEPTH_MAX` (64) é recusada (`C0002`): os runtimes avaliam cada chamada na própria pilha, e
//! o Python caía perto de 330 níveis. Os dois runtimes têm a defesa para o que chegue sem o
//! verificador: reentrar numa política em avaliação é `R0111`; passar do limite é `R0112`. Não há
//! suporte a recursão, e nada muda em `chk`, teoremas, axiomas ou hipóteses.
//!
//! A recursão dentro de `atomic` (compensação e desfecho) está em `ciclo2_e4.rs`
//! (`e7r_recursao_dentro_e_fora_de_atomic`), com o observável das chamadas ao host.

use arx::host::SimWorld;
use arx::model::Scripted;
use arx::{Arx, Value};
use serde_json::{json, Value as J};
use std::path::PathBuf;
use std::process::Command;

const MAX: usize = ath_codex::POLICY_DEPTH_MAX;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn codes(src: &str) -> Vec<String> {
    match athc::compile(src) {
        Ok(_) => Vec::new(),
        Err(d) => d.into_iter().map(|x| x.code).collect(),
    }
}

const MODEL: &str = "model planner { price_in = 0.0  price_out = 0.0  ctx = 8192  max_out = 4000  reasoning = 0  ttft = 0.0  per_tok = 0.0 }\n";

/// Um programa com as políticas dadas e um handler `go(a) = <call>`.
fn prog(policies: &str, call: &str) -> String {
    format!(
        "module e7r\n{policies}\nagent A() budget [tok <= 100000, usd <= 1.0, wall <= 100.0] {{\n  on go(a: Int[0..9]) -> Bool ! {{}} {{ {call} }}\n}}\n"
    )
}

/// `P{n}` chama `P{n-1}` … chama `P1(a) = a > 5`.
fn chain(n: usize) -> String {
    let mut s = String::from("policy P1(a: Int[0..9]) -> Bool = a > 5\n");
    for i in 2..=n {
        s.push_str(&format!("policy P{i}(a: Int[0..9]) -> Bool = P{}(a)\n", i - 1));
    }
    s
}

/// Um ciclo de `n` políticas: `C1 → C2 → … → Cn → C1`.
fn cycle(n: usize) -> String {
    (1..=n).map(|i| format!("policy C{i}(a: Int[0..9]) -> Bool = a > 5 || C{}(a)\n", i % n + 1)).collect()
}

// ------------------------------------------------------------------ o verificador

#[test]
fn e7r_autorrecursao_recusada() {
    // direta, e em cada posição em que uma chamada pode aparecer no corpo
    let bodies = [
        "R(a)",
        "a > 5 || R(a)",
        "a > 5 && R(a)",
        "if a > 5 { true } else { R(a) }",
        "R(a) == false",
        "any x in [a, 1] => R(x)",
        "all x in [a, 1] => x > 0 && R(x)",
        "(sum x in [a] => if R(x) { 1 } else { 0 }) > 0",
        "{ let b = R(a)\n b }",
        "Other(a) && R(a)",
    ];
    for b in bodies {
        let src =
            prog(&format!("policy Other(a: Int[0..9]) -> Bool = a < 9\npolicy R(a: Int[0..9]) -> Bool = {b}"), "R(a)");
        assert_eq!(codes(&src), ["C0001"], "corpo `{b}`");
    }
    // mesmo sem uso; mesmo com 3 parâmetros e argumentos girados (o caso da revisão da E7.1)
    assert_eq!(codes(&prog("policy R(a: Int[0..9]) -> Bool = R(a)", "a > 1")), ["C0001"]);
    let r3 = "policy R3(a: Int[0..9], b: Int[0..9], c: Int[0..9]) -> Bool = a > b || R3(b, c, a)";
    assert_eq!(codes(&prog(r3, "R3(a, a, a)")), ["C0001"]);
    // por `match`
    let m = "type T = | L { n: Int[0..9] } | N { n: Int[0..9] }\npolicy R(t: T) -> Bool = match t { L { n } => n > 5, N { n } => R(L { n: n }) }";
    assert_eq!(codes(&prog(m, "R(L { n: a })")), ["C0001"]);
    // a mensagem nomeia a política
    let d = athc::compile(&prog("policy Rec(a: Int[0..9]) -> Bool = Rec(a)", "Rec(a)")).err().unwrap();
    assert!(d[0].msg.contains("`Rec`") && d[0].msg.contains("chama a si mesma"), "{}", d[0].msg);
}

#[test]
fn e7r_ciclos_de_duas_tres_e_mais_recusados() {
    for n in [2usize, 3, 4, 7, 20] {
        assert_eq!(codes(&prog(&cycle(n), "C1(a)")), ["C0001"], "ciclo de {n}");
        // não alcançado pelo handler: recusado do mesmo jeito
        assert_eq!(codes(&prog(&cycle(n), "a > 1")), ["C0001"], "ciclo de {n} sem uso");
    }
    // ciclo alcançado só por uma cadeia acíclica (transitivo): E → D → C1 → C2 → C3 → C1
    let t = format!("{}policy D(a: Int[0..9]) -> Bool = C1(a)\npolicy E(a: Int[0..9]) -> Bool = D(a)\n", cycle(3));
    assert_eq!(codes(&prog(&t, "E(a)")), ["C0001"]);
    // ciclo com um ramo acíclico pendurado: C2 também chama a folha
    let t = "policy F(a: Int[0..9]) -> Bool = a > 2\npolicy X(a: Int[0..9]) -> Bool = Y(a)\npolicy Y(a: Int[0..9]) -> Bool = F(a) && X(a)\n";
    assert_eq!(codes(&prog(t, "X(a)")), ["C0001"]);
    // ciclo alcançado pelo contrato `requires` de uma ferramenta e pela política de um `refine`
    let req = "policy Y1(a: Int) -> Bool = a > 5 || Y2(a)\npolicy Y2(a: Int) -> Bool = Y1(a)\ntool act(k: Cap[X.Do], a: Int) -> Unit ! { X.Do } reversible latency 0.0\n  requires Y1(a)\n";
    let src = format!("module e7r\n{req}agent A(k: Cap[X.Do]) budget [tok <= 100000, usd <= 1.0, wall <= 100.0] {{\n  on go(a: Int[0..9]) -> Unit ! {{ X.Do }} {{ act(k, a) }}\n}}\n");
    assert_eq!(codes(&src), ["C0001"], "ciclo no `requires`");
    let src = format!(
        "module e7r\n{MODEL}policy G(n: Int[0..9]) -> Bool = n > 1 && H(n)\npolicy H(n: Int[0..9]) -> Bool = G(n)\nagent A() budget [tok <= 100000, usd <= 1.0, wall <= 100.0] {{\n  on go(a: Int[0..9]) -> Int ! {{ Infer }} {{\n    refine infer planner -> Int[0..9] {{ q = a }} by G else {{ 0 }}\n  }}\n}}\n"
    );
    assert_eq!(codes(&src), ["C0001"], "ciclo na política do `refine`");
}

// ------------------------------------------------------------------ os runtimes

/// Os testes de profundidade rodam numa thread com pilha explícita. O limite (64 níveis) foi medido
/// no binário de release: 64 níveis cabem em 256 KiB de pilha. O binário de teste é de depuração, em
/// que cada nível custa cerca de 40 KiB (64 níveis não cabem nos 2 MiB de uma thread de teste, cabem
/// em 4 MiB). O que se confere aqui é o limite lógico, igual nos dois runtimes; o custo por nível
/// depende também do aninhamento de expressões dentro de cada política, que esta etapa não limita.
fn with_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

#[derive(Debug, PartialEq)]
struct Run {
    out: Result<J, String>,
    journal: String,
}

fn unchecked(src: &str) -> athc::Compiled {
    let module = ath_syntax::parse_module_all(src).unwrap_or_else(|e| panic!("{e:?}"));
    let check = ath_check::check_module_with(&module, ath_check::FlowMode::Legacy);
    assert!(check.ok(), "{:?}", check.diags.iter().map(|d| (&d.code, &d.msg)).collect::<Vec<_>>());
    let codex = ath_codex::address_unchecked(&module).unwrap();
    athc::Compiled { module, check, codex }
}

fn run_arx_module(m: &ath_syntax::ast::Module, a: i64) -> Run {
    let mut arx = Arx::new(
        m,
        Box::new(SimWorld::from_json(&json!({})).unwrap()),
        Box::new(Scripted::from_json(&json!({})).unwrap()),
    );
    let out = arx.run("A", "go", vec![Value::Int(a)]).map(|v| v.to_json()).map_err(|e| e.code);
    Run { out, journal: arx.journal.to_jsonl() }
}

fn run_arx(c: &athc::Compiled, a: i64) -> Run {
    let mut arx = Arx::new(
        &c.module,
        Box::new(SimWorld::from_json(&json!({})).unwrap()),
        Box::new(Scripted::from_json(&json!({})).unwrap()),
    );
    arx.contracts = athc::contract_hashes(c);
    let out = arx.run("A", "go", vec![Value::Int(a)]).map(|v| v.to_json()).map_err(|e| e.code);
    Run { out, journal: arx.journal.to_jsonl() }
}

fn run_py(c: &athc::Compiled, tag: &str, a: i64) -> Run {
    let dir = std::env::temp_dir().join(format!("aletheia-e7r-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let py = ath_emit::python(&c.module, &c.check, &c.codex, "e7r.ath").expect("emissão");
    let (p, w, m, j, r) =
        (dir.join("p.py"), dir.join("w.json"), dir.join("m.json"), dir.join("j.jsonl"), dir.join("r.json"));
    std::fs::write(&p, py).unwrap();
    std::fs::write(&w, "{}").unwrap();
    std::fs::write(&m, "{}").unwrap();
    let _ = std::fs::remove_file(&r);
    let o = Command::new("python3")
        .env("PYTHONPATH", root().join("runtimes/python"))
        .args(["-m", "aletheia_runtime", "run"])
        .arg(&p)
        .arg("--world")
        .arg(&w)
        .arg("--models")
        .arg(&m)
        .args(["--provider", "scripted", "--agent", "A", "--on", "go", "--journal"])
        .arg(&j)
        .arg("--report")
        .arg(&r)
        .args(["--arg-json", &a.to_string()])
        .output()
        .unwrap();
    // nenhuma exceção fora do protocolo (`RecursionError`): o runtime termina com relatório
    assert!(
        o.status.code().is_some_and(|c| c <= 1) && r.exists(),
        "{tag}: o runtime Python caiu sem relatório\n{}",
        String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or_default()
    );
    let rep: J = serde_json::from_str(&std::fs::read_to_string(&r).unwrap()).unwrap();
    let out = match rep["error"]["code"].as_str() {
        Some(c) => Err(c.to_string()),
        None => Ok(rep["result"].clone()),
    };
    Run { out, journal: std::fs::read_to_string(&j).unwrap_or_default() }
}

fn both(c: &athc::Compiled, tag: &str, a: i64) -> Result<J, String> {
    let (x, p) = (run_arx(c, a), run_py(c, tag, a));
    assert_eq!(x.out, p.out, "{tag}: desfecho ARX × Python");
    assert_eq!(x.journal, p.journal, "{tag}: journal ARX × Python");
    x.out
}

fn last_is_abort(journal: &str, code: &str) {
    let last: J = serde_json::from_str(journal.lines().last().unwrap()).unwrap();
    assert_eq!((last["kind"].as_str(), last["detail"]["code"].as_str()), (Some("abort"), Some(code)), "{last}");
}

/// Grafos acíclicos legítimos: aceitos, e com o veredito certo nos dois runtimes. Inclui o losango
/// (a mesma política alcançada por dois caminhos), a mesma política chamada duas vezes em sequência
/// e o resultado de uma política como argumento de outra chamada à mesma política: nada disso é
/// reentrada, e a defesa dos runtimes não pode confundir com recursão.
#[test]
fn e7r_grafos_aciclicos_legitimos_aceitos() {
    let diamond = "policy D(a: Int[0..9]) -> Bool = a > 2\npolicy B(a: Int[0..9]) -> Bool = D(a) && a < 8\npolicy C(a: Int[0..9]) -> Bool = D(a) || a == 0\npolicy Top(a: Int[0..9]) -> Bool = B(a) && C(a) && D(a)\n";
    let c = athc::compile(&prog(diamond, "Top(a)"))
        .unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| &x.code).collect::<Vec<_>>()));
    for a in 0..=9 {
        assert_eq!(both(&c, &format!("losango-{a}"), a), Ok(json!(a > 2 && a < 8)), "Top({a})");
    }
    // duas vezes em sequência, e aninhada como argumento (o argumento é avaliado antes da chamada)
    let twice = "policy D(a: Int[0..9]) -> Bool = a > 2\npolicy Bo(b: Bool) -> Bool = b == false\npolicy T(a: Int[0..9]) -> Bool = D(a) && D(a) && Bo(Bo(D(a)))\n";
    let c = athc::compile(&prog(twice, "T(a) || D(a) == false")).unwrap();
    for a in [0, 2, 3, 9] {
        assert_eq!(both(&c, &format!("duas-{a}"), a), Ok(json!(true)), "a = {a}");
    }
    // a mesma cadeia chamada mais de uma vez no mesmo handler: cada chamada sai da pilha da defesa
    // ao terminar (a pilha depois de uma falha está em `ciclo2_e4.rs`, dentro de `atomic`)
    let c = athc::compile(&prog(&chain(3), "P3(a) || P3(a) || P2(a)")).unwrap();
    assert_eq!(both(&c, "cadeia-3", 1), Ok(json!(false)));
    assert_eq!(both(&c, "cadeia-3b", 7), Ok(json!(true)));
}

/// O limite: 64 níveis compilam e executam nos dois runtimes; 65 são recusados (`C0002`). Uma
/// cadeia larga (muitas políticas, pouca profundidade) não é afetada.
#[test]
fn e7r_limite_de_profundidade() {
    with_stack(|| {
        let at = prog(&chain(MAX), &format!("P{MAX}(a)"));
        let c = athc::compile(&at)
            .unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
        assert_eq!(both(&c, "limite-64-v", 7), Ok(json!(true)));
        assert_eq!(both(&c, "limite-64-f", 3), Ok(json!(false)));
        let over = prog(&chain(MAX + 1), &format!("P{}(a)", MAX + 1));
        let d = athc::compile(&over).err().expect("65 níveis recusados");
        assert_eq!(d.iter().map(|x| x.code.as_str()).collect::<Vec<_>>(), ["C0002"]);
        assert!(d[0].msg.contains("65 níveis") && d[0].msg.contains(&format!("`P{}`", MAX + 1)), "{}", d[0].msg);
        // a profundidade é a do caminho mais longo: uma política que chama a cadeia de 64 e uma folha
        let fork = format!("{}policy Top(a: Int[0..9]) -> Bool = P1(a) || P{MAX}(a)\n", chain(MAX));
        assert_eq!(codes(&prog(&fork, "Top(a)")), ["C0002"], "64 + 1 pelo ramo longo");
        let fork = format!("{}policy Top(a: Int[0..9]) -> Bool = P1(a) || P{}(a)\n", chain(MAX), MAX - 1);
        assert_eq!(codes(&prog(&fork, "Top(a)")), Vec::<String>::new(), "63 + 1 cabe");
        // o ramo longo em qualquer posição entre as chamadas (a ordem dos nomes não decide): a
        // cadeia longa `A1 … A64` vem antes da folha `Z` na ordem alfabética, e a `P…` vem depois de `F`
        let chain_a = chain(MAX).replace("policy P", "policy A").replace("= P", "= A");
        for (leaf, long, pols) in [("Z", format!("A{MAX}"), &chain_a), ("F", format!("P{MAX}"), &chain(MAX))] {
            for body in [format!("{leaf}(a) || {long}(a)"), format!("{long}(a) || {leaf}(a)")] {
                let fork = format!(
                    "{pols}policy {leaf}(a: Int[0..9]) -> Bool = a > 5\npolicy Top(a: Int[0..9]) -> Bool = {body}\n"
                );
                assert_eq!(codes(&prog(&fork, "Top(a)")), ["C0002"], "64 + 1 pelo ramo longo: {body}");
            }
        }
        // mesmo sem uso pelo handler, e com milhares de níveis (o compilador não estoura a própria pilha
        // ao medir)
        assert_eq!(codes(&prog(&chain(MAX + 1), "a > 1")), ["C0002"]);
        assert_eq!(codes(&prog(&chain(3000), "P3000(a)")), ["C0002"]);
        // larga e rasa: 40 políticas folha chamadas por uma só (profundidade 2)
        let mut wide = String::new();
        for i in 0..40 {
            wide.push_str(&format!("policy L{i}(a: Int[0..9]) -> Bool = a != {}\n", i % 10 + 10));
        }
        let calls: Vec<String> = (0..40).map(|i| format!("L{i}(a)")).collect();
        wide.push_str(&format!("policy W(a: Int[0..9]) -> Bool = {}\n", calls.join(" && ")));
        let c = athc::compile(&prog(&wide, "W(a)"))
            .unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
        assert_eq!(both(&c, "larga", 4), Ok(json!(true)));
        // o limite do runtime Python é o do compilador
        let py = std::fs::read_to_string(root().join("runtimes/python/aletheia_runtime/runtime.py")).unwrap();
        assert!(py.contains(&format!("\nPOLICY_DEPTH_MAX = {MAX}\n")), "o limite do Python difere do de ath-codex");
    });
}

/// **A defesa, sem o verificador.** O que o compilador recusa, executado assim mesmo: erro
/// registrado (`abort` no journal), nunca estouro de pilha nem `RecursionError`, e o mesmo journal
/// no ARX e no Python.
#[test]
fn e7r_defesa_dos_runtimes_sem_o_verificador() {
    with_stack(|| {
        // autorrecursão: com 1 e com 3 parâmetros; por quantificador
        let selfs = [
            ("r1", "policy R(a: Int[0..9]) -> Bool = a > 5 || R(a)", "R(a)"),
            ("r3", "policy R3(a: Int[0..9], b: Int[0..9], c: Int[0..9]) -> Bool = a > b || R3(b, c, a)", "R3(a, a, a)"),
            ("rq", "policy R(a: Int[0..9]) -> Bool = any x in [a] => R(x)", "R(a)"),
        ];
        for (tag, pol, call) in selfs {
            let src = prog(pol, call);
            assert_eq!(codes(&src), ["C0001"], "{tag}");
            let c = unchecked(&src);
            assert_eq!(both(&c, tag, 1), Err("R0111".into()), "{tag}");
            last_is_abort(&run_arx(&c, 1).journal, "R0111");
        }
        // o ramo que não recorre continua dando veredito: a defesa não recusa a política, só a reentrada
        let c = unchecked(&prog(selfs[0].1, selfs[0].2));
        assert_eq!(both(&c, "r1-curto", 7), Ok(json!(true)));
        // ciclos de 2, 3 e 7 no ARX (o Codex não endereça um ciclo entre definições: sem emissão para o
        // Python; a defesa do Python contra ciclos está em `runtimes/python/tests/test_runtime.py`)
        for n in [2usize, 3, 7] {
            let src = prog(&cycle(n), "C1(a)");
            let module = ath_syntax::parse_module_all(&src).unwrap();
            let r = run_arx_module(&module, 1);
            assert_eq!(r.out, Err("R0111".into()), "ciclo de {n}");
            last_is_abort(&r.journal, "R0111");
            assert_eq!(run_arx_module(&module, 7).out, Ok(json!(true)), "ciclo de {n}, ramo curto");
        }
        // cadeias acíclicas além do limite: 65 e 400 (onde o Python caía) nos dois, com o mesmo journal;
        // 20.000 (onde o ARX caía) no ARX, direto do módulo
        for n in [MAX + 1, 400] {
            let c = unchecked(&prog(&chain(n), &format!("P{n}(a)")));
            assert_eq!(both(&c, &format!("cadeia-{n}"), 7), Err("R0112".into()), "cadeia de {n}");
            last_is_abort(&run_arx(&c, 7).journal, "R0112");
        }
        let module = ath_syntax::parse_module_all(&prog(&chain(20_000), "P20000(a)")).unwrap();
        let x = run_arx_module(&module, 7);
        assert_eq!(x.out, Err("R0112".into()), "cadeia de 20.000 no ARX");
        last_is_abort(&x.journal, "R0112");
    });
}

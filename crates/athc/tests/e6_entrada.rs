//! **O teto estático de entrada (E6) é teto.** Para cada `infer`, o que o verificador promete
//! (`InferCost::tok_in`) nunca fica abaixo do que o runtime estima para o prompt que de fato
//! monta, mesmo com os piores valores que os tipos admitem. Antes desta correção o verificador
//! contava 8 tokens de cabeçalho e 4 por campo, e a moldura real passa disso: em
//! `examples/sprint1/entrada.ath` o teto era 74 e a execução estimava 87.

use arx::host::SimWorld;
use arx::model::{Completion, ModelProvider, Request, Scripted};
use arx::{Arx, Value};
use athc::compile;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

/// Roteiro que anota a estimativa de cada prompt que recebe.
struct Espia {
    inner: Scripted,
    seen: Rc<RefCell<Vec<(u64, String)>>>,
}

impl ModelProvider for Espia {
    fn name(&self) -> String {
        self.inner.name()
    }
    fn complete(&mut self, req: &Request) -> Result<Completion, String> {
        self.seen.borrow_mut().push((ath_syntax::est_tokens(req.prompt), req.prompt.to_string()));
        self.inner.complete(req)
    }
}

/// Roda `A.<on>(args)` e devolve (teto estático do único `infer`, estimativas da execução).
fn mede(src: &str, agent: &str, on: &str, args: Vec<Value>) -> (u64, Vec<(u64, String)>) {
    let c = compile(src).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| (&x.code, &x.msg)).collect::<Vec<_>>()));
    let costs: Vec<_> = c.check.facts.infer_costs.values().collect();
    assert_eq!(costs.len(), 1, "o programa do teste tem um `infer`");
    let teto = costs[0].tok_in - costs[0].overhead;
    let seen = Rc::new(RefCell::new(Vec::new()));
    let modelo = Espia {
        inner: Scripted::from_json(&json!({ "leitor": [ { "kind": "Resumo", "ok": true } ] })).unwrap(),
        seen: seen.clone(),
    };
    let mut arx = Arx::new(&c.module, Box::new(SimWorld::from_json(&json!({})).unwrap()), Box::new(modelo));
    arx.contracts = athc::contract_hashes(&c);
    arx.run(agent, on, args).unwrap_or_else(|e| panic!("{}: {}", e.code, e.msg));
    let v = seen.borrow().clone();
    assert!(!v.is_empty(), "nenhuma inferência saiu");
    (teto, v)
}

#[test]
fn o_teto_cobre_a_moldura_no_exemplo_do_sprint_1() {
    let src = include_str!("../../../examples/sprint1/entrada.ath");
    // 400 caracteres: `fit(doc, 40)` deixa passar 160
    let (teto, seen) = mede(src, "Leitor", "ler", vec![Value::Text("界".repeat(400))]);
    for (est, prompt) in &seen {
        assert!(est <= &teto, "teto {teto} < estimativa {est}\n{prompt}");
    }
    // e não sobra folga: com o documento no máximo, a diferença é só o arredondamento do literal
    assert!(teto - seen[0].0 <= 1, "o teto deixou de ser justo: {teto} contra {}", seen[0].0);
}

const TODOS: &str = r#"module e6.todos

type Item = | Item { nome: Text[..60], qtd: Int, ok: Bool, sub: Sub } | Vazio
type Sub = | Sub { nota: Text, faixa: Int[0..9] }
type Resumo = | Resumo { ok: Bool }

model leitor { price_in = 0.15  price_out = 0.60  ctx = 65536  max_out = 16  reasoning = 0  ttft = 1.0  per_tok = 0.01 }

agent A() budget [tok <= 60000, usd <= 1.0, wall <= 600.0] {
  on ler(doc: Text[..400] ^ Untrusted, n: Int, it: Item, xs: List[Text[..60], 0..5], ys: List[Item, 0..3], t: Text[..30], b: Bool) -> Bool ! { Infer } {
    let r = sample(infer leitor -> Resumo {
      task = "Resuma.",
      doc = quote(fit(doc, 40)),
      n = n,
      it = it,
      xs = xs,
      ys = ys,
      t = t,
      b = b
    })
    match r { Resumo { ok } => ok }
  }
}
"#;

/// O pior valor de cada tipo: o caractere que mais cresce no escape, o inteiro mais comprido, as
/// listas cheias.
#[test]
fn o_teto_cobre_os_piores_valores_de_cada_tipo() {
    let pior = |n: usize| Value::Text("\u{10ffff}".repeat(n));
    let sub = Value::Adt {
        ty: "Sub".into(),
        variant: "Sub".into(),
        fields: vec![("nota".into(), pior(500)), ("faixa".into(), Value::Int(9))],
    };
    let item = Value::Adt {
        ty: "Item".into(),
        variant: "Item".into(),
        fields: vec![
            ("nome".into(), pior(60)),
            ("qtd".into(), Value::Int(i64::MIN)),
            ("ok".into(), Value::Bool(false)),
            ("sub".into(), sub),
        ],
    };
    let args = vec![
        pior(400),
        Value::Int(i64::MIN),
        item.clone(),
        Value::List((0..5).map(|_| pior(60)).collect()),
        Value::List(vec![item.clone(), item.clone(), item]),
        pior(30),
        Value::Bool(false),
    ];
    let (teto, seen) = mede(TODOS, "A", "ler", args);
    for (est, prompt) in &seen {
        assert!(est <= &teto, "teto {teto} < estimativa {est}\n{prompt}");
    }
    // o pior caso é alcançado, a menos do arredondamento e da reticência de textos que cabem
    assert!(teto - seen[0].0 <= 4, "teto {teto}, pior execução {}", seen[0].0);
}

/// Um tipo recursivo não tem tamanho máximo: o prompt é recusado, não subestimado.
#[test]
fn valor_recursivo_no_prompt_e_recusado() {
    let src = TODOS.replace(
        "type Sub = | Sub { nota: Text, faixa: Int[0..9] }",
        "type Sub = | Sub { nota: Text, mais: List[Item, 0..2] }",
    );
    let codes: Vec<String> = match compile(&src) {
        Ok(_) => Vec::new(),
        Err(d) => d.into_iter().map(|x| x.code).collect(),
    };
    assert!(codes.iter().any(|c| c == "B0110"), "{codes:?}");
}

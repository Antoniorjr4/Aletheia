//! **Ciclo 2, E3: a decisão de E0412, D15 e E0440 pelo verificador provado.**
//!
//! Para cada handler, este módulo traduz o corpo para um termo do fragmento F
//! (`lean/Aletheia/Flow/Core.lean`, `Ex`), em forma normal administrativa, e entrega o termo ao
//! `ath-flow`: o executável que o Lean compila a partir de `Aletheia.Flow.chk`, a mesma definição
//! sobre a qual `flow_integrity` e `flow_confidentiality` são provados. O veredito de E0412, D15 e
//! E0440 no handler passa a ser o do `ath-flow`; nenhum código aqui decide fluxo.
//!
//! O que fica fora da prova, e é declarado em `docs/CICLO-2.md`:
//!
//! * esta tradução (escrita em Rust);
//! * a correspondência entre a semântica de F e os runtimes (E4);
//! * o leitor de JSON do `ath-flow`.
//!
//! Um handler que usa uma construção fora de F (`s.authorizes`, sonda `recover` com chamada
//! compensável, e as formas de F₂ abaixo) **não é certificado**: o checker anterior continua
//! decidindo e o `athc` diz que o fluxo não é certificado. Sem o binário `ath-flow`, nenhum
//! handler é certificado; com `ATH_REQUIRE_FLOW=1`, a ausência é erro.
//!
//! **F₂ (Ciclo 2, E2), com `ATH_FLOW_F2=1`.** A chamada com chave entra em F (`K::KCall`), com o tratador de
//! `TimeoutUnknown` do agente na única forma que o modelo tem:
//! `handle timeout_unknown(p) { reconcile p fuel n else { transfer p; "literal" } }`. A chave
//! cunhada (`cap.mint()`) vira um literal: no modelo nada depende do valor dela (hipótese da
//! seção 4 de `docs/CICLO-2.md`). Ficam fora: chave com rótulo no tipo, chave que viaja num
//! parâmetro do corpo (`ferramenta.key = "…"` num `bind`), chamada com chave na condição de
//! `await` ou na sonda `recover`, e o tratador em qualquer outra forma.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

use ath_syntax::ast::*;
use ath_syntax::Span;
use serde_json::{json, Value};

use crate::diag::{Diag, Stratum};

// ================================================================ o termo de F

#[derive(Clone, Debug)]
pub enum Lit {
    Unit,
    Int(i64),
    Bool(bool),
    Str(String),
    /// F2-TYPED-EXIT: um construtor fechado sem campos de um tipo algébrico declarado. Só aparece
    /// como valor do tratador de `TimeoutUnknown`; no modelo é `V.rcd nome []`, o mesmo valor que o
    /// `prim "ctor:Nome{}"` do corpo produz.
    Ctor(String),
}

#[derive(Clone, Debug)]
pub enum At {
    V(String),
    L(Lit),
}

/// Um nó do termo, com o lugar do texto-fonte de onde veio (para localizar a recusa).
#[derive(Clone, Debug)]
pub struct T {
    pub k: K,
    pub sp: Span,
}

#[derive(Clone, Debug)]
pub enum K {
    Atom(At),
    Let(String, Box<T>, Box<T>),
    Prim(String, Vec<At>),
    /// a ferramenta, os argumentos e o lugar de cada argumento
    Call(String, Vec<At>, Vec<Span>),
    Ite(At, Box<T>, Box<T>),
    Ret(At),
    Infer(String, Vec<At>),
    Sample(At),
    Refine {
        x: String,
        xd: String,
        d: At,
        pol: String,
        n: u32,
        els: Box<T>,
        body: Box<T>,
    },
    Atomic {
        rc: Box<T>,
        body: Box<T>,
        fx: Option<String>,
        fb: Box<T>,
        cx: Option<String>,
        cb: Box<T>,
    },
    /// o sítio (`{prazo em µs}@{posição}`) e a condição
    Await(String, Box<T>),
    For(String, At, Box<T>),
    Quant(&'static str, String, At, Box<T>),
    /// E2: a chamada com chave, a classe do provedor (0 `idempotent`, 1 `queryable`, 2 `opaque`)
    /// e o tratador de `TimeoutUnknown` do agente (o combustível e o valor do `else`), se houver
    KCall(String, Vec<At>, Vec<Span>, u8, Option<(u32, Lit)>),
}

/// O primeiro nó com mais de um caminho de execução (ou latência que depende da resposta do
/// modelo), se houver.
fn branching(t: &T) -> Option<Span> {
    match &t.k {
        K::Atom(_) | K::Prim(..) | K::Call(..) | K::Infer(..) => None,
        // E2: o `TimeoutUnknown` leva ao tratador, que pode encerrar o evento
        K::KCall(..) => Some(t.sp),
        K::Let(_, e, b) => branching(e).or_else(|| branching(b)),
        K::Ite(..)
        | K::Ret(_)
        | K::Sample(_)
        | K::Refine { .. }
        | K::Atomic { .. }
        | K::Await(..)
        | K::For(..)
        | K::Quant(..) => Some(t.sp),
    }
}

/// A primeira chamada da condição que reserva orçamento a cada avaliação além do que o E6 conta:
/// custo declarado em US$, ou ferramenta compensável (a reserva do compensador fica presa a cada
/// avaliação; revisão do conserto da E4). Só em termo sem ramos.
fn paid_call(t: &T, tools: &BTreeMap<&str, &ToolDecl>) -> Option<Span> {
    match &t.k {
        K::Call(name, _, _) => {
            tools.get(name.as_str()).filter(|d| d.usd > 0.0 || d.class == EffClass::Compensable).map(|_| t.sp)
        }
        K::Let(_, e, b) => paid_call(e, tools).or_else(|| paid_call(b, tools)),
        _ => None,
    }
}

/// E2: a primeira chamada com chave do termo, se houver.
fn kcall_in(t: &T) -> Option<Span> {
    match &t.k {
        K::KCall(..) => Some(t.sp),
        K::Let(_, e, b) | K::Ite(_, e, b) => kcall_in(e).or_else(|| kcall_in(b)),
        K::Refine { els, body, .. } => kcall_in(els).or_else(|| kcall_in(body)),
        K::Atomic { rc, body, fb, cb, .. } => {
            kcall_in(rc).or_else(|| kcall_in(body)).or_else(|| kcall_in(fb)).or_else(|| kcall_in(cb))
        }
        K::Await(_, c) | K::For(_, _, c) | K::Quant(_, _, _, c) => kcall_in(c),
        _ => None,
    }
}

fn atom(a: At, sp: Span) -> T {
    T { k: K::Atom(a), sp }
}

fn unit() -> At {
    At::L(Lit::Unit)
}

impl At {
    fn json(&self) -> Value {
        match self {
            At::V(x) => json!(["v", x]),
            At::L(Lit::Unit) => json!(["l", null]),
            At::L(Lit::Int(n)) => json!(["l", n]),
            At::L(Lit::Bool(b)) => json!(["l", b]),
            At::L(Lit::Str(s)) => json!(["l", s]),
            At::L(Lit::Ctor(c)) => json!(["l", { "ctor": c }]),
        }
    }
}

fn ats(xs: &[At]) -> Value {
    Value::Array(xs.iter().map(At::json).collect())
}

impl T {
    /// O termo no formato de `lean/Aletheia/Flow/Wire.lean`.
    pub fn json(&self) -> Value {
        match &self.k {
            K::Atom(a) => json!(["atom", a.json()]),
            K::Let(x, e, b) => json!(["let", x, e.json(), b.json()]),
            K::Prim(op, xs) => json!(["prim", op, ats(xs)]),
            K::Call(t, xs, _) => json!(["call", t, ats(xs)]),
            K::Ite(c, a, b) => json!(["ite", c.json(), a.json(), b.json()]),
            K::Ret(a) => json!(["ret", a.json()]),
            K::Infer(m, xs) => json!(["infer", m, ats(xs)]),
            K::Sample(d) => json!(["sample", d.json()]),
            K::Refine { x, xd, d, pol, n, els, body } => {
                json!(["refine", x, xd, d.json(), pol, n, els.json(), body.json()])
            }
            K::Atomic { rc, body, fx, fb, cx, cb } => json!([
                "atomic",
                rc.json(),
                body.json(),
                fx.is_some(),
                fx.clone().unwrap_or_else(|| "%_".into()),
                fb.json(),
                cx.is_some(),
                cx.clone().unwrap_or_else(|| "%_".into()),
                cb.json()
            ]),
            K::Await(s, c) => json!(["await", s, c.json()]),
            K::For(x, xs, b) => json!(["for", x, xs.json(), b.json()]),
            K::Quant(q, x, xs, b) => json!(["quant", q, x, xs.json(), b.json()]),
            K::KCall(t, xs, _, pv, h) => {
                let h = match h {
                    Some((n, w)) => json!([n, At::L(w.clone()).json()[1]]),
                    None => Value::Null,
                };
                json!(["kcall", t, ats(xs), pv, h])
            }
        }
    }

    /// O filho de índice `i`, na numeração de `chkW` (`lean/Aletheia/Flow/Why.lean`).
    pub fn child(&self, i: u64) -> Option<&T> {
        match (&self.k, i) {
            (K::Let(_, e, _), 0) => Some(e),
            (K::Let(_, _, b), 1) => Some(b),
            (K::Ite(_, a, _), 0) => Some(a),
            (K::Ite(_, _, b), 1) => Some(b),
            (K::Refine { els, .. }, 0) => Some(els),
            (K::Refine { body, .. }, 1) => Some(body),
            (K::Atomic { rc, .. }, 0) => Some(rc),
            (K::Atomic { body, .. }, 1) => Some(body),
            (K::Atomic { fb, .. }, 2) => Some(fb),
            (K::Atomic { cb, .. }, 3) => Some(cb),
            (K::Await(_, c), 0) | (K::For(_, _, c), 0) | (K::Quant(_, _, _, c), 0) => Some(c),
            _ => None,
        }
    }
}

// ================================================================ a tradução

/// Por que um handler fica fora de F.
#[derive(Clone, Debug)]
pub struct Out {
    pub why: String,
    pub span: Span,
}

type R<X> = Result<X, Out>;
type Kont<'m> = Box<dyn FnOnce(&mut Ser<'m>, At) -> R<T> + 'm>;
type KontN<'m> = Box<dyn FnOnce(&mut Ser<'m>, Vec<At>) -> R<T> + 'm>;

/// As primitivas puras da superfície (funções), que viram `prim`.
const BUILTINS: &[&str] = &["fit", "text", "join", "contains", "lower", "ascii_letters", "ascii_digits", "len"];

struct Ser<'m> {
    tools: BTreeMap<&'m str, &'m ToolDecl>,
    policies: BTreeSet<&'m str>,
    fresh: usize,
    types: BTreeMap<&'m str, &'m TypeDecl>,
    /// E2: as ferramentas cuja chave viaja num parâmetro do corpo (`ferramenta.key = "…"`)
    marked: BTreeSet<&'m str>,
    /// E2: o tratador de `TimeoutUnknown` do agente: ausente, na forma de F₂ (combustível e valor),
    /// ou fora dela (o motivo)
    handler: Option<Result<(u32, Lit), String>>,
}

/// E2: o tratador de `TimeoutUnknown` na forma de F₂:
/// `reconcile p fuel n else { transfer p; "literal" }`, com `p` o parâmetro.
///
/// F2-TYPED-EXIT: o literal pode ser também um construtor sem campos do tipo algébrico que o
/// tratador declara devolver (`-> Outcome`, `… transfer p; Review }`), desde que o nome do
/// construtor seja de um único tipo declarado. Qualquer outra forma fica fora (falha fechada).
fn handler_f2(h: &HandleClause, types: &BTreeMap<&str, &TypeDecl>) -> Result<(u32, Lit), String> {
    let bad = || {
        "tratador de `TimeoutUnknown` fora da forma de F₂ (`reconcile p fuel n else { transfer p; \"…\" }`)".to_string()
    };
    let Some(p) = h.params.first() else { return Err(bad()) };
    let b = &h.body;
    let Some(tail) = b.tail.as_ref() else { return Err(bad()) };
    if !b.stmts.is_empty() {
        return Err(bad());
    }
    let ExprKind::Reconcile { pending, fuel, els } = &tail.kind else { return Err(bad()) };
    if pending.name != p.name.name {
        return Err(bad());
    }
    let [Stmt::Expr(t)] = els.stmts.as_slice() else { return Err(bad()) };
    if !matches!(&t.kind, ExprKind::Transfer(q) if q.name == p.name.name) {
        return Err(bad());
    }
    let w = match els.tail.as_deref().map(|e| &e.kind) {
        Some(ExprKind::Str(s)) => Lit::Str(s.clone()),
        Some(ExprKind::Int(n)) => Lit::Int(*n),
        Some(ExprKind::Bool(v)) => Lit::Bool(*v),
        None => Lit::Unit,
        Some(ExprKind::Ctor { name, fields }) if fields.is_empty() => {
            nullary_ctor(&h.ret, &name.name, types).map(Lit::Ctor).ok_or_else(bad)?
        }
        _ => return Err(bad()),
    };
    Ok((*fuel, w))
}

/// F2-TYPED-EXIT: `c` resolve, sem ambiguidade, para um construtor sem campos do tipo `ret`.
/// O tipo de retorno tem de ser um nome declarado (sem rótulo nem refinamento), o construtor tem
/// de ser dele e não ter campos, e nenhum outro tipo declarado pode ter um construtor com o mesmo
/// nome (o valor no modelo leva só o nome do construtor).
fn nullary_ctor(ret: &TypeExpr, c: &str, types: &BTreeMap<&str, &TypeDecl>) -> Option<String> {
    let TypeExpr::Named(id) = ret else { return None };
    let d = types.get(id.name.as_str())?;
    let v = d.variants.iter().find(|v| v.name.name == c)?;
    if !v.fields.is_empty() {
        return None;
    }
    let owners = types.values().filter(|t| t.variants.iter().any(|v| v.name.name == c)).count();
    (owners == 1 && d.variants.iter().filter(|v| v.name.name == c).count() == 1).then(|| c.to_string())
}

/// **E2: F₂ ligado?** `ATH_FLOW_F2=1`. Desligado por padrão até a decisão do Antonio sobre a
/// hipótese da falha de transporte (seção 24 de `docs/CICLO-2.md`): com a hipótese estrita, que é
/// a provada, o `ath-flow` recusa `examples/remediate.ath` e o agente do M1, que hoje compilam sem
/// certificação. Desligado, a tradução é a da E3 e nenhum veredito do corpus muda.
pub fn f2() -> bool {
    std::env::var_os("ATH_FLOW_F2").is_some_and(|v| !v.is_empty() && v != "0")
}

/// E2: a chave não pode ter rótulo no tipo (o valor dela seria visto pelo observador).
fn key_unlabeled(t: &ToolDecl, types: &BTreeMap<&str, &TypeDecl>) -> bool {
    t.params.iter().filter(|p| p.ty.unlabeled().base_name() == "IdemKey").all(|p| {
        let (ints, confs) = all_labels(&p.ty, types);
        ints.is_empty() && confs.is_empty()
    })
}

fn out<X>(why: impl Into<String>, span: Span) -> R<X> {
    Err(Out { why: why.into(), span })
}

/// Todos os rótulos escritos num tipo: no topo, dentro de `List[…]` e nos campos dos tipos
/// algébricos declarados (recursivamente). O checker anterior só lê o rótulo do topo; um rótulo
/// aninhado (`List[Text ^ Secret, …]`, `type M = | M { b: Text ^ Secret }`) é uma declaração do
/// programa e entra no termo.
fn labels_in(
    te: &TypeExpr,
    types: &BTreeMap<&str, &TypeDecl>,
    seen: &mut BTreeSet<String>,
    ints: &mut Vec<Label>,
    confs: &mut Vec<Conf>,
) {
    match te {
        TypeExpr::Labeled(inner, l, _) => {
            ints.push(*l);
            labels_in(inner, types, seen, ints, confs);
        }
        TypeExpr::ConfLabeled(inner, c, _) => {
            confs.push(*c);
            labels_in(inner, types, seen, ints, confs);
        }
        TypeExpr::Own(inner, _) => labels_in(inner, types, seen, ints, confs),
        TypeExpr::List { elem, .. } => labels_in(elem, types, seen, ints, confs),
        TypeExpr::Named(id) => {
            if let Some(d) = types.get(id.name.as_str()) {
                if seen.insert(id.name.clone()) {
                    for v in &d.variants {
                        for f in &v.fields {
                            labels_in(&f.ty, types, seen, ints, confs);
                        }
                    }
                }
            }
        }
        TypeExpr::Refined { .. } | TypeExpr::Cap(..) => {}
    }
}

fn all_labels(te: &TypeExpr, types: &BTreeMap<&str, &TypeDecl>) -> (Vec<Label>, Vec<Conf>) {
    let (mut ints, mut confs) = (Vec::new(), Vec::new());
    labels_in(te, types, &mut BTreeSet::new(), &mut ints, &mut confs);
    (ints, confs)
}

fn int_rank(l: Label) -> u64 {
    match l {
        Label::Trusted => 0,
        Label::Endorsed => 1,
        Label::Untrusted => 2,
    }
}

fn conf_rank(c: Conf) -> u64 {
    match c {
        Conf::Public => 0,
        Conf::Internal => 1,
        Conf::Secret => 2,
    }
}

fn mentions_authorizes(e: &Expr) -> bool {
    let mut hit = false;
    let mut e = e.clone();
    e.walk_mut(&mut |x| {
        if let ExprKind::Method { recv, method, .. } = &x.kind {
            if matches!(&recv.kind, ExprKind::Var(n) if n == "s") && method.name == "authorizes" {
                hit = true;
            }
        }
    });
    hit
}

/// A ferramenta está em F? (Sem chave de idempotência, sem concessão linear no contrato e, se
/// compensável, com um compensador também em F.)
fn tool_in_f(
    tools: &BTreeMap<&str, &ToolDecl>,
    types: &BTreeMap<&str, &TypeDecl>,
    marked: &BTreeSet<&str>,
    t: &ToolDecl,
) -> Result<(), String> {
    // o ARX resolve a ferramenta antes da primitiva de mesmo nome (`call_with_site`); o checker e a
    // tradução, a primitiva antes da ferramenta: com o nome repetido, o termo não teria a chamada
    if BUILTINS.contains(&t.name.name.as_str()) || t.name.name == "sample" {
        return Err(format!("a ferramenta `{}` tem o nome de uma primitiva (o ARX chama a ferramenta)", t.name.name));
    }
    if t.keyed() && !f2() {
        return Err(format!("`{}` recebe chave de idempotência (fora de F₁; etapa E2)", t.name.name));
    }
    if t.keyed() && !key_unlabeled(t, types) {
        return Err(format!("a chave de idempotência de `{}` tem rótulo no tipo (fora de F₂)", t.name.name));
    }
    if t.keyed() && marked.contains(t.name.name.as_str()) {
        return Err(format!(
            "a chave de `{}` viaja num parâmetro do corpo (`{}.key`, fora de F₂)",
            t.name.name, t.name.name
        ));
    }
    if t.requires.as_ref().is_some_and(mentions_authorizes) {
        return Err(format!(
            "o contrato de `{}` consome concessões (`s.authorizes`, estado entre chamadas)",
            t.name.name
        ));
    }
    if t.class == EffClass::Compensable {
        let Some(c) = &t.compensator else {
            return Err(format!("`{}` é compensável sem compensador", t.name.name));
        };
        let Some(cd) = tools.get(c.name.as_str()) else {
            return Err(format!("compensador `{}` não declarado", c.name));
        };
        if cd.keyed() && !f2() {
            return Err(format!("o compensador `{}` recebe chave de idempotência", c.name));
        }
        if cd.keyed() && (!key_unlabeled(cd, types) || marked.contains(cd.name.name.as_str())) {
            return Err(format!("o compensador `{}` recebe chave de idempotência fora de F₂", c.name));
        }
        if cd.requires.as_ref().is_some_and(mentions_authorizes) {
            return Err(format!("o contrato do compensador `{}` consome concessões", c.name));
        }
    }
    Ok(())
}

/// A sonda `recover` contém, no texto, uma chamada a ferramenta compensável? (No ARX ela entra
/// no `atomic` externo; no modelo, não: fica fora de F.)
fn compensable_in(tools: &BTreeMap<&str, &ToolDecl>, e: &Expr) -> Option<Span> {
    let mut hit = None;
    let mut e = e.clone();
    e.walk_mut(&mut |x| {
        if let ExprKind::Call { callee, .. } = &x.kind {
            if tools.get(callee.name.as_str()).is_some_and(|t| t.class == EffClass::Compensable) && hit.is_none() {
                hit = Some(x.span);
            }
        }
    });
    hit
}

impl<'m> Ser<'m> {
    fn tmp(&mut self) -> String {
        self.fresh += 1;
        format!("%{}", self.fresh)
    }

    /// `let t = ex; k(t)`
    fn value(&mut self, ex: T, k: Kont<'m>) -> R<T> {
        let t = self.tmp();
        let sp = ex.sp;
        let body = k(self, At::V(t.clone()))?;
        Ok(T { k: K::Let(t, Box::new(ex), Box::new(body)), sp })
    }

    /// O termo de um bloco que devolve o próprio valor.
    fn closed_block(&mut self, b: &'m Block) -> R<T> {
        let sp = b.span;
        self.block(b, Box::new(move |_, a| Ok(atom(a, sp))))
    }

    fn closed_expr(&mut self, e: &'m Expr) -> R<T> {
        let sp = e.span;
        self.expr(e, Box::new(move |_, a| Ok(atom(a, sp))))
    }

    fn block(&mut self, b: &'m Block, k: Kont<'m>) -> R<T> {
        self.stmts(&b.stmts, &b.tail, k)
    }

    fn stmts(&mut self, ss: &'m [Stmt], tail: &'m Option<Box<Expr>>, k: Kont<'m>) -> R<T> {
        let Some((first, rest)) = ss.split_first() else {
            return match tail {
                Some(t) => self.expr(t, k),
                None => k(self, unit()),
            };
        };
        match first {
            Stmt::Let { name, value, .. } => {
                if let ExprKind::Refine { .. } = &value.kind {
                    let bind = name.name.clone();
                    return self.refine(value, Some(bind), Box::new(move |s, _| s.stmts(rest, tail, k)));
                }
                let bind = name.name.clone();
                let vsp = value.span;
                self.expr(
                    value,
                    Box::new(move |s, a| {
                        let body = s.stmts(rest, tail, k)?;
                        Ok(T { k: K::Let(bind, Box::new(atom(a, vsp)), Box::new(body)), sp: vsp })
                    }),
                )
            }
            Stmt::Expr(e) => self.expr(e, Box::new(move |s, _| s.stmts(rest, tail, k))),
        }
    }

    /// Avalia `es` da esquerda para a direita e entrega os átomos.
    fn exprs(&mut self, es: Vec<&'m Expr>, k: KontN<'m>) -> R<T> {
        let mut it = es.into_iter();
        match it.next() {
            None => k(self, Vec::new()),
            Some(e) => {
                let rest: Vec<&'m Expr> = it.collect();
                self.expr(
                    e,
                    Box::new(move |s, a| {
                        s.exprs(
                            rest,
                            Box::new(move |s, mut xs| {
                                xs.insert(0, a);
                                k(s, xs)
                            }),
                        )
                    }),
                )
            }
        }
    }

    fn prim(&mut self, op: String, args: Vec<&'m Expr>, sp: Span, k: Kont<'m>) -> R<T> {
        self.exprs(args, Box::new(move |s, xs| s.value(T { k: K::Prim(op, xs), sp }, k)))
    }

    fn refine(&mut self, e: &'m Expr, name: Option<String>, k: Kont<'m>) -> R<T> {
        let ExprKind::Refine { draft, policy, retry, els, keep } = &e.kind else { unreachable!() };
        let sp = e.span;
        let named = name.is_some();
        // indexada pelo sítio: no ARX, o veredito inclui as obrigações levantadas neste `refine`
        let mut pol = format!("{}@{}", policy.name, sp.lo);
        if let Some(kp) = keep {
            pol.push_str(&format!(
                " keeping{} {} by {}",
                if kp.all { " all" } else { "" },
                kp.field.name,
                kp.policy.name
            ));
        }
        let n = *retry;
        self.expr(
            draft,
            Box::new(move |s, d| {
                let els_t = s.closed_block(els)?;
                let x = name.unwrap_or_else(|| s.tmp());
                let xd = match keep.as_ref().and_then(|kp| kp.bind.as_ref()) {
                    Some(b) if named => b.name.clone(),
                    _ => s.tmp(),
                };
                let body = k(s, At::V(x.clone()))?;
                Ok(T { k: K::Refine { x, xd, d, pol, n, els: Box::new(els_t), body: Box::new(body) }, sp })
            }),
        )
    }

    fn expr(&mut self, e: &'m Expr, k: Kont<'m>) -> R<T> {
        let sp = e.span;
        match &e.kind {
            ExprKind::Int(n) => k(self, At::L(Lit::Int(*n))),
            ExprKind::Bool(b) => k(self, At::L(Lit::Bool(*b))),
            ExprKind::Str(s) => k(self, At::L(Lit::Str(s.clone()))),
            ExprKind::Var(n) => k(self, At::V(n.clone())),
            ExprKind::Field(recv, f) => self.prim(format!(".{}", f.name), vec![recv], sp, k),
            ExprKind::Unary(op, x) => {
                let op = match op {
                    UnOp::Not => "!",
                    UnOp::Neg => "neg",
                };
                self.prim(op.into(), vec![x], sp, k)
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), l, r) => {
                let and = *op == BinOp::And;
                self.expr(
                    l,
                    Box::new(move |s, a| {
                        let rt = s.closed_expr(r)?;
                        let short = atom(At::L(Lit::Bool(!and)), sp);
                        let ite = if and {
                            K::Ite(a, Box::new(rt), Box::new(short))
                        } else {
                            K::Ite(a, Box::new(short), Box::new(rt))
                        };
                        s.value(T { k: ite, sp }, k)
                    }),
                )
            }
            ExprKind::Binary(op, l, r) => self.prim(op.symbol().into(), vec![l, r], sp, k),
            ExprKind::Call { callee, args } => self.call(e, callee, args, k),
            ExprKind::Method { recv, method, args } => {
                if !matches!(&recv.kind, ExprKind::Var(n) if n == "s") {
                    // E2: a cunhagem vira um literal: no modelo, nada depende do valor da chave
                    if f2() && method.name == "mint" && args.is_empty() && matches!(&recv.kind, ExprKind::Var(_)) {
                        return k(self, At::L(Lit::Str("%key".into())));
                    }
                    return out(format!("`{}()` (cunhagem de chave, fora de F₁; etapa E2)", method.name), method.span);
                }
                if method.name == "authorizes" {
                    return out("`s.authorizes` (concessões, estado entre chamadas)", method.span);
                }
                self.prim(format!("s.{}", method.name), args.iter().collect(), sp, k)
            }
            ExprKind::Ctor { name, fields } => {
                let names: Vec<&str> = fields.iter().map(|(f, _)| f.name.as_str()).collect();
                let op = format!("ctor:{}{{{}}}", name.name, names.join(","));
                self.prim(op, fields.iter().map(|(_, v)| v).collect(), sp, k)
            }
            ExprKind::List(items) => self.prim("list".into(), items.iter().collect(), sp, k),
            ExprKind::If { cond, then, els } => self.expr(
                cond,
                Box::new(move |s, c| {
                    let t = s.closed_block(then)?;
                    let f = match els {
                        Some(b) => s.closed_block(b)?,
                        None => atom(unit(), sp),
                    };
                    s.value(T { k: K::Ite(c, Box::new(t), Box::new(f)), sp }, k)
                }),
            ),
            ExprKind::Match { scrut, arms } => self.expr(
                scrut,
                Box::new(move |s, x0| {
                    // o escrutínio num temporário: um bind com o nome dele não muda de onde os
                    // binds seguintes são lidos (no ARX, todos vêm do valor original)
                    let tv = s.tmp();
                    let x = At::V(tv.clone());
                    let mut acc = T { k: K::Prim("nomatch".into(), vec![x.clone()]), sp };
                    for arm in arms.iter().rev() {
                        let body = s.arm(arm, &x)?;
                        let test = s.tmp();
                        let is = T { k: K::Prim(format!("is:{}", arm.variant.name), vec![x.clone()]), sp: arm.span };
                        let ite = T { k: K::Ite(At::V(test.clone()), Box::new(body), Box::new(acc)), sp: arm.span };
                        acc = T { k: K::Let(test, Box::new(is), Box::new(ite)), sp: arm.span };
                    }
                    let acc = T { k: K::Let(tv, Box::new(atom(x0, sp)), Box::new(acc)), sp };
                    s.value(acc, k)
                }),
            ),
            ExprKind::Block(b) => {
                let t = self.closed_block(b)?;
                self.value(t, k)
            }
            ExprKind::Return(v) => self.expr(
                v,
                Box::new(move |s, a| {
                    let t = s.tmp();
                    let rest = k(s, unit())?;
                    Ok(T { k: K::Let(t, Box::new(T { k: K::Ret(a), sp }), Box::new(rest)), sp })
                }),
            ),
            ExprKind::Infer { model, out: oty, fields } => {
                let names: Vec<&str> = fields.iter().map(|(f, _)| f.name.as_str()).collect();
                // o oráculo do modelo é indexado pelo sítio: no ARX, o prompt depende do texto do
                // programa (`quote`, cabeçalhos), não só do modelo e dos campos
                let m = format!("{}|{}|{}@{}", model.name, oty.sig(), names.join(","), sp.lo);
                self.exprs(
                    fields.iter().map(|(_, v)| v).collect(),
                    Box::new(move |s, xs| s.value(T { k: K::Infer(m, xs), sp }, k)),
                )
            }
            ExprKind::Refine { .. } => self.refine(e, None, k),
            ExprKind::Quote(x) | ExprKind::Commit(x) => self.expr(x, k),
            ExprKind::Atomic { recover, body, on_failure, on_cf } => {
                if let Some(at) = compensable_in(&self.tools, recover) {
                    return out("sonda `recover` com chamada compensável (o ARX a registra no `atomic` externo)", at);
                }
                let rc = self.closed_expr(recover)?;
                // E2: o encerramento pelo tratador na sonda: o ARX a trata como sonda sem resposta,
                // e o modelo não tem esse caso
                if let Some(at) = kcall_in(&rc) {
                    return out("sonda `recover` com chamada com chave (fora de F₂)", at);
                }
                let b = self.closed_block(body)?;
                let (fx, fb) = match on_failure {
                    Some((x, blk)) => (Some(x.name.clone()), self.closed_block(blk)?),
                    None => (None, atom(unit(), sp)),
                };
                let (cx, cb) = match on_cf {
                    Some((x, blk)) => (Some(x.name.clone()), self.closed_block(blk)?),
                    None => (None, atom(unit(), sp)),
                };
                let t = T {
                    k: K::Atomic { rc: Box::new(rc), body: Box::new(b), fx, fb: Box::new(fb), cx, cb: Box::new(cb) },
                    sp,
                };
                self.value(t, k)
            }
            ExprKind::Await { cond, within } => {
                let c = self.closed_expr(cond)?;
                // E4: no ARX e no Python, a condição é avaliada de novo a cada 5 s até o prazo, e
                // as chamadas dela avançam o relógio. O número de avaliações só é constante no
                // sítio (`Orc.polls`) se o caminho da condição for um só: com ramos, a latência do
                // caminho tomado (e o número de sondagens) pode depender do dado protegido, e o
                // runtime deixa de ser instância do modelo
                if let Some(at) = branching(&c) {
                    return out(
                        "condição de `await` com ramo, `sample`, `refine` ou chamada com chave: o número de sondagens depende da latência do caminho (E4)",
                        at,
                    );
                }
                // o custo em US$ das chamadas da condição e a reserva do compensador são pagos a
                // cada avaliação, e o E6 os conta uma vez (ou nenhuma): a reserva pode falhar
                // conforme o número de avaliações (revisão da E4, A2, e do conserto)
                if let Some(at) = paid_call(&c, &self.tools) {
                    return out(
                        "condição de `await` com chamada que custa US$ ou é compensável: o E6 conta uma avaliação e o runtime reserva a cada uma (E4)",
                        at,
                    );
                }
                let site = format!("{}@{}", (within * 1e6).round() as u64, sp.lo);
                self.value(T { k: K::Await(site, Box::new(c)), sp }, k)
            }
            ExprKind::Reconcile { .. } => out("`reconcile` (fora de F₁; etapa E2)", sp),
            ExprKind::Transfer(_) => out("`transfer` (fora de F₁; etapa E2)", sp),
            ExprKind::For { var, iter, body } => {
                let v = var.name.clone();
                self.expr(
                    iter,
                    Box::new(move |s, xs| {
                        let bsp = body.span;
                        let b = s.block(body, Box::new(move |_, _| Ok(atom(unit(), bsp))))?;
                        s.value(T { k: K::For(v, xs, Box::new(b)), sp }, k)
                    }),
                )
            }
            ExprKind::Quant { op, var, iter, body } => {
                let q = op.keyword();
                let v = var.name.clone();
                self.expr(
                    iter,
                    Box::new(move |s, xs| {
                        let b = s.closed_expr(body)?;
                        s.value(T { k: K::Quant(q, v, xs, Box::new(b)), sp }, k)
                    }),
                )
            }
        }
    }

    fn arm(&mut self, arm: &'m Arm, x: &At) -> R<T> {
        let body = self.closed_expr(&arm.body)?;
        let mut t = body;
        for (b, f) in arm.binds.iter().zip(&arm.fields).rev() {
            let get = T { k: K::Prim(format!(".{}", f.name), vec![x.clone()]), sp: b.span };
            t = T { k: K::Let(b.name.clone(), Box::new(get), Box::new(t)), sp: b.span };
        }
        Ok(t)
    }

    fn call(&mut self, e: &'m Expr, callee: &'m Ident, args: &'m [Expr], k: Kont<'m>) -> R<T> {
        let sp = e.span;
        let name = callee.name.as_str();
        if let Some(t) = self.tools.get(name).copied() {
            if let Err(why) = tool_in_f(&self.tools, &self.types, &self.marked, t) {
                return out(why, callee.span);
            }
        }
        if BUILTINS.contains(&name) {
            return self.prim(name.into(), args.iter().collect(), sp, k);
        }
        if name == "sample" {
            let Some(d) = args.first() else { return out("`sample` sem argumento", sp) };
            return self.expr(d, Box::new(move |s, a| s.value(T { k: K::Sample(a), sp }, k)));
        }
        if let Some(t) = self.tools.get(name).copied() {
            if let Err(why) = tool_in_f(&self.tools, &self.types, &self.marked, t) {
                return out(why, callee.span);
            }
            let spans: Vec<Span> = args.iter().map(|a| a.span).collect();
            let tn = name.to_string();
            if t.keyed() {
                let h = match &self.handler {
                    None => None,
                    Some(Ok(h)) => Some(h.clone()),
                    Some(Err(why)) => return out(why.clone(), callee.span),
                };
                let pv = match t.provider {
                    ProviderClass::Idempotent => 0,
                    ProviderClass::Queryable => 1,
                    ProviderClass::Opaque => 2,
                };
                return self.exprs(
                    args.iter().collect(),
                    Box::new(move |s, xs| s.value(T { k: K::KCall(tn, xs, spans, pv, h), sp: callee.span }, k)),
                );
            }
            return self.exprs(
                args.iter().collect(),
                Box::new(move |s, xs| s.value(T { k: K::Call(tn, xs, spans), sp: callee.span }, k)),
            );
        }
        if self.policies.contains(name) {
            return self.prim(format!("policy:{name}"), args.iter().collect(), sp, k);
        }
        out(format!("função desconhecida `{name}`"), callee.span)
    }
}

fn tool_json(t: &ToolDecl, types: &BTreeMap<&str, &TypeDecl>) -> Value {
    let ps: Vec<Value> = t
        .params
        .iter()
        .map(|p| {
            let (ints, confs) = all_labels(&p.ty, types);
            // a exigência de integridade mais forte escrita no tipo; `^ Untrusted` só libera o
            // conteúdo e não é exigência
            let ri = ints.iter().filter(|l| **l != Label::Untrusted).map(|l| int_rank(*l)).min();
            // o canal mais baixo escrito no tipo; sem rótulo, aceita qualquer nível
            let rc = confs.iter().map(|c| conf_rank(*c)).min().unwrap_or(2);
            json!({ "ri": ri, "rc": rc })
        })
        .collect();
    // no retorno, o rótulo menos confiável e o mais secreto escritos no tipo
    let (ints, confs) = all_labels(&t.ret, types);
    json!({
        "name": t.name.name,
        "ps": ps,
        "irrev": t.class == EffClass::Irrevocable,
        "req": t.requires.is_some(),
        "comp": if t.class == EffClass::Compensable { t.compensator.as_ref().map(|c| json!(c.name)).unwrap_or(Value::Null) } else { Value::Null },
        "reti": ints.iter().map(|l| int_rank(*l)).max(),
        "retc": confs.iter().map(|c| conf_rank(*c)).max(),
    })
}

/// Os rótulos das entradas de um handler: os parâmetros do evento (sem rótulo: `Trusted` e
/// `Public`, como no checker; com rótulos aninhados, o menos confiável e o mais secreto) e as
/// capacidades do agente. No ARX, um nome repetido vale pela última ligação e o evento sombreia o
/// agente; no termo, a busca acha a primeira entrada: a ordem é a inversa da declaração.
fn handler_ctx(a: &AgentDecl, h: &Handler, types: &BTreeMap<&str, &TypeDecl>) -> Value {
    let mut ctx = Vec::new();
    for p in h.params.iter().rev() {
        let (ints, confs) = all_labels(&p.ty, types);
        let ia = ints.iter().map(|l| int_rank(*l)).max().unwrap_or(0);
        let cb = confs.iter().map(|c| conf_rank(*c)).max().unwrap_or(0);
        ctx.push(json!([p.name.name, [ia, cb]]));
    }
    for p in a.params.iter().rev() {
        let (ints, confs) = all_labels(&p.ty, types);
        let ia = ints.iter().map(|l| int_rank(*l)).max().unwrap_or(0);
        let cb = confs.iter().map(|c| conf_rank(*c)).max().unwrap_or(0);
        ctx.push(json!([p.name.name, [ia, cb]]));
    }
    Value::Array(ctx)
}

// ================================================================ o veredito

/// O estado do fluxo de um handler depois da E3.
#[derive(Clone, Debug)]
pub enum State {
    /// o handler está em F e o `ath-flow` decidiu: `ok` é o veredito de `chk`
    Certified { ok: bool },
    /// fora de F: o checker anterior decide, e o fluxo não é certificado
    Outside(String),
    /// o `ath-flow` não está disponível ou falhou: o checker anterior decide
    Unavailable(String),
}

#[derive(Clone, Debug)]
pub struct Unit {
    pub agent: String,
    pub event: String,
    pub span: Span,
    pub state: State,
}

impl Unit {
    pub fn name(&self) -> String {
        format!("{}.on {}", self.agent, self.event)
    }

    /// `certificado`, `recusado` ou `não certificado (motivo)`.
    pub fn line(&self) -> String {
        match &self.state {
            State::Certified { ok: true } => format!("fluxo `{}`: certificado", self.name()),
            State::Certified { ok: false } => format!("fluxo `{}`: recusado (ath-flow)", self.name()),
            State::Outside(w) | State::Unavailable(w) => format!("fluxo `{}`: não certificado ({w})", self.name()),
        }
    }
}

/// O binário `ath-flow`: `ATH_FLOW`; senão ao lado do executável; senão o do repositório.
pub fn binary() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ATH_FLOW") {
        return Some(PathBuf::from(p));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) {
        let p = dir.join("ath-flow");
        if p.is_file() {
            return Some(p);
        }
    }
    let p = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lean/.lake/build/bin/ath-flow"));
    p.is_file().then_some(p)
}

fn required() -> bool {
    std::env::var_os("ATH_REQUIRE_FLOW").is_some_and(|v| !v.is_empty() && v != "0")
}

/// O termo de F de cada handler do módulo (ou por que fica fora), e as declarações.
pub struct Translation {
    pub tools: Value,
    pub units: Vec<(Unit, Option<T>, Value)>,
}

pub fn translate(m: &Module) -> Translation {
    let mut tools = BTreeMap::new();
    let mut policies = BTreeSet::new();
    let mut types = BTreeMap::new();
    let mut marked = BTreeSet::new();
    for i in &m.items {
        match i {
            Item::Bind(b) => {
                for (t, _) in &b.keys {
                    marked.insert(t.name.as_str());
                }
            }
            Item::Type(t) => {
                types.insert(t.name.name.as_str(), t);
            }
            Item::Tool(t) => {
                tools.insert(t.name.name.as_str(), t);
            }
            Item::Policy(p) => {
                policies.insert(p.name.name.as_str());
            }
            _ => {}
        }
    }
    let tj: Vec<Value> = tools
        .values()
        .filter(|t| tool_in_f(&tools, &types, &marked, t).is_ok())
        .map(|t| tool_json(t, &types))
        .collect();
    let mut units = Vec::new();
    for i in &m.items {
        let Item::Agent(a) = i else { continue };
        for h in &a.handlers {
            let handler = a.handles.iter().find(|c| c.effect.name == "timeout_unknown").map(|c| handler_f2(c, &types));
            let mut s = Ser {
                tools: tools.clone(),
                policies: policies.clone(),
                fresh: 0,
                types: types.clone(),
                marked: marked.clone(),
                handler,
            };
            let unit = Unit {
                agent: a.name.name.clone(),
                event: h.event.name.clone(),
                span: h.body.span,
                state: State::Outside(String::new()),
            };
            let ctx = handler_ctx(a, h, &types);
            match s.closed_block(&h.body) {
                Ok(t) => units.push((unit, Some(t), ctx)),
                Err(o) => units.push((Unit { state: State::Outside(o.why), ..unit }, None, ctx)),
            }
        }
    }
    Translation { tools: Value::Array(tj), units }
}

/// A entrada do `ath-flow` para os handlers em F.
pub fn input(tr: &Translation) -> Value {
    let units: Vec<Value> = tr
        .units
        .iter()
        .filter_map(|(u, t, ctx)| t.as_ref().map(|t| json!({ "name": u.name(), "ctx": ctx, "term": t.json() })))
        .collect();
    json!({ "tools": tr.tools, "units": units })
}

fn run_flow(input: &Value) -> Result<Vec<Value>, String> {
    let Some(bin) = binary() else { return Err("verificador provado `ath-flow` não encontrado".into()) };
    // um diretório novo, só deste processo (`create_dir` falha se já existe), e o arquivo criado
    // nele com `create_new`: outro processo não troca o termo nem desvia a escrita por symlink
    let dir = private_dir()?;
    let path = dir.join("termo.json");
    let written = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        f.write_all(input.to_string().as_bytes())
    })();
    let r = match written {
        Ok(()) => Command::new(&bin).arg("check").arg(&path).output(),
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
    let r = r.map_err(|e| format!("não foi possível executar `{}`: {e}", bin.display()))?;
    if !r.status.success() {
        return Err(format!("`ath-flow` falhou: {}", String::from_utf8_lossy(&r.stderr).trim()));
    }
    match serde_json::from_slice::<Value>(&r.stdout) {
        Ok(Value::Array(xs)) => Ok(xs),
        _ => Err("saída do `ath-flow` ilegível".into()),
    }
}

fn private_dir() -> Result<PathBuf, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    for _ in 0..16 {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("ath-flow-{}-{nanos:x}-{n}", std::process::id()));
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        match b.create(&d) {
            Ok(()) => return Ok(d),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("não foi possível criar o diretório do termo: {e}")),
        }
    }
    Err("não foi possível criar um diretório próprio para o termo".into())
}

fn locate<'t>(t: &'t T, path: &[Value]) -> Option<&'t T> {
    let mut cur = t;
    for i in path {
        cur = cur.child(i.as_u64()?)?;
    }
    Some(cur)
}

const FLOW_CODES: &[&str] = &["E0412", "E0440"];

/// **A decisão.** Para cada handler em F, os diagnósticos E0412 (inclusive D15) e E0440 do
/// checker anterior dentro do corpo são descartados e substituídos pelo veredito do `ath-flow`.
/// Fora de F, ou sem o `ath-flow`, nada muda nos diagnósticos e o handler não é certificado.
pub fn decide(m: &Module, diags: &mut Vec<Diag>) -> Vec<Unit> {
    let tr = translate(m);
    let input = input(&tr);
    let any = tr.units.iter().any(|(_, t, _)| t.is_some());
    let verdicts = if any { Some(run_flow(&input)) } else { None };
    let mut units = Vec::new();
    let mut by_name: BTreeMap<String, Value> = BTreeMap::new();
    let failure = match &verdicts {
        Some(Ok(vs)) => {
            for v in vs {
                if let Some(n) = v.get("name").and_then(Value::as_str) {
                    by_name.insert(n.to_string(), v.clone());
                }
            }
            None
        }
        Some(Err(e)) => Some(e.clone()),
        None => None,
    };
    if let Some(e) = &failure {
        if required() {
            diags.push(
                Diag::new(
                    Stratum::E3,
                    "E0491",
                    "verificador de fluxo provado indisponível",
                    Span::default(),
                    e.clone(),
                )
                .note("ATH_REQUIRE_FLOW está ligado: sem o `ath-flow`, E0412, D15 e E0440 não são decididos pela prova")
                .help("compile `lake build ath-flow` em lean/ ou aponte ATH_FLOW para o binário"),
            );
        }
    }
    for (mut u, t, _) in tr.units {
        let Some(t) = t else {
            units.push(u);
            continue;
        };
        if let Some(e) = &failure {
            u.state = State::Unavailable(e.clone());
            units.push(u);
            continue;
        }
        let Some(v) = by_name.get(&u.name()) else {
            u.state = State::Unavailable("o `ath-flow` não devolveu veredito para o handler".into());
            units.push(u);
            continue;
        };
        let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
        // a decisão é do `ath-flow`: os diagnósticos de fluxo do checker anterior saem
        let (lo, hi) = (u.span.lo, u.span.hi);
        let inside = |d: &Diag| FLOW_CODES.contains(&d.code.as_str()) && d.span.lo >= lo && d.span.hi <= hi;
        let previous: Vec<Diag> = diags.iter().filter(|d| inside(d)).cloned().collect();
        diags.retain(|d| !inside(d));
        if !ok {
            diags.push(rejection(&u, &t, v, &previous));
        }
        u.state = State::Certified { ok };
        units.push(u);
    }
    units
}

fn rejection(u: &Unit, t: &T, v: &Value, previous: &[Diag]) -> Diag {
    let located = v.get("located").and_then(Value::as_bool).unwrap_or(false);
    let int_ok = v.get("int_ok").and_then(Value::as_bool).unwrap_or(false);
    let code = if located {
        v.get("code").and_then(Value::as_str).unwrap_or("E0490").to_string()
    } else if int_ok {
        "E0440".to_string()
    } else {
        "E0412".to_string()
    };
    let title = match code.as_str() {
        "E0412" => "fluxo de integridade violado",
        "E0440" => "fluxo de confidencialidade violado",
        _ => "fluxo recusado pelo verificador provado",
    };
    let msg = v.get("msg").and_then(Value::as_str).unwrap_or("recusa não localizada").to_string();
    let node = if located { v.get("path").and_then(Value::as_array).and_then(|p| locate(t, p)) } else { None };
    let mut span = node.map_or(u.span, |n| n.sp);
    if let (Some(n), Some(i)) = (node, v.get("arg").and_then(Value::as_u64)) {
        if let K::Call(_, _, sps) = &n.k {
            if let Some(s) = sps.get(i as usize) {
                span = *s;
            }
        }
    }
    let mut d = Diag::new(Stratum::E3, &code, title, span, msg).note(format!(
        "decidido pelo verificador provado `ath-flow` (`Aletheia.Flow.chk`, teoremas `flow_integrity` e `flow_confidentiality`) no handler `{}`",
        u.name()
    ));
    if !located {
        d = d.note("a localização da recusa não está disponível; o veredito é o do verificador provado");
    }
    // A explicação do checker anterior, quando ele apontou o mesmo lugar com o mesmo código: a
    // origem do dado e o ramo que decide. Só texto; a decisão continua a do `ath-flow`.
    // o sítio: o nó recusado e, numa chamada, os argumentos dela
    let (mut lo, mut hi) = (span.lo, span.hi);
    if let Some(T { k: K::Call(_, _, sps), sp }) = node {
        lo = lo.min(sp.lo);
        hi = sps.iter().fold(hi.max(sp.hi), |h, s| h.max(s.hi));
    }
    if let Some(p) = previous.iter().find(|p| p.code == code && p.span.lo < hi && lo < p.span.hi) {
        for n in &p.notes {
            d = d.note(n.clone());
        }
        for (s, l) in &p.secondary {
            d = d.secondary(*s, l.clone());
        }
    }
    d.help(match code.as_str() {
        "E0440" => "um dado confidencial não sai por um canal de nível mais baixo, nem decide se ele é usado",
        _ => "decida o efeito com dado confiável ou endossado (`refine … by <policy>`)",
    })
}

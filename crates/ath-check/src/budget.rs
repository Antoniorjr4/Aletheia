//! E6 — orçamento estático sob o contrato Δ (spec v0.2, seção 2.7).
//!
//! Custo de pior caminho, distinguindo caminhos que continuam (`fall`) dos que
//! saem por `return` (`ret`). Em sequência tudo soma; em alternativa toma-se o
//! máximo por componente. `refine … retry n` custa n amostras no pior caso.

use crate::check::Ctx;
use crate::diag::{Diag, Stratum};
use crate::fmt;
use ath_syntax::ast::*;
use ath_syntax::Span;

#[derive(Clone, Debug, Default)]
pub struct Cost {
    pub tok: u64,
    pub usd: f64,
    pub wall: f64,
    /// Contribuições de tempo do caminho de maior latência.
    pub trace: Vec<(String, f64)>,
}

impl Cost {
    fn add(&self, o: &Cost) -> Cost {
        Cost {
            tok: self.tok + o.tok,
            usd: self.usd + o.usd,
            wall: self.wall + o.wall,
            trace: self.trace.iter().chain(o.trace.iter()).cloned().collect(),
        }
    }

    fn max(&self, o: &Cost) -> Cost {
        Cost {
            tok: self.tok.max(o.tok),
            usd: self.usd.max(o.usd),
            wall: self.wall.max(o.wall),
            trace: if o.wall > self.wall { o.trace.clone() } else { self.trace.clone() },
        }
    }

    /// `k` repetições do mesmo custo; no traço, o laço aparece como um passo com o caminho do corpo.
    fn scale(&self, k: u32, label: &str) -> Cost {
        if k == 0 {
            return Cost::default();
        }
        let n = k as f64;
        Cost {
            tok: self.tok * k as u64,
            usd: self.usd * n,
            wall: self.wall * n,
            trace: vec![(format!("{label} ×{k} ⟨{}⟩", self.path()), self.wall * n)],
        }
    }

    pub fn path(&self) -> String {
        self.trace.iter().map(|(n, w)| format!("{} {}", n, fmt::dec(*w, 1))).collect::<Vec<_>>().join(" → ")
    }
}

fn max_opt(a: Option<Cost>, b: Option<Cost>) -> Option<Cost> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(&y)),
        (x, None) => x,
        (None, y) => y,
    }
}

#[derive(Clone, Debug)]
struct PCost {
    fall: Option<Cost>,
    ret: Option<Cost>,
}

impl PCost {
    fn zero() -> Self {
        PCost { fall: Some(Cost::default()), ret: None }
    }

    fn leaf(c: Cost) -> Self {
        PCost { fall: Some(c), ret: None }
    }

    fn seq(self, b: PCost) -> PCost {
        let fall = match (&self.fall, &b.fall) {
            (Some(x), Some(y)) => Some(x.add(y)),
            _ => None,
        };
        let via = match (&self.fall, &b.ret) {
            (Some(x), Some(y)) => Some(x.add(y)),
            _ => None,
        };
        PCost { fall, ret: max_opt(self.ret, via) }
    }

    fn alt(self, b: PCost) -> PCost {
        PCost { fall: max_opt(self.fall, b.fall), ret: max_opt(self.ret, b.ret) }
    }

    /// Julgamento de custo de um laço de `lo` a `hi` iterações sobre um corpo de custo `self`:
    ///
    /// - caminhos que continuam: β_laço ⪯ hi · β_corpo (e custo zero se o laço pode ser vazio
    ///   mesmo quando o corpo sempre sai);
    /// - caminhos que saem por `return` no corpo: (hi − 1) iterações completas e a que sai.
    ///
    /// Aninhar laços compõe por multiplicação: o corpo do laço externo já traz o custo do interno.
    fn repeat(self, lo: u32, hi: u32, label: &str) -> PCost {
        if hi == 0 {
            return PCost::zero();
        }
        let fall = match &self.fall {
            Some(f) => Some(f.scale(hi, label)),
            None if lo == 0 => Some(Cost::default()),
            None => None,
        };
        let ret = self.ret.as_ref().map(|r| match &self.fall {
            Some(f) => f.scale(hi - 1, label).add(r),
            None => r.clone(),
        });
        PCost { fall, ret }
    }

    fn diverge(self) -> PCost {
        PCost { fall: None, ret: max_opt(self.fall, self.ret) }
    }

    fn worst(self) -> Cost {
        max_opt(self.fall, self.ret).unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub struct HandlerReport {
    pub agent: String,
    pub event: String,
    pub worst: Cost,
    pub tok: Option<u64>,
    pub usd: Option<f64>,
    pub wall: Option<f64>,
}

pub fn analyze(cx: &Ctx, a: &AgentDecl, h: &Handler) -> HandlerReport {
    let worst = Walker { cx }.block(&h.body).worst();
    HandlerReport {
        agent: a.name.name.clone(),
        event: h.event.name.clone(),
        worst,
        tok: a.budget("tok").map(|v| v as u64),
        usd: a.budget("usd"),
        wall: a.budget("wall"),
    }
}

pub fn compare(r: &HandlerReport, a: &AgentDecl, diags: &mut Vec<Diag>) {
    let w = &r.worst;
    let at = a.budget_span;
    let whose = format!("pior caminho de `{}.{}` sob o contrato Δ", r.agent, r.event);
    if let Some(lim) = r.tok {
        if w.tok > lim {
            diags.push(
                Diag::new(
                    Stratum::E6,
                    "B0201",
                    "orçamento de tokens excedido",
                    at,
                    format!("pior caso: {}", fmt::tok(w.tok)),
                )
                .note(whose.clone())
                .help(format!("reduza `retry` ou o prompt, ou eleve `tok` para ≥ {}", fmt::int(w.tok))),
            );
        }
    }
    if let Some(lim) = r.usd {
        if w.usd > lim + 1e-12 {
            diags.push(
                Diag::new(
                    Stratum::E6,
                    "B0202",
                    "orçamento em dólares excedido",
                    at,
                    format!("pior caso: {}", fmt::usd(w.usd)),
                )
                .note(whose.clone())
                .help("reduza `retry` ou escolha um modelo mais barato"),
            );
        }
    }
    if let Some(lim) = r.wall {
        if w.wall > lim + 1e-9 {
            diags.push(
                Diag::new(
                    Stratum::E6,
                    "B0207",
                    "orçamento de tempo excedido",
                    at,
                    format!("pior caso: {}", fmt::secs(w.wall)),
                )
                .note(format!("caminho: {} = {}", w.path(), fmt::secs(w.wall)))
                .note(whose)
                .help(format!("reduza `retry` ou eleve `wall` para ≥ {}", fmt::dec(w.wall.ceil(), 0))),
            );
        }
    }
}

/// Tempo de contrato em µs inteiros, arredondado para cima (Ciclo 2, quinta revisão da E4). Os
/// runtimes liquidam o medidor em µs arredondados (`advance`), e o `await` conta o prazo em µs: com
/// latência ≤ contrato, o arredondamento da latência não passa do contrato arredondado para cima, e
/// o prazo arredondado não passa do prazo arredondado para cima. Com o tempo cru, o pior caminho
/// passava o somado em até 0,5 µs por avaliação. O desconto de 10⁻³ µs absorve o erro do produto
/// em `f64` (`0.1 * 1e6` não é inteiro).
pub fn us_up(x: f64) -> f64 {
    (x * 1e6 - 1e-3).ceil().max(0.0) / 1e6
}

struct Walker<'a, 'm> {
    cx: &'a Ctx<'m>,
}

impl Walker<'_, '_> {
    fn infer_cost(&self, site: Span, times: u32) -> Cost {
        let Some(isp) = self.cx.facts.draft_src.get(&site) else { return Cost::default() };
        let Some(ic) = self.cx.facts.infer_costs.get(isp) else { return Cost::default() };
        let n = times as f64;
        let label = if times > 1 { format!("infer {} ×{}", ic.model, times) } else { format!("infer {}", ic.model) };
        Cost {
            tok: times as u64 * (ic.tok_in + ic.tok_out),
            usd: n * ic.usd,
            wall: n * us_up(ic.wall),
            trace: vec![(label, n * us_up(ic.wall))],
        }
    }

    fn seq_all<'b>(&self, it: impl Iterator<Item = &'b Expr>) -> PCost {
        it.fold(PCost::zero(), |acc, x| acc.seq(self.expr(x)))
    }

    fn block(&self, b: &Block) -> PCost {
        let mut acc = PCost::zero();
        for s in &b.stmts {
            let x = match s {
                Stmt::Let { value, .. } => value,
                Stmt::Expr(x) => x,
            };
            acc = acc.seq(self.expr(x));
        }
        if let Some(t) = &b.tail {
            acc = acc.seq(self.expr(t));
        }
        acc
    }

    fn expr(&self, e: &Expr) -> PCost {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var(_) => PCost::zero(),
            ExprKind::Field(r, _) => self.expr(r),
            ExprKind::Call { callee, args } => {
                let mut acc = self.seq_all(args.iter());
                if let Some(t) = self.cx.tools.get(&callee.name) {
                    acc = acc.seq(PCost::leaf(Cost {
                        tok: 0,
                        usd: t.usd,
                        wall: us_up(t.latency),
                        trace: vec![(callee.name.clone(), us_up(t.latency))],
                    }));
                } else if callee.name == "sample" {
                    acc = acc.seq(PCost::leaf(self.infer_cost(e.span, 1)));
                }
                acc
            }
            ExprKind::Method { recv, args, .. } => self.expr(recv).seq(self.seq_all(args.iter())),
            ExprKind::Ctor { fields, .. } => self.seq_all(fields.iter().map(|(_, x)| x)),
            ExprKind::Binary(_, l, r) => self.expr(l).seq(self.expr(r)),
            ExprKind::Unary(_, v) | ExprKind::Quote(v) | ExprKind::Commit(v) => self.expr(v),
            ExprKind::If { cond, then, els } => {
                let other = els.as_ref().map(|b| self.block(b)).unwrap_or_else(PCost::zero);
                self.expr(cond).seq(self.block(then).alt(other))
            }
            ExprKind::Match { scrut, arms } => {
                let mut acc: Option<PCost> = None;
                for a in arms {
                    let c = self.expr(&a.body);
                    acc = Some(match acc {
                        None => c,
                        Some(p) => p.alt(c),
                    });
                }
                self.expr(scrut).seq(acc.unwrap_or_else(PCost::zero))
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::Return(v) => self.expr(v).diverge(),
            ExprKind::Infer { fields, .. } => self.seq_all(fields.iter().map(|(_, x)| x)),
            ExprKind::Refine { draft, retry, els, .. } => self
                .expr(draft)
                .seq(PCost::leaf(self.infer_cost(e.span, *retry)))
                .seq(PCost::zero().alt(self.block(els))),
            // Pior caminho de uma saga: o corpo inteiro executa e só então falha; seguem as
            // compensações de todos os efeitos compensáveis, a sonda de recuperação e o tratador.
            ExprKind::Atomic { recover, body, on_failure, on_cf } => {
                let success = self.block(body);
                let mut comp = Cost::default();
                for (name, t) in compensable_calls(self.cx, body) {
                    let lat = us_up(t.latency);
                    comp = comp.add(&Cost { tok: 0, usd: t.usd, wall: lat, trace: vec![(format!("{name}↩"), lat)] });
                }
                let mut handlers = PCost::zero();
                for (_, b) in on_failure.iter().chain(on_cf.iter()) {
                    handlers = handlers.alt(self.block(b));
                }
                let failure = self.block(body).seq(PCost::leaf(comp)).seq(self.expr(recover)).seq(handlers);
                success.alt(failure)
            }
            // Ciclo 2, revisões da E4 (adotado em 29/11): a condição é avaliada até ⌈prazo/5 s⌉ + 1
            // vezes; tokens e US$ pagos a cada uma. O tempo: o pior caso é uma avaliação mais o
            // prazo, em µs (`us_up`; com o tempo cru, passava em até 0,5 µs por avaliação, quinta
            // revisão). A reserva do compensador de cada avaliação entra em `compensable_calls`.
            ExprKind::Await { cond, within } => {
                let n = (within / 5.0).ceil().max(0.0) as u32 + 1;
                let mut c = self.expr(cond);
                for side in [&mut c.fall, &mut c.ret].into_iter().flatten() {
                    side.tok *= n as u64;
                    side.usd *= n as f64;
                }
                let w = us_up(*within);
                c.seq(PCost::leaf(Cost { tok: 0, usd: 0.0, wall: w, trace: vec![("await".into(), w)] }))
            }
            // Reconciliação é obrigação fora do contrato Δ (spec 2.7): não entra no pior caminho.
            ExprKind::Reconcile { .. } | ExprKind::Transfer(_) => PCost::zero(),
            ExprKind::List(items) => self.seq_all(items.iter()),
            ExprKind::For { var, iter, body } => {
                let (lo, hi) = self.bounds(e.span);
                self.expr(iter).seq(self.block(body).repeat(lo, hi, &format!("for {}", var.name)))
            }
            ExprKind::Quant { op, var, iter, body } => {
                let (lo, hi) = self.bounds(e.span);
                let q = op.keyword();
                self.expr(iter).seq(self.expr(body).repeat(lo, hi, &format!("{q} {}", var.name)))
            }
        }
    }

    fn bounds(&self, site: Span) -> (u32, u32) {
        self.cx.facts.loop_bounds.get(&site).copied().unwrap_or((0, 0))
    }
}

/// Chamadas a ferramentas compensáveis num bloco, com o compensador de cada uma.
fn compensable_calls<'m>(cx: &Ctx<'m>, b: &Block) -> Vec<(String, &'m ToolDecl)> {
    fn ex<'m>(cx: &Ctx<'m>, e: &Expr, out: &mut Vec<(String, &'m ToolDecl)>) {
        match &e.kind {
            ExprKind::Call { callee, args } => {
                if let Some(t) = cx.tools.get(&callee.name) {
                    if t.class == EffClass::Compensable {
                        if let Some(c) = t.compensator.as_ref().and_then(|c| cx.tools.get(&c.name)) {
                            out.push((c.name.name.clone(), *c));
                        }
                    }
                }
                args.iter().for_each(|a| ex(cx, a, out));
            }
            ExprKind::Block(b) => blk(cx, b, out),
            ExprKind::If { cond, then, els } => {
                ex(cx, cond, out);
                blk(cx, then, out);
                if let Some(b) = els {
                    blk(cx, b, out);
                }
            }
            ExprKind::Match { scrut, arms } => {
                ex(cx, scrut, out);
                arms.iter().for_each(|a| ex(cx, &a.body, out));
            }
            ExprKind::Field(r, _) | ExprKind::Unary(_, r) | ExprKind::Quote(r) | ExprKind::Commit(r) => ex(cx, r, out),
            // Ciclo 2, revisão do conserto da E4 (adotado em 29/11): também dentro de expressão
            // binária, construtor, método, campo de `infer`, `return`, rascunho e `else` de `refine`,
            // e na condição de `await` (uma reserva por avaliação)
            ExprKind::Binary(_, l, r) => {
                ex(cx, l, out);
                ex(cx, r, out);
            }
            ExprKind::Ctor { fields, .. } | ExprKind::Infer { fields, .. } => {
                fields.iter().for_each(|(_, v)| ex(cx, v, out))
            }
            ExprKind::Method { recv, args, .. } => {
                ex(cx, recv, out);
                args.iter().for_each(|a| ex(cx, a, out));
            }
            ExprKind::Return(v) => ex(cx, v, out),
            ExprKind::Refine { draft, els, .. } => {
                ex(cx, draft, out);
                blk(cx, els, out);
            }
            ExprKind::Await { cond, within } => {
                let n = (within / 5.0).ceil().max(0.0) as usize + 1;
                let mut inner = Vec::new();
                ex(cx, cond, &mut inner);
                for _ in 0..n {
                    out.extend(inner.iter().cloned());
                }
            }
            ExprKind::List(items) => items.iter().for_each(|a| ex(cx, a, out)),
            // Cada iteração registra seus efeitos compensáveis: o pior caso compensa `hi` vezes.
            ExprKind::For { iter, body, .. } => {
                ex(cx, iter, out);
                let hi = cx.facts.loop_bounds.get(&e.span).map_or(0, |b| b.1);
                let mut inner = Vec::new();
                blk(cx, body, &mut inner);
                for _ in 0..hi {
                    out.extend(inner.iter().cloned());
                }
            }
            ExprKind::Quant { iter, body, .. } => {
                ex(cx, iter, out);
                let hi = cx.facts.loop_bounds.get(&e.span).map_or(0, |b| b.1);
                let mut inner = Vec::new();
                ex(cx, body, &mut inner);
                for _ in 0..hi {
                    out.extend(inner.iter().cloned());
                }
            }
            _ => {}
        }
    }
    fn blk<'m>(cx: &Ctx<'m>, b: &Block, out: &mut Vec<(String, &'m ToolDecl)>) {
        for s in &b.stmts {
            let (Stmt::Let { value: e, .. } | Stmt::Expr(e)) = s;
            ex(cx, e, out);
        }
        if let Some(t) = &b.tail {
            ex(cx, t, out);
        }
    }
    let mut out = Vec::new();
    blk(cx, b, &mut out);
    out
}

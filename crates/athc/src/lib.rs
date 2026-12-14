//! Fachada do compilador: parse → estratos E0–E6 → Codex.

use ath_check::fmt;
use ath_check::{check_module, CheckResult, Diag, Stratum};
use ath_codex::Codex;
use ath_syntax::ast::Module;
use ath_syntax::span::{line_col, line_text};
use std::fmt::Write as _;

pub struct Compiled {
    pub module: Module,
    pub check: CheckResult,
    pub codex: Codex,
}

pub fn compile(src: &str) -> Result<Compiled, Vec<Diag>> {
    compile_with(src, ath_check::FlowMode::Proved)
}

/// `compile` com o modo de decisão do fluxo explícito. O compilador é `FlowMode::Proved`;
/// `FlowMode::Legacy` existe só para os testes diferenciais de runtime.
pub fn compile_with(src: &str, mode: ath_check::FlowMode) -> Result<Compiled, Vec<Diag>> {
    compile_opts(src, mode, false)
}

/// **Perfil de produção.** `compile` com o teto de entrada de cada `infer` provado em bytes
/// (`ath_check::check_module_opts`): é o que `athc check --profile prod` e `athc run --profile
/// prod` usam.
pub fn compile_prod(src: &str) -> Result<Compiled, Vec<Diag>> {
    compile_opts(src, ath_check::FlowMode::Proved, true)
}

fn compile_opts(src: &str, mode: ath_check::FlowMode, input_bytes: bool) -> Result<Compiled, Vec<Diag>> {
    let module = ath_syntax::parse_module_all(src).map_err(|errs| {
        errs.into_iter().map(|e| Diag::new(Stratum::Parse, "P0001", e.msg, e.span, "aqui")).collect::<Vec<_>>()
    })?;
    let mut module = module;
    let check = ath_check::check_module_opts(&module, mode, input_bytes);
    if !check.ok() {
        return Err(check.diags);
    }
    inline_snapshot_vars(&mut module, &check.facts.anchor_vars);
    let codex = ath_codex::address(&module)
        .map_err(|m| vec![Diag::new(Stratum::E0, ath_codex::error_code(&m), m, ath_syntax::Span::default(), "")])?;
    Ok(Compiled { module, check, codex })
}

/// Ciclo 2, E3: o estado do fluxo de cada handler (`certificado`, `recusado`, `não certificado`),
/// também para um programa recusado. Vazio se o programa não chega ao estrato E3.
pub fn flow_lines(src: &str) -> Vec<String> {
    match ath_syntax::parse_module_all(src) {
        Ok(m) => check_module(&m).flow.iter().map(|u| u.line()).collect(),
        Err(_) => Vec::new(),
    }
}

/// Hash do Codex de cada modelo declarado: a identidade do contrato Δ que o ARX grava no journal.
pub fn contract_hashes(c: &Compiled) -> std::collections::HashMap<String, String> {
    c.module
        .items
        .iter()
        .filter_map(|i| match i {
            ath_syntax::ast::Item::Model(m) => {
                c.codex.hash_of(&m.name.name).map(|h| (m.name.name.clone(), h.to_string()))
            }
            _ => None,
        })
        .collect()
}

/// As ferramentas declaradas `compensable`: a vista do núcleo do journal precisa delas para
/// reconstruir o registro da saga quando uma operação com chave fica sem resposta.
pub fn compensable_tools(m: &Module) -> std::collections::BTreeSet<String> {
    m.items
        .iter()
        .filter_map(|i| match i {
            ath_syntax::ast::Item::Tool(t) if t.class == ath_syntax::ast::EffClass::Compensable => {
                Some(t.name.name.clone())
            }
            _ => None,
        })
        .collect()
}

/// Estilo de saída: com ou sem cores ANSI.
#[derive(Clone, Copy)]
pub struct Style {
    pub color: bool,
}

impl Style {
    fn paint(&self, code: &str, s: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }
    pub fn red(&self, s: &str) -> String {
        self.paint("1;31", s)
    }
    pub fn green(&self, s: &str) -> String {
        self.paint("32", s)
    }
    pub fn blue(&self, s: &str) -> String {
        self.paint("1;34", s)
    }
    pub fn bold(&self, s: &str) -> String {
        self.paint("1", s)
    }
    pub fn yellow(&self, s: &str) -> String {
        self.paint("1;33", s)
    }
    pub fn dim(&self, s: &str) -> String {
        self.paint("2", s)
    }
}

fn underline(src: &str, lo: u32, hi: u32) -> (usize, usize, usize) {
    let (line, col) = line_col(src, lo);
    let (end_line, end_col) = line_col(src, hi);
    let text = line_text(src, line);
    let width = if end_line == line {
        end_col.saturating_sub(col).max(1)
    } else {
        text.chars().count().saturating_sub(col - 1).max(1)
    };
    (line, col, width)
}

/// Diagnóstico no estilo do rustc, com a linha de código e o trecho sublinhado.
pub fn render(src: &str, path: &str, d: &Diag, st: Style) -> String {
    render_as(src, path, d, st, st.red(&format!("error[{}]", d.code)))
}

/// Um aviso experimental (`aviso[E0453]`), no mesmo formato: não recusa o programa.
pub fn render_warning(src: &str, path: &str, d: &Diag, st: Style) -> String {
    render_as(src, path, d, st, st.yellow(&format!("aviso[{}]", d.code)))
}

fn render_as(src: &str, path: &str, d: &Diag, st: Style, head: String) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "{}: {}", head, st.bold(&d.msg));
    if d.span.hi == 0 && d.span.lo == 0 && d.code.starts_with('C') {
        return o;
    }
    let (line, col, width) = underline(src, d.span.lo, d.span.hi);
    let mut lines: Vec<usize> = vec![line];
    for (s, _) in &d.secondary {
        lines.push(line_col(src, s.lo).0);
    }
    let gw = lines.iter().max().unwrap().to_string().len();
    let pad = " ".repeat(gw);
    let _ = writeln!(o, "{pad}{} {path}:{line}:{col}", st.blue("-->"));
    let _ = writeln!(o, "{pad} {}", st.blue("|"));
    // Todas as marcas (principal e secundárias) em ordem de posição; marcas da
    // mesma linha compartilham uma única cópia da linha de código.
    let mut marks: Vec<(u32, usize, usize, usize, &str, bool)> =
        vec![(d.span.lo, line, col, width, d.label.as_str(), true)];
    for (s, label) in &d.secondary {
        let (l, c, w) = underline(src, s.lo, s.hi);
        marks.push((s.lo, l, c, w, label.as_str(), false));
    }
    marks.sort_by_key(|m| m.0);
    let mut last_line = 0;
    for (_, l, c, w, label, primary) in marks {
        if l != last_line {
            let _ = writeln!(o, "{} {} {}", st.blue(&format!("{l:>gw$}")), st.blue("|"), line_text(src, l));
            last_line = l;
        }
        let glyphs = if primary { "^" } else { "-" }.repeat(w);
        let painted =
            if primary { st.red(&format!("{glyphs} {label}")) } else { st.blue(&format!("{glyphs} {label}")) };
        let _ = writeln!(o, "{pad} {} {}{}", st.blue("|"), " ".repeat(c - 1), painted);
    }
    if !d.notes.is_empty() || d.help.is_some() {
        let _ = writeln!(o, "{pad} {}", st.blue("|"));
    }
    for n in &d.notes {
        let _ = writeln!(o, "{pad} {} {n}", st.blue("="));
    }
    if let Some(h) = &d.help {
        let _ = writeln!(o, "{pad} {} {}", st.blue("="), st.bold(&format!("ajuda: {h}")));
    }
    o
}

/// Resumo de verificação: uma linha por estrato.
pub fn summary(c: &Compiled, st: Style) -> String {
    let mut o = String::new();
    let ok = st.green("✓");
    let f = &c.check.facts;
    let _ = writeln!(o, "{ok} {:<18} {} definições, todas resolvidas", "E0 estrutura", c.check.definitions);
    let _ = writeln!(
        o,
        "{ok} {:<18} {} chave(s) IdemKey e as obrigações Pending consumidas exatamente uma vez",
        "E1 multiplicidade", f.keyed_calls
    );
    let _ = writeln!(
        o,
        "{ok} {:<18} {{{}}} cobertos por capacidades e linhas de efeito",
        "E2 efeitos",
        f.effects.iter().cloned().collect::<Vec<_>>().join(", ")
    );
    if f.atomic_blocks > 0 || f.keyed_calls > 0 {
        let comps: Vec<String> = f.compensations.iter().map(|(a, b)| format!("{a} ↩ {b}")).collect();
        let _ = writeln!(
            o,
            "{ok} {:<18} {} saga(s); compensações: {}; irrevogáveis só via commit, fora de atomic",
            "E2 sagas",
            f.atomic_blocks,
            if comps.is_empty() { "nenhuma".to_string() } else { comps.join(", ") }
        );
        if let Some(b) = f.reconcile_bound {
            let _ = writeln!(
                o,
                "  {:<18} TimeoutUnknown tratado; reconciliação fora do contrato Δ: ≤ {} por chave",
                "",
                fmt::secs(b)
            );
        }
    }
    let _ = writeln!(
        o,
        "{ok} {:<18} {} de integridade e {} de confidencialidade satisfeitas, inclusive sob pc",
        "E3 fluxo", f.integrity_checks, f.confidentiality_checks
    );
    let _ = writeln!(
        o,
        "{ok} {:<18} {} obrigação(ões) provadas por literal, campo refinado ou saída tipada",
        "E5 refinamentos", f.refinement_checks
    );
    let mut infers: Vec<_> = f.infer_costs.iter().collect();
    infers.sort_by_key(|(span, _)| span.lo);
    for (_, ic) in infers {
        let content = ic.tok_out - ic.tok_reasoning;
        let mut ceiling = if ic.out_by_type {
            format!("{} do tipo `{}`", fmt::tok(content), ic.out_ty)
        } else {
            format!("{} do max_out do modelo", fmt::tok(content))
        };
        if ic.tok_reasoning > 0 {
            ceiling.push_str(&format!(" + {} de raciocínio", fmt::tok(ic.tok_reasoning)));
        }
        let entrada = if ic.overhead > 0 {
            format!(
                "{} ({} de prompt + {} de overhead)",
                fmt::tok(ic.tok_in),
                fmt::int(ic.tok_in - ic.overhead),
                fmt::int(ic.overhead)
            )
        } else {
            fmt::tok(ic.tok_in)
        };
        let _ = writeln!(
            o,
            "  {:<18} infer {} -> {}: entrada ≤ {}{} · saída ≤ {} ({})",
            "",
            ic.model,
            ic.out_ty,
            entrada,
            if f.input_bytes { " (em bytes)" } else { "" },
            fmt::tok(ic.tok_out),
            ceiling
        );
    }
    for item in &c.module.items {
        if let ath_syntax::ast::Item::Model(m) = item {
            let Some(label) = m.contract_label() else { continue };
            let hash = c.codex.hash_of(&m.name.name).map(ath_codex::short).unwrap_or("?");
            let ov = m.prop("overhead").map(|v| format!(" · overhead {}", fmt::tok(v as u64))).unwrap_or_default();
            let _ = writeln!(o, "{ok} {:<18} `{}` = {label} #{hash}{ov}", "Δ contrato", m.name.name);
        }
    }
    for r in &c.check.reports {
        let w = &r.worst;
        let lim = |v: Option<String>| v.unwrap_or_else(|| "∞".into());
        let _ = writeln!(
            o,
            "{ok} {:<18} {}.{}: pior caminho {} · {} · {}",
            "E6 orçamento",
            r.agent,
            r.event,
            fmt::tok(w.tok),
            fmt::usd(w.usd),
            fmt::secs(w.wall)
        );
        let _ = writeln!(
            o,
            "  {:<18} ≤ [{} · {} · {}]",
            "",
            lim(r.tok.map(fmt::tok)),
            lim(r.usd.map(fmt::usd)),
            lim(r.wall.map(fmt::secs))
        );
        if !w.trace.is_empty() {
            let _ = writeln!(o, "  {:<18} {}", "", st.dim(&format!("caminho: {}", w.path())));
        }
    }
    if f.loops > 0 {
        let _ = writeln!(
            o,
            "  {:<18} {} laço(s)/quantificador(es) delimitado(s): β(laço) ⪯ teto · β(corpo), aninhados por multiplicação",
            "", f.loops
        );
    }
    let _ = writeln!(
        o,
        "{ok} {:<18} {} objetos BLAKE3, raiz #{}",
        "Codex",
        c.codex.entries.len(),
        ath_codex::short(&c.codex.root)
    );
    o
}

/// Ciclo 1: num campo de `infer`, uma variável ligada por `let` à fotografia confiável é trocada
/// pela própria expressão da fotografia (`s.inventory("k")`, `s.managed()`). O verificador já
/// resolveu o escopo e decidiu quais variáveis são essas; a troca não muda o valor (a fotografia é
/// imutável e lida uma vez) e faz os dois runtimes rotularem o campo como na forma direta.
fn inline_snapshot_vars(m: &mut Module, at: &[(ath_syntax::Span, ath_syntax::ast::Expr)]) {
    if at.is_empty() {
        return;
    }
    let mut f = |e: &mut ath_syntax::ast::Expr| {
        if matches!(e.kind, ath_syntax::ast::ExprKind::Var(_)) {
            if let Some((_, a)) = at.iter().find(|(s, _)| *s == e.span) {
                let span = e.span;
                *e = ath_syntax::ast::Expr { kind: a.kind.clone(), span };
            }
        }
    };
    for it in &mut m.items {
        if let ath_syntax::ast::Item::Agent(ag) = it {
            for h in &mut ag.handlers {
                h.body.walk_mut(&mut f);
            }
            for h in &mut ag.handles {
                h.body.walk_mut(&mut f);
            }
        }
    }
}

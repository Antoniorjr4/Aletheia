//! Codex: cada definição vira uma forma canônica (s-expressão) endereçada pelo
//! hash BLAKE3 do seu conteúdo. Referências a outras definições entram pelo
//! hash delas (DAG de Merkle); nomes de definições e de variáveis locais são
//! metadados — renomear não muda nenhum hash.

use ath_syntax::ast::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

pub const DOMAIN: &str = "ath0";

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub kind: &'static str,
    pub hash: String,
    pub canon: String,
    pub deps: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Codex {
    pub entries: Vec<Entry>,
    /// Hash da raiz do módulo: liga cada nome ao hash da sua definição.
    pub root: String,
}

impl Codex {
    pub fn hash_of(&self, name: &str) -> Option<&str> {
        self.entries.iter().find(|e| e.name == name).map(|e| e.hash.as_str())
    }
}

pub fn short(hash: &str) -> &str {
    &hash[..hash.len().min(12)]
}

fn digest(s: &str) -> String {
    blake3::hash(format!("{DOMAIN}\n{s}").as_bytes()).to_hex().to_string()
}

pub fn address(m: &Module) -> Result<Codex, String> {
    address_with(m, true)
}

/// `address` sem as recusas da E7.1-R (política que chama a si mesma, cadeia funda demais). Só para
/// os testes da defesa dos runtimes, que precisam executar o que o compilador recusa.
#[doc(hidden)]
pub fn address_unchecked(m: &Module) -> Result<Codex, String> {
    address_with(m, false)
}

fn address_with(m: &Module, enforce: bool) -> Result<Codex, String> {
    let items: HashMap<&str, &Item> = m.items.iter().map(|i| (i.name(), i)).collect();
    let mut owner: HashMap<String, String> = HashMap::new();
    for item in &m.items {
        if let Item::Type(t) = item {
            for v in &t.variants {
                owner.insert(v.name.name.clone(), t.name.name.clone());
            }
        }
    }
    let mut deps: HashMap<String, Vec<String>> = HashMap::new();
    let mut selfcalls: HashSet<String> = HashSet::new();
    let mut calls: HashMap<String, HashMap<String, u64>> = HashMap::new();
    for item in &m.items {
        let mut d = Vec::new();
        Deps { items: &items, owner: &owner, out: &mut d }.item(item);
        // (Sprint 1) antes de tirar as repetições: quantas vezes cada definição é citada
        if matches!(item, Item::Policy(_)) {
            let mut c: HashMap<String, u64> = HashMap::new();
            for n in &d {
                *c.entry(n.clone()).or_default() += 1;
            }
            calls.insert(item.name().to_string(), c);
        }
        d.sort();
        d.dedup();
        // **E7.1-R.** A referência a si mesmo sai do grafo: um tipo pode citar a si mesmo, e a forma
        // canônica a escreve como `?nome`. Por isso o `visit` abaixo nunca via a autorrecursão de uma
        // política; ela fica registrada em `selfcalls` e é recusada por `policy_graph`.
        if matches!(item, Item::Policy(_)) && d.iter().any(|n| n == item.name()) {
            selfcalls.insert(item.name().to_string());
        }
        d.retain(|n| n != item.name());
        deps.insert(item.name().to_string(), d);
    }
    if enforce {
        policy_graph(m, &deps, &selfcalls, &calls)?;
    }

    let mut hashes: HashMap<String, String> = HashMap::new();
    let mut entries = Vec::new();
    let mut state: HashMap<String, u8> = HashMap::new();
    for item in &m.items {
        visit(item.name(), &items, &deps, &owner, &mut state, &mut hashes, &mut entries)?;
    }

    let mut root_src = String::from("(module");
    let sorted: BTreeMap<&str, &Entry> = entries.iter().map(|e| (e.name.as_str(), e)).collect();
    for (name, e) in sorted {
        let _ = write!(root_src, " ({} {:?} {})", e.kind, name, e.hash);
    }
    root_src.push(')');
    let root = digest(&root_src);
    let order: HashMap<&str, usize> = m.items.iter().enumerate().map(|(i, it)| (it.name(), i)).collect();
    entries.sort_by_key(|e| order.get(e.name.as_str()).copied().unwrap_or(usize::MAX));
    Ok(Codex { entries, root })
}

/// **E7.1-R: o limite das cadeias de políticas.** Uma política que chama outra, que chama outra…:
/// a profundidade é o número de políticas ativas ao mesmo tempo no caminho mais longo. O grafo já é
/// acíclico aqui (`visit`). Os runtimes avaliam a chamada na própria pilha, e o limite é o mesmo
/// neles (`R0112`): um programa aceito nunca chega ao `R0112`. O limite conta políticas, não a
/// pilha do processo: o aninhamento de expressões dentro de cada corpo soma à pilha e não é medido
/// aqui (dívida declarada em `docs/E7-1-R.md`).
pub const POLICY_DEPTH_MAX: usize = 64;

/// **Sprint 1: o combustível das políticas.** O número de avaliações de política que **uma**
/// decisão (um `refine`, um `requires`, uma chamada no programa) pode disparar. O limite de
/// profundidade trata a pilha, não o tempo: `L_n = L_{n-2} && L_{n-1}` com 64 níveis é raso e
/// dispara ~10^13 avaliações. O verificador soma o pior caso pelas citações de cada corpo
/// (`C0003`); os runtimes contam as avaliações de fato e param no mesmo número (`R0113`), com o
/// que cobrem também o que a soma estática não vê (um quantificador repete o corpo).
pub const POLICY_CALLS_MAX: u64 = 1_000_000;

/// O código do diagnóstico de um erro de `address`.
pub fn error_code(msg: &str) -> &'static str {
    if msg.starts_with("avaliação de políticas grande demais") {
        "C0003"
    } else if msg.starts_with("cadeia de políticas") {
        "C0002"
    } else {
        "C0001"
    }
}

/// **E7.1-R: o grafo de chamadas entre políticas.** Recusa a política que chama a si mesma, os
/// ciclos de qualquer tamanho e as cadeias mais fundas que `POLICY_DEPTH_MAX`. Roda antes do
/// `visit`, com pilha explícita: o `visit` é recursivo, e uma cadeia de milhares de políticas
/// estouraria a pilha do próprio compilador antes de ser medida. Depois daqui, o `visit` desce no
/// máximo `POLICY_DEPTH_MAX` níveis por políticas.
fn policy_graph(
    m: &Module,
    deps: &HashMap<String, Vec<String>>,
    selfcalls: &HashSet<String>,
    calls: &HashMap<String, HashMap<String, u64>>,
) -> Result<(), String> {
    const UNSUPPORTED: &str = "(recursão entre definições não é suportada no Marco Zero)";
    // na ordem do módulo: o diagnóstico é determinístico
    let order: Vec<&str> = m
        .items
        .iter()
        .filter_map(|i| if let Item::Policy(p) = i { Some(p.name.name.as_str()) } else { None })
        .collect();
    if let Some(p) = order.iter().find(|p| selfcalls.contains(**p)) {
        return Err(format!("ciclo de definições envolvendo `{p}`: a política chama a si mesma {UNSUPPORTED}"));
    }
    let policies: HashSet<&str> = order.iter().copied().collect();
    let callees = |p: &str| -> Vec<&str> {
        deps.get(p).map(|d| d.iter().map(String::as_str).filter(|n| policies.contains(n)).collect()).unwrap_or_default()
    };
    // busca em profundidade iterativa: 1 = em visita, 2 = pronta (com a profundidade)
    let mut state: HashMap<&str, u8> = HashMap::new();
    let mut depth: HashMap<&str, usize> = HashMap::new();
    let mut worst: Option<(&str, usize)> = None;
    // (Sprint 1) o pior número de avaliações de política que uma chamada a cada uma dispara
    let mut cost: HashMap<&str, u64> = HashMap::new();
    let mut heavy: Option<(&str, u64)> = None;
    for &start in &order {
        if state.contains_key(start) {
            continue;
        }
        let mut stack: Vec<(&str, Vec<&str>, usize)> = vec![(start, callees(start), 0)];
        state.insert(start, 1);
        while let Some((node, kids, next)) = stack.last_mut() {
            if let Some(&k) = kids.get(*next) {
                *next += 1;
                match state.get(k) {
                    Some(2) => {}
                    Some(_) => return Err(format!("ciclo de definições envolvendo `{k}` {UNSUPPORTED}")),
                    None => {
                        state.insert(k, 1);
                        stack.push((k, callees(k), 0));
                    }
                }
            } else {
                let d = 1 + kids.iter().map(|k| depth[k]).max().unwrap_or(0);
                let node = *node;
                depth.insert(node, d);
                let mult = |k: &str| calls.get(node).and_then(|c| c.get(k)).copied().unwrap_or(1);
                let c = kids.iter().fold(1u64, |a, k| a.saturating_add(mult(k).saturating_mul(cost[k])));
                cost.insert(node, c);
                if c > POLICY_CALLS_MAX && heavy.is_none() {
                    heavy = Some((node, c));
                }
                state.insert(node, 2);
                if d > POLICY_DEPTH_MAX && worst.is_none_or(|(_, w)| d > w) {
                    worst = Some((node, d));
                }
                stack.pop();
            }
        }
    }
    if let Some((p, d)) = worst {
        return Err(format!(
            "cadeia de políticas com {d} níveis a partir de `{p}` (o limite é {POLICY_DEPTH_MAX}: os runtimes avaliam cada chamada na própria pilha)"
        ));
    }
    match heavy {
        Some((p, c)) => Err(format!(
            "avaliação de políticas grande demais a partir de `{p}`: {} chamadas no pior caso (o limite é {POLICY_CALLS_MAX}: um grafo acíclico em que cada política chama várias outras cresce exponencialmente)",
            if c == u64::MAX { "mais de 2^64".to_string() } else { c.to_string() }
        )),
        None => Ok(()),
    }
}

fn visit(
    name: &str,
    items: &HashMap<&str, &Item>,
    deps: &HashMap<String, Vec<String>>,
    owner: &HashMap<String, String>,
    state: &mut HashMap<String, u8>,
    hashes: &mut HashMap<String, String>,
    entries: &mut Vec<Entry>,
) -> Result<(), String> {
    match state.get(name) {
        Some(2) => return Ok(()),
        Some(1) => {
            return Err(format!(
                "ciclo de definições envolvendo `{name}` (recursão entre definições não é suportada no Marco Zero)"
            ))
        }
        _ => {}
    }
    state.insert(name.to_string(), 1);
    for d in &deps[name] {
        visit(d, items, deps, owner, state, hashes, entries)?;
    }
    let item = items[name];
    let mut c = Canon { hashes, owner, locals: Vec::new(), out: String::new() };
    c.item(item);
    let canon = c.out;
    let hash = digest(&canon);
    hashes.insert(name.to_string(), hash.clone());
    entries.push(Entry { name: name.to_string(), kind: item.kind(), hash, canon, deps: deps[name].clone() });
    state.insert(name.to_string(), 2);
    Ok(())
}

/// Grava o Codex em disco: `objects/<hash>` com a forma canônica e `names` com o índice.
pub fn write_store(c: &Codex, dir: &Path) -> std::io::Result<()> {
    let objects = dir.join("objects");
    std::fs::create_dir_all(&objects)?;
    let mut index = String::new();
    for e in &c.entries {
        std::fs::write(objects.join(&e.hash), &e.canon)?;
        let _ = writeln!(index, "{}\t{}\t{}", e.kind, e.name, e.hash);
    }
    let _ = writeln!(index, "root\t-\t{}", c.root);
    std::fs::write(dir.join("names"), index)
}

// ------------------------------------------------------------------ dependências

struct Deps<'a> {
    items: &'a HashMap<&'a str, &'a Item>,
    owner: &'a HashMap<String, String>,
    out: &'a mut Vec<String>,
}

impl Deps<'_> {
    fn name(&mut self, n: &str) {
        if self.items.contains_key(n) {
            self.out.push(n.to_string());
        }
    }

    fn variant(&mut self, v: &str) {
        if let Some(t) = self.owner.get(v) {
            self.out.push(t.clone());
        }
    }

    fn ty(&mut self, t: &TypeExpr) {
        match t {
            TypeExpr::Named(id) => self.name(&id.name),
            TypeExpr::Refined { .. } | TypeExpr::Cap(..) => {}
            TypeExpr::Labeled(inner, ..) | TypeExpr::ConfLabeled(inner, ..) | TypeExpr::Own(inner, _) => self.ty(inner),
            TypeExpr::List { elem, .. } => self.ty(elem),
        }
    }

    fn item(&mut self, item: &Item) {
        match item {
            Item::Type(d) => d.variants.iter().flat_map(|v| &v.fields).for_each(|f| self.ty(&f.ty)),
            // a autoridade tipada depende das testemunhas que cita (o hash delas entra no dela)
            Item::Authority(d) => d.clock.iter().chain(&d.outcomes).for_each(|w| self.name(&w.name)),
            Item::Model(_) | Item::Witness(_) => {}
            // a ligação depende das ferramentas que liga
            Item::Bind(d) => {
                d.routes.iter().for_each(|(t, _)| self.name(&t.name));
                d.calls.iter().for_each(|(t, _)| self.name(&t.name));
            }
            Item::Tool(d) => {
                d.params.iter().for_each(|p| self.ty(&p.ty));
                self.ty(&d.ret);
                if let Some(c) = &d.compensator {
                    self.name(&c.name);
                }
                if let Some(req) = &d.requires {
                    self.expr(req);
                }
            }
            Item::Policy(d) => {
                d.params.iter().for_each(|p| self.ty(&p.ty));
                self.ty(&d.ret);
                self.expr(&d.body);
            }
            Item::Agent(d) => {
                d.params.iter().for_each(|p| self.ty(&p.ty));
                for h in &d.handlers {
                    h.params.iter().for_each(|p| self.ty(&p.ty));
                    self.ty(&h.ret);
                    self.block(&h.body);
                }
                for h in &d.handles {
                    h.params.iter().for_each(|p| self.ty(&p.ty));
                    self.ty(&h.ret);
                    self.block(&h.body);
                }
            }
        }
    }

    fn block(&mut self, b: &Block) {
        for s in &b.stmts {
            match s {
                Stmt::Let { value, .. } => self.expr(value),
                Stmt::Expr(e) => self.expr(e),
            }
        }
        if let Some(t) = &b.tail {
            self.expr(t);
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var(_) => {}
            ExprKind::Field(r, _) => self.expr(r),
            ExprKind::Call { callee, args } => {
                self.name(&callee.name);
                args.iter().for_each(|a| self.expr(a));
            }
            ExprKind::Method { recv, args, .. } => {
                self.expr(recv);
                args.iter().for_each(|a| self.expr(a));
            }
            ExprKind::Ctor { name, fields } => {
                self.variant(&name.name);
                fields.iter().for_each(|(_, x)| self.expr(x));
            }
            ExprKind::Binary(_, l, r) => {
                self.expr(l);
                self.expr(r);
            }
            ExprKind::Unary(_, v) | ExprKind::Quote(v) | ExprKind::Commit(v) | ExprKind::Return(v) => self.expr(v),
            ExprKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(b) = els {
                    self.block(b);
                }
            }
            ExprKind::Match { scrut, arms } => {
                self.expr(scrut);
                for a in arms {
                    self.variant(&a.variant.name);
                    self.expr(&a.body);
                }
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::Infer { model, out, fields } => {
                self.name(&model.name);
                self.ty(out);
                fields.iter().for_each(|(_, x)| self.expr(x));
            }
            ExprKind::Refine { draft, policy, els, keep, .. } => {
                self.expr(draft);
                self.name(&policy.name);
                if let Some(k) = keep {
                    self.name(&k.policy.name);
                }
                self.block(els);
            }
            ExprKind::Atomic { recover, body, on_failure, on_cf } => {
                self.expr(recover);
                self.block(body);
                for (_, b) in on_failure.iter().chain(on_cf.iter()) {
                    self.block(b);
                }
            }
            ExprKind::Await { cond, .. } => self.expr(cond),
            ExprKind::Reconcile { els, .. } => self.block(els),
            ExprKind::Transfer(_) => {}
            ExprKind::List(items) => items.iter().for_each(|x| self.expr(x)),
            ExprKind::For { iter, body, .. } => {
                self.expr(iter);
                self.block(body);
            }
            ExprKind::Quant { iter, body, .. } => {
                self.expr(iter);
                self.expr(body);
            }
        }
    }
}

// ------------------------------------------------------------------ forma canônica

struct Canon<'a> {
    hashes: &'a HashMap<String, String>,
    owner: &'a HashMap<String, String>,
    locals: Vec<String>,
    out: String,
}

impl Canon<'_> {
    fn w(&mut self, s: &str) {
        self.out.push_str(s);
    }

    fn reference(&mut self, n: &str) {
        match self.hashes.get(n) {
            Some(h) => {
                let h = h.clone();
                let _ = write!(self.out, "@{h}");
            }
            None => {
                let _ = write!(self.out, "?{n}");
            }
        }
    }

    fn var(&mut self, n: &str) {
        match self.locals.iter().rev().position(|l| l == n) {
            Some(i) => {
                let _ = write!(self.out, "#{i}");
            }
            None => self.reference(n),
        }
    }

    fn ty(&mut self, t: &TypeExpr) {
        match t {
            TypeExpr::Named(id) => match id.name.as_str() {
                "Int" | "Bool" | "Text" | "Unit" | "IdemKey" => self.w(&id.name),
                n => self.reference(n),
            },
            TypeExpr::Refined { base, lo, hi, .. } => {
                let b = |x: &Option<i64>| x.map(|n| n.to_string()).unwrap_or_else(|| "_".into());
                let _ = write!(self.out, "({} {} {})", base.name, b(lo), b(hi));
            }
            TypeExpr::Cap(effs, _) => {
                let mut names: Vec<&str> = effs.iter().map(|e| e.name.as_str()).collect();
                names.sort();
                names.dedup();
                let _ = write!(self.out, "(cap {})", names.join(" "));
            }
            TypeExpr::Labeled(inner, l, _) => {
                let _ = write!(self.out, "(lab {} ", l.name());
                self.ty(inner);
                self.w(")");
            }
            TypeExpr::ConfLabeled(inner, c, _) => {
                let _ = write!(self.out, "(conf {} ", c.name());
                self.ty(inner);
                self.w(")");
            }
            TypeExpr::Own(inner, _) => {
                self.w("(own ");
                self.ty(inner);
                self.w(")");
            }
            TypeExpr::List { elem, lo, hi, .. } => {
                self.w("(list ");
                self.ty(elem);
                let _ = write!(self.out, " {lo} {hi})");
            }
        }
    }

    fn params(&mut self, ps: &[Param]) {
        self.w("(params");
        for p in ps {
            self.w(" ");
            self.ty(&p.ty);
        }
        self.w(")");
    }

    fn effects(&mut self, effs: &[Ident]) {
        let mut names: Vec<&str> = effs.iter().map(|e| e.name.as_str()).collect();
        names.sort();
        names.dedup();
        let _ = write!(self.out, "(effects {})", names.join(" "));
    }

    fn item(&mut self, item: &Item) {
        match item {
            Item::Type(d) => {
                self.w("(type");
                for v in &d.variants {
                    let _ = write!(self.out, " (variant {}", v.name.name);
                    for f in &v.fields {
                        let _ = write!(self.out, " ({} ", f.name.name);
                        self.ty(&f.ty);
                        self.w(")");
                    }
                    self.w(")");
                }
                self.w(")");
            }
            // A chave da autoridade entra no hash: trocar de autoridade é trocar de programa.
            // Forma tipada (RC4): serialização canônica, independente da ordem e da grafia da
            // declaração. As operações vão ordenadas; as testemunhas, pela chave e tolerância (o
            // nome é só um rótulo); o nível de garantia vai explícito.
            Item::Authority(d) if d.typed => {
                let mut ops = d.ops.clone().unwrap_or_default();
                ops.sort();
                ops.dedup();
                let wit = |r: &Option<Ident>| {
                    r.as_ref()
                        .and_then(|r| self.hashes.get(&r.name))
                        .map(|h| format!("#{h}"))
                        .unwrap_or_else(|| "none".into())
                };
                let (clock, outcomes) = (wit(&d.clock), wit(&d.outcomes));
                let _ = write!(
                    self.out,
                    "(authority/typed {:?} (guarantee {}) (ops {}) (max_age {:?}) (ledger {}) (clock {clock}) (outcomes {outcomes}))",
                    d.key,
                    d.guarantee().tag(),
                    ops.join(" "),
                    d.max_age,
                    if d.anchored { "anchored" } else { "local" }
                );
            }
            Item::Witness(d) => {
                let _ = write!(self.out, "(witness {:?} {:?})", d.key, d.tolerance);
            }
            // RC5: a ligação é identidade do programa (o endpoint, o nome do segredo e as rotas;
            // nunca um valor do ambiente). As rotas em ordem de ferramenta: a ordem de escrita
            // não muda o hash.
            Item::Bind(d) => {
                let _ = write!(self.out, "(bind {:?} (auth {:?}) (status {:?})", d.url, d.auth, d.status);
                let mut routes: Vec<_> = d.routes.iter().collect();
                routes.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                for (t, r) in routes {
                    let _ = write!(self.out, " (route ");
                    self.reference(&t.name);
                    let _ = write!(self.out, " {:?} {:?} {:?})", r.method, r.path, r.field);
                }
                // v1.0-RC6: só aparecem quando declarados (as raízes das RC anteriores não mudam)
                let mut keys: Vec<_> = d.keys.iter().collect();
                keys.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                for (t, p) in keys {
                    let _ = write!(self.out, " (key ");
                    self.reference(&t.name);
                    let _ = write!(self.out, " {p:?})");
                }
                let mut settles: Vec<_> = d.settles.iter().collect();
                settles.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                for (t, n) in settles {
                    let _ = write!(self.out, " (settle ");
                    self.reference(&t.name);
                    let _ = write!(self.out, " {n})");
                }
                let mut finds: Vec<_> = d.finds.iter().collect();
                finds.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                for (t, r) in finds {
                    let _ = write!(self.out, " (find ");
                    self.reference(&t.name);
                    let _ = write!(self.out, " {:?} {:?} {:?})", r.method, r.path, r.field);
                }
                // Λgent-01, A2: só aparecem quando declarados (as raízes anteriores não mudam)
                if d.form {
                    let _ = write!(self.out, " (body \"form\")");
                }
                let mut sends: Vec<_> = d.sends.iter().collect();
                sends.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                for (t, f) in sends {
                    let _ = write!(self.out, " (send ");
                    self.reference(&t.name);
                    let _ = write!(self.out, " {f:?})");
                }
                let mut expects: Vec<_> = d.expects.iter().collect();
                expects.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                for (t, (k, v)) in expects {
                    let _ = write!(self.out, " (expect ");
                    self.reference(&t.name);
                    let _ = write!(self.out, " {k:?} {v:?})");
                }
                let mut replays: Vec<_> = d.replays.iter().collect();
                replays.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                for (t, r) in replays {
                    let _ = write!(self.out, " (replay ");
                    self.reference(&t.name);
                    let _ = write!(self.out, " {:?} {:?})", r.header, r.refused);
                }
                let mut windows: Vec<_> = d.windows.iter().collect();
                windows.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                for (t, n) in windows {
                    let _ = write!(self.out, " (window ");
                    self.reference(&t.name);
                    let _ = write!(self.out, " {n})");
                }
                // v1.0-RC9: a ligação MCP (o comando do servidor é configuração: entra só a
                // referência, como a url; o nome do segredo e a variável que o recebe; os
                // argumentos de configuração por nome; as chamadas)
                if let Some(m) = &d.mcp {
                    let _ = write!(self.out, " (mcp {m:?} (as {:?})", d.secret_as);
                    let mut args: Vec<_> = d.args.iter().collect();
                    args.sort_by(|a, b| a.0.name.cmp(&b.0.name));
                    for (n, v) in args {
                        let _ = write!(self.out, " (arg {:?} {v:?})", n.name);
                    }
                    let mut calls: Vec<_> = d
                        .calls
                        .iter()
                        .map(|(t, c)| ("call", t, c))
                        .chain(d.call_finds.iter().map(|(t, c)| ("find", t, c)))
                        .collect();
                    calls.sort_by(|a, b| (a.1.name.as_str(), a.0).cmp(&(b.1.name.as_str(), b.0)));
                    for (kind, t, c) in calls {
                        let _ = write!(self.out, " ({kind} ");
                        self.reference(&t.name);
                        let _ =
                            write!(self.out, " {:?} {:?} {:?} {:?} {})", c.tool, c.args, c.list, c.path, c.projected);
                    }
                    let _ = write!(self.out, ")");
                }
                let _ = write!(self.out, ")");
            }
            Item::Authority(d) => {
                let _ = write!(self.out, "(authority {:?}", d.key);
                // os vínculos também são identidade do programa (só aparecem quando declarados:
                // o hash de um módulo do RC2 não muda)
                if d.bound() {
                    let _ = write!(self.out, " (ops {:?}) (max_age {:?}) (anchored {})", d.ops, d.max_age, d.anchored);
                }
                let _ = write!(self.out, ")");
            }
            Item::Model(d) => {
                // O contrato Δ inteiro (números e identidade versionada) entra no hash: mudar o
                // overhead, a versão ou o provedor é mudar de contrato.
                let mut props: Vec<(&str, String)> =
                    d.props.iter().map(|p| (p.key.name.as_str(), p.value.to_string())).collect();
                props.extend(d.meta.iter().map(|(k, v)| (k.name.as_str(), format!("{v:?}"))));
                props.sort_by(|a, b| a.0.cmp(b.0));
                self.w("(model");
                for (k, v) in props {
                    let _ = write!(self.out, " ({k} {v})");
                }
                self.w(")");
            }
            Item::Tool(d) => {
                let _ = write!(self.out, "(tool (host {:?}) ", d.name.name);
                self.params(&d.params);
                self.w(" (ret ");
                self.ty(&d.ret);
                self.w(") ");
                self.effects(&d.effects);
                let _ = write!(self.out, " {}", d.class.name());
                if let Some(c) = &d.compensator {
                    self.w(" (by ");
                    self.reference(&c.name);
                    self.w(")");
                }
                let _ = write!(self.out, " (provider {}) (latency {}) (usd {})", d.provider.name(), d.latency, d.usd);
                // o contrato `requires` é parte da identidade da ferramenta (Rev12); ausente, a
                // forma canônica é a de antes, byte a byte
                if let Some(req) = &d.requires {
                    self.w(" (requires ");
                    for p in &d.params {
                        self.locals.push(p.name.name.clone());
                    }
                    self.expr(req);
                    self.locals.clear();
                    self.w(")");
                }
                // a cota também é identidade (Sprint 1); ausente, a forma é a de antes
                if let Some((n, per)) = d.quota {
                    let _ = write!(self.out, " (quota {n}");
                    if let Some(w) = per {
                        let _ = write!(self.out, " {w}");
                    }
                    self.w(")");
                }
                self.w(")");
            }
            Item::Policy(d) => {
                self.w("(policy ");
                self.params(&d.params);
                self.w(" (ret ");
                self.ty(&d.ret);
                self.w(") ");
                for p in &d.params {
                    self.locals.push(p.name.name.clone());
                }
                self.expr(&d.body);
                self.locals.clear();
                self.w(")");
            }
            Item::Agent(d) => {
                self.w("(agent ");
                self.params(&d.params);
                let mut budget: Vec<(&str, f64)> = d.budget.iter().map(|p| (p.key.name.as_str(), p.value)).collect();
                budget.sort_by(|a, b| a.0.cmp(b.0));
                self.w(" (budget");
                for (k, v) in budget {
                    let _ = write!(self.out, " ({k} {v})");
                }
                self.w(")");
                for p in &d.params {
                    self.locals.push(p.name.name.clone());
                }
                for h in &d.handlers {
                    let _ = write!(self.out, " (on {:?} ", h.event.name);
                    self.params(&h.params);
                    self.w(" (ret ");
                    self.ty(&h.ret);
                    self.w(") ");
                    self.effects(&h.effects);
                    self.w(" ");
                    let depth = self.locals.len();
                    for p in &h.params {
                        self.locals.push(p.name.name.clone());
                    }
                    self.block(&h.body);
                    self.locals.truncate(depth);
                    self.w(")");
                }
                for h in &d.handles {
                    let _ = write!(self.out, " (handle {:?} ", h.effect.name);
                    self.params(&h.params);
                    self.w(" (ret ");
                    self.ty(&h.ret);
                    self.w(") ");
                    let depth = self.locals.len();
                    for p in &h.params {
                        self.locals.push(p.name.name.clone());
                    }
                    self.block(&h.body);
                    self.locals.truncate(depth);
                    self.w(")");
                }
                self.locals.clear();
                self.w(")");
            }
        }
    }

    fn block(&mut self, b: &Block) {
        let depth = self.locals.len();
        self.w("(block");
        for s in &b.stmts {
            self.w(" ");
            match s {
                Stmt::Let { name, value, .. } => {
                    self.w("(let ");
                    self.expr(value);
                    self.w(")");
                    self.locals.push(name.name.clone());
                    // v1.0-RC8: `keeping … as nome` liga um segundo local, logo depois
                    if let ExprKind::Refine { keep: Some(Keep { bind: Some(b), .. }), .. } = &value.kind {
                        self.locals.push(b.name.clone());
                    }
                }
                Stmt::Expr(e) => self.expr(e),
            }
        }
        if let Some(t) = &b.tail {
            self.w(" ");
            self.expr(t);
        }
        self.w(")");
        self.locals.truncate(depth);
    }

    fn list(&mut self, es: &[Expr]) {
        for e in es {
            self.w(" ");
            self.expr(e);
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Int(n) => {
                let _ = write!(self.out, "{n}");
            }
            ExprKind::Bool(b) => {
                let _ = write!(self.out, "{b}");
            }
            ExprKind::Str(s) => {
                let _ = write!(self.out, "{s:?}");
            }
            ExprKind::Var(n) => self.var(n),
            ExprKind::Field(r, f) => {
                self.w("(field ");
                self.expr(r);
                let _ = write!(self.out, " {})", f.name);
            }
            ExprKind::Call { callee, args } => {
                self.w("(call ");
                match callee.name.as_str() {
                    "fit" | "sample" | "text" | "join" | "contains" | "lower" | "ascii_letters" | "ascii_digits" => {
                        let _ = write!(self.out, "prim:{}", callee.name);
                    }
                    n => self.reference(n),
                }
                self.list(args);
                self.w(")");
            }
            ExprKind::Method { recv, method, args } => {
                self.w("(method ");
                self.expr(recv);
                let _ = write!(self.out, " {}", method.name);
                self.list(args);
                self.w(")");
            }
            ExprKind::Ctor { name, fields } => {
                self.w("(ctor ");
                match self.owner.get(&name.name).cloned() {
                    Some(t) => self.reference(&t),
                    None => self.w("?"),
                }
                let _ = write!(self.out, " {}", name.name);
                for (f, x) in fields {
                    let _ = write!(self.out, " ({} ", f.name);
                    self.expr(x);
                    self.w(")");
                }
                self.w(")");
            }
            ExprKind::Binary(op, l, r) => {
                let _ = write!(self.out, "({} ", op.symbol());
                self.expr(l);
                self.w(" ");
                self.expr(r);
                self.w(")");
            }
            ExprKind::Unary(op, v) => {
                self.w(if *op == UnOp::Not { "(not " } else { "(neg " });
                self.expr(v);
                self.w(")");
            }
            ExprKind::If { cond, then, els } => {
                self.w("(if ");
                self.expr(cond);
                self.w(" ");
                self.block(then);
                if let Some(b) = els {
                    self.w(" ");
                    self.block(b);
                }
                self.w(")");
            }
            ExprKind::Match { scrut, arms } => {
                self.w("(match ");
                self.expr(scrut);
                for a in arms {
                    let _ = write!(
                        self.out,
                        " (arm {} ({})",
                        a.variant.name,
                        // só os campos: o nome local é posição (#i), como em `let` e `for`, e não
                        // entra no hash. Na forma abreviada campo = nome: as raízes antigas não mudam.
                        a.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(" ")
                    );
                    let depth = self.locals.len();
                    for b in &a.binds {
                        self.locals.push(b.name.clone());
                    }
                    self.w(" ");
                    self.expr(&a.body);
                    self.locals.truncate(depth);
                    self.w(")");
                }
                self.w(")");
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::Return(v) => {
                self.w("(return ");
                self.expr(v);
                self.w(")");
            }
            ExprKind::Infer { model, out, fields } => {
                self.w("(infer ");
                self.reference(&model.name);
                self.w(" ");
                self.ty(out);
                for (k, v) in fields {
                    let _ = write!(self.out, " ({} ", k.name);
                    self.expr(v);
                    self.w(")");
                }
                self.w(")");
            }
            ExprKind::Refine { draft, policy, retry, els, keep } => {
                self.w("(refine ");
                self.expr(draft);
                self.w(" ");
                self.reference(&policy.name);
                // v1.0-RC7: só aparece quando declarado (as raízes anteriores não mudam)
                if let Some(k) = keep {
                    let _ = write!(self.out, " (keep {:?} ", k.field.name);
                    self.reference(&k.policy.name);
                    // Ciclo 1: só aparece quando declarado (as raízes anteriores não mudam)
                    if k.all {
                        self.w(" all");
                    }
                    if k.bind.is_some() {
                        self.w(" as");
                    }
                    self.w(")");
                }
                let _ = write!(self.out, " (retry {retry}) ");
                self.block(els);
                self.w(")");
            }
            ExprKind::Quote(v) => {
                self.w("(quote ");
                self.expr(v);
                self.w(")");
            }
            ExprKind::Commit(v) => {
                self.w("(commit ");
                self.expr(v);
                self.w(")");
            }
            ExprKind::Atomic { recover, body, on_failure, on_cf } => {
                self.w("(atomic (recover ");
                self.expr(recover);
                self.w(") ");
                self.block(body);
                for (tag, h) in [("on-failure", on_failure), ("on-compensation-failed", on_cf)] {
                    if let Some((bind, b)) = h {
                        let _ = write!(self.out, " ({tag} ");
                        self.locals.push(bind.name.clone());
                        self.block(b);
                        self.locals.pop();
                        self.w(")");
                    }
                }
                self.w(")");
            }
            ExprKind::Await { cond, within } => {
                self.w("(await ");
                self.expr(cond);
                let _ = write!(self.out, " (within {within}))");
            }
            ExprKind::Reconcile { pending, fuel, els } => {
                self.w("(reconcile ");
                self.var(&pending.name);
                let _ = write!(self.out, " (fuel {fuel}) ");
                self.block(els);
                self.w(")");
            }
            ExprKind::Transfer(p) => {
                self.w("(transfer ");
                self.var(&p.name);
                self.w(")");
            }
            ExprKind::List(items) => {
                self.w("(list");
                self.list(items);
                self.w(")");
            }
            ExprKind::For { var, iter, body } => {
                self.w("(for ");
                self.expr(iter);
                self.w(" ");
                self.locals.push(var.name.clone());
                self.block(body);
                self.locals.pop();
                self.w(")");
            }
            ExprKind::Quant { op, var, iter, body } => {
                self.w(match op {
                    QuantOp::All => "(all ",
                    QuantOp::Any => "(any ",
                    QuantOp::Sum => "(sum ",
                });
                self.expr(iter);
                self.w(" ");
                self.locals.push(var.name.clone());
                self.expr(body);
                self.locals.pop();
                self.w(")");
            }
        }
    }
}

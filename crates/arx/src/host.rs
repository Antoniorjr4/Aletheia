//! Ligações de host: implementações reais das ferramentas declaradas em `.ath`.
//! O Marco Zero traz um mundo simulado (cluster + pager) carregado de JSON, com falhas
//! injetáveis para exercitar sagas e reconciliação.

use crate::value::Value;
use serde_json::Value as Json;
use std::collections::{BTreeMap, HashMap};

/// Fotografia imutável e confiável do inventário/telemetria, produzida pelo host,
/// jamais pelos logs nem pelo modelo. Uma fotografia vazia falha fechado.
#[derive(Clone, Debug, Default)]
pub struct TrustedSnapshot {
    pub managed: Vec<String>,
    pub replicas: BTreeMap<String, i64>,
    pub cpu_pct: BTreeMap<String, i64>,
    /// Inventários confiáveis nomeados (`s.inventory("k")`, `s.member("k", x)`), ordenados e
    /// sem repetição. Um inventário ausente é vazio: a política falha fechado.
    pub inventories: BTreeMap<String, Vec<String>>,
}

/// Um decimal não negativo (`123`, `98.70`, `1,050.00`) em milionésimos; `None` se ilegível.
/// O runtime Python usa a mesma leitura (`aletheia_runtime.runtime.decimal`).
pub fn decimal(x: &str) -> Option<i128> {
    let t = x.trim();
    let (int, frac) = t.split_once('.').unwrap_or((t, ""));
    // Ciclo 1, D10b: a vírgula só vale como separador de milhar bem formado (`1,050.00`). Antes,
    // toda vírgula era descartada, e `1,50` (vírgula decimal) era lido como 150.
    let int: String = if int.contains(',') {
        let mut groups = int.split(',');
        let first = groups.next()?;
        if first.is_empty() || first.len() > 3 || !groups.clone().all(|g| g.len() == 3) {
            return None;
        }
        int.replace(',', "")
    } else {
        int.to_string()
    };
    if int.is_empty() || int.len() > 18 || frac.len() > 6 {
        return None;
    }
    if !int.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut v: i128 = int.parse().ok()?;
    v *= 1_000_000;
    let f = format!("{frac:0<6}");
    v += f.parse::<i128>().ok()?;
    Some(v)
}

/// Os bytes que continuam um link: letras e dígitos ASCII e a pontuação de URL (RFC 3986).
fn is_link_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~/:?#[]@!$&'()*+,;=%".contains(&b)
}

/// **Gramática G (ciclo 1, D2).** As ocorrências de link em `text`: cada trecho máximo de bytes
/// de link que começa em `http://` ou `https://` (em qualquer posição, sem diferenciar maiúsculas)
/// ou em `www.` não precedido de letra ou dígito ASCII. Idêntico a `links` do runtime Python.
pub fn links(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let starts = |i: usize, p: &[u8]| b.len() >= i + p.len() && b[i..i + p.len()].eq_ignore_ascii_case(p);
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let scheme = starts(i, b"http://") || starts(i, b"https://");
        let www = starts(i, b"www.") && (i == 0 || !b[i - 1].is_ascii_alphanumeric());
        if !(scheme || www) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len() && is_link_byte(b[j]) {
            j += 1;
        }
        out.push(&text[i..j]);
        i = j;
    }
    out
}

/// A forma canônica de um link para comparação: minúsculas ASCII, sem o esquema, sem pontuação
/// nem barra no fim. Idêntico a `normalize_link` do runtime Python.
pub fn normalize_link(link: &str) -> String {
    let l = link.to_ascii_lowercase();
    let l = l.strip_prefix("https://").or_else(|| l.strip_prefix("http://")).unwrap_or(&l);
    l.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"', '/']).to_string()
}

impl TrustedSnapshot {
    /// `s.links_within("k", texto)`: todo link na forma G dentro de `texto` está no inventário
    /// confiável `k` (comparação pela forma canônica). Sem link, é verdadeiro. Um link que se
    /// reduz a vazio (`http://`) nunca pertence: falha fechado.
    pub fn links_within(&self, name: &str, text: &str) -> bool {
        let allowed: Vec<String> = self
            .inventories
            .get(name)
            .map(|v| v.iter().map(|u| normalize_link(u)).filter(|u| !u.is_empty()).collect())
            .unwrap_or_default();
        links(text).iter().all(|l| {
            let n = normalize_link(l);
            !n.is_empty() && allowed.contains(&n)
        })
    }

    pub fn inventory_text(&self, name: &str) -> String {
        self.inventories.get(name).map(|v| v.join(", ")).unwrap_or_default()
    }

    pub fn member(&self, name: &str, x: &str) -> bool {
        self.inventories.get(name).is_some_and(|v| v.iter().any(|s| s == x))
    }

    /// `s.within("k", x)`: `x` (decimal) não passa do limite confiável `k` (o primeiro item do
    /// inventário). Inventário ausente ou número ilegível: falha fechado.
    pub fn within(&self, name: &str, x: &str) -> bool {
        match (self.inventories.get(name).and_then(|v| v.first()).and_then(|l| decimal(l)), decimal(x)) {
            (Some(l), Some(v)) => v <= l,
            _ => false,
        }
    }

    /// `s.binds("r", x1, …, xn)`: a linha da relação confiável `r` que liga a tupla, se houver.
    /// Cada linha é `c1|c2|…|cn`; dois componentes casam se são o mesmo texto ou, quando os dois
    /// são decimais, o mesmo valor (`10.00` = `10.0`). A linha casada é a identidade da
    /// autorização que o journal registra no efeito.
    pub fn binds(&self, name: &str, xs: &[String]) -> Option<String> {
        let same = |a: &str, b: &str| a == b || matches!((decimal(a), decimal(b)), (Some(x), Some(y)) if x == y);
        self.inventories
            .get(name)?
            .iter()
            .find(|row| {
                let cs: Vec<&str> = row.split('|').collect();
                cs.len() == xs.len() && cs.iter().zip(xs).all(|(c, x)| same(c, x))
            })
            .cloned()
    }

    /// `s.mentions("k", x)`: `x`, não vazio, aparece literalmente num texto confiável `k`.
    pub fn mentions(&self, name: &str, x: &str) -> bool {
        !x.is_empty() && self.inventories.get(name).is_some_and(|v| v.iter().any(|s| s.contains(x)))
    }

    pub fn managed_text(&self) -> String {
        self.managed.join(", ")
    }

    pub fn telemetry_text(&self) -> String {
        self.managed
            .iter()
            .map(|d| {
                let cpu = self.cpu_pct.get(d).map(|n| n.to_string()).unwrap_or_else(|| "n/d".into());
                let n = self.replicas.get(d).copied().unwrap_or(0);
                format!("{d}: cpu_pct={cpu}, replicas={n}")
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn is_managed(&self, name: &str) -> bool {
        self.managed.iter().any(|s| s == name)
    }

    /// Escalonamento exige telemetria independente, CPU alta e aumento limitado
    /// ao dobro da capacidade observada. Sem CPU observada: negar.
    pub fn scale_justified(&self, name: &str, to: i64) -> bool {
        if !self.is_managed(name) {
            return false;
        }
        match (self.replicas.get(name), self.cpu_pct.get(name)) {
            (Some(&current), Some(&cpu)) => {
                (0..=100).contains(&cpu)
                    && cpu >= 85
                    && current > 0
                    && to > current
                    && to <= current.saturating_mul(2)
                    && to <= 64
            }
            _ => false,
        }
    }
}

/// Falha de uma chamada remota.
#[derive(Clone, Debug, PartialEq)]
pub enum HostError {
    /// O provedor respondeu com erro: o efeito não aconteceu.
    Failed(String),
    /// O prazo expirou sem resposta: o efeito pode ou não ter acontecido.
    Timeout { elapsed: f64 },
    /// O provedor não foi alcançado: **esta** tentativa não saiu do processo. Não diz nada
    /// sobre uma tentativa anterior da mesma operação: na reconciliação e na recuperação é
    /// "desconhecido", nunca "não aplicada".
    Unreachable(String),
}

/// Resposta do protocolo de consulta de status (`provider queryable`).
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Done(Value),
    NotApplied,
    Unknown,
}

pub trait Host {
    /// Executa a ferramenta; devolve o valor e a latência observada em segundos.
    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError>;
    /// **O reenvio de uma operação com chave cujo resultado é desconhecido** (Λgent-01, A2): na
    /// reconciliação, na retomada e na recuperação. A requisição é a mesma (mesma chave, mesmos
    /// argumentos); o que muda é a leitura da resposta. Numa primeira tentativa, uma recusa do
    /// provedor diz que a operação não aconteceu. Num reenvio, ela só diz isso se for evidência
    /// sobre a requisição ORIGINAL; uma recusa que só fala desta requisição (chave em execução,
    /// limite de taxa, credencial) deixa o resultado desconhecido. O padrão é a chamada comum:
    /// um host que não distingue os dois casos se comporta como sempre.
    fn resend(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        self.call(tool, args)
    }
    /// A retenção, em segundos, que o contrato do provedor declara para a chave de idempotência
    /// de `tool` (Λgent-01, A2). `None`: o host não declara janela, e nenhum reenvio é limitado
    /// por tempo, como sempre.
    fn window(&self, _tool: &str) -> Option<u64> {
        None
    }
    /// O que o host observou na última resposta que classificou como resultado desconhecido
    /// (o código, o estado de negócio), para o journal de quem recebe a obrigação. Consumido na
    /// leitura.
    fn observed(&mut self) -> Option<serde_json::Value> {
        None
    }
    /// **A chamada ao compensador de uma operação** (Ciclo 2, endurecimento da E2). Os argumentos
    /// são os da operação, com a chave dela; o papel é o que distingue esta chamada. Um host que
    /// fala com um provedor deriva daqui a identidade própria da compensação
    /// (`keyid::Role::Comp`). O padrão é a chamada comum: num host sem identidade externa, e na
    /// derivação legada, compensar é chamar.
    fn compensate(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        self.call(tool, args)
    }
    /// A compensação da operação de `of` pelo compensador `tool` (E7.2c): o mesmo que
    /// `compensate`, mas o host sabe em nome de que operação compensa (o monitor confere o par).
    fn compensate_for(&mut self, of: &str, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        let _ = of;
        self.compensate(tool, args)
    }
    /// A derivação das identidades externas desta execução. Devolve se o host a adotou. **O
    /// padrão é `false`**: um host que não a conhece (ou que embrulha outro sem repassá-la)
    /// mandaria a compensação com a identidade da operação, em silêncio; o executor recusa a
    /// derivação nova com um host assim (`K0006`).
    fn set_key_ids(&mut self, _ids: &crate::keyid::KeyIds) -> bool {
        false
    }
    /// Consulta o estado da operação identificada pela chave (provedores `queryable`).
    fn status(&mut self, _tool: &str, _key: u64) -> (Status, f64) {
        (Status::Unknown, 0.0)
    }
    fn summary(&self) -> Vec<String>;
    /// A verdade do provedor sobre a operação de chave `key` da ferramenta `tool`: o efeito
    /// existe? `None` se o host não sabe dizer (só os testes de queda a consultam).
    fn applied(&self, _tool: &str, _key: u64) -> Option<bool> {
        None
    }
    /// Estado observável do mundo, em JSON (para relatórios e benchmarks).
    fn state(&self) -> Json {
        Json::Null
    }
    /// Origem da autoridade usada tanto no prompt quanto na política.
    fn trusted_snapshot(&self) -> TrustedSnapshot {
        TrustedSnapshot::default()
    }
    /// A assinatura da fotografia confiável: o BLAKE3 dos bytes de onde ela foi lida e a
    /// assinatura apresentada (`arx::sign`). `None`: o host não tem como atestar a origem.
    fn attestation(&self) -> Option<(String, String)> {
        None
    }
    /// O recibo assinado do provedor para a chave de fio (v1.0-RC4), consumido ao ser lido.
    /// `None`: o host não assina recibos, ou não recebeu um.
    fn receipt(&mut self, _wire: &str) -> Option<serde_json::Value> {
        None
    }
    /// A consulta por chave com os argumentos da operação (v1.0-RC6): uma API real pode precisar
    /// deles para achá-la (o recurso em que ela foi criada). O padrão os ignora.
    fn status_with(&mut self, tool: &str, key: u64, _args: &[Value]) -> (Status, f64) {
        self.status(tool, key)
    }
    /// A resposta crua do provedor à última chamada bem-sucedida (v1.0-RC5), consumida ao ser
    /// lida: é o que o monitor de tipo confere. `None`: o host só tem o valor convertido.
    fn raw(&mut self) -> Option<serde_json::Value> {
        None
    }
    /// A culpa do provedor pela última chamada, se o host a atribuiu (v1.0-RC9: um rótulo do
    /// servidor MCP que rebaixa um resultado declarado confiável), consumida ao ser lida.
    fn provider_blame(&mut self) -> Option<String> {
        None
    }
}

/// Falha injetada: na `nth`-ésima chamada a `tool` (ou em todas, sem `nth`).
#[derive(Clone, Debug)]
pub struct Fault {
    pub tool: String,
    pub nth: Option<u32>,
    pub kind: FaultKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FaultKind {
    /// Timeout depois de aplicar o efeito.
    TimeoutApplied,
    /// Timeout sem aplicar o efeito.
    TimeoutLost,
    /// Erro do provedor.
    Error,
    /// As próximas `n` consultas de status desta ferramenta respondem "desconhecido".
    UnknownStatus(u32),
}

#[derive(Default)]
pub struct SimWorld {
    latency: HashMap<String, f64>,
    logs: HashMap<String, String>,
    pub replicas: BTreeMap<String, i64>,
    managed: Vec<String>,
    cpu_pct: BTreeMap<String, i64>,
    initial: BTreeMap<String, i64>,
    pub health: BTreeMap<String, bool>,
    pub restarts: BTreeMap<String, u32>,
    pub outbox: Vec<String>,
    faults: Vec<Fault>,
    calls: HashMap<String, u32>,
    unknown_status: HashMap<String, u32>,
    /// (ferramenta, chave) → recibo. Repetir a chave não repete o efeito.
    applied: HashMap<(String, u64), Value>,
    /// chave de um `scale` → (deployment, réplicas antes): a pré-imagem que a compensação restaura.
    preimage: HashMap<u64, (String, i64)>,
    /// Ferramentas sumidouro: aceitam qualquer argumento, devolvem `()` e só registram a chamada.
    /// Servem aos programas do núcleo gerados pelo teste diferencial triplo.
    sinks: Vec<String>,
    /// (ferramenta, argumentos) de cada chamada a um sumidouro, em ordem.
    pub sunk: Vec<(String, Vec<Value>)>,
    inventories: BTreeMap<String, Vec<String>>,
    /// O mundo de células do núcleo (`World := Nat → Int` no Lean): o valor de cada célula.
    pub cells: BTreeMap<u64, i64>,
    /// Ferramentas de célula: somam `sign · v` à célula; uma compensação pode recusar.
    cell_tools: HashMap<String, CellTool>,
    /// Sondas de célula: `lo ≤ célula ≤ hi`, sem argumento e sem efeito.
    probes: HashMap<String, CellProbe>,
    /// Ferramentas de texto genéricas (demos): ferramenta → (primeiro argumento de texto → resposta).
    texts: HashMap<String, HashMap<String, String>>,
    /// Nomes legíveis das células, só para o resumo da execução.
    cell_labels: BTreeMap<u64, String>,
}

#[derive(Clone, Debug)]
struct CellTool {
    cell: u64,
    sign: i64,
    fails: bool,
}

#[derive(Clone, Debug)]
struct CellProbe {
    cell: u64,
    lo: i64,
    hi: i64,
}

fn key_of(args: &[Value]) -> Option<u64> {
    args.iter().find_map(|v| if let Value::Key(k) = v { Some(*k) } else { None })
}

fn text_arg(args: &[Value]) -> Option<String> {
    args.iter().find_map(|v| if let Value::Text(s) = v { Some(s.clone()) } else { None })
}

fn int_arg(args: &[Value]) -> Option<i64> {
    args.iter().find_map(|v| if let Value::Int(n) = v { Some(*n) } else { None })
}

/// Deployment e alvo de uma ação: argumentos soltos ou um ADT `Restart`/`Scale`.
fn target(args: &[Value]) -> (Option<String>, Option<i64>, Option<String>) {
    if let Some(Value::Adt { variant, fields, .. }) = args.iter().find(|v| matches!(v, Value::Adt { .. })) {
        let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let d = match get("deploy") {
            Some(Value::Text(d)) => Some(d),
            _ => None,
        };
        let to = match get("to") {
            Some(Value::Int(n)) => Some(n),
            _ => None,
        };
        return (d, to, Some(variant.clone()));
    }
    (text_arg(args), int_arg(args), None)
}

impl SimWorld {
    pub fn from_json(j: &Json) -> Result<Self, String> {
        let mut w = SimWorld::default();
        if let Some(m) = j.get("latency").and_then(|v| v.as_object()) {
            for (k, v) in m {
                w.latency.insert(k.clone(), v.as_f64().ok_or("latência deve ser número")?);
            }
        }
        if let Some(m) = j.get("logs").and_then(|v| v.as_object()) {
            for (k, v) in m {
                let text = match v {
                    Json::String(s) => s.clone(),
                    Json::Array(lines) => lines.iter().filter_map(|l| l.as_str()).collect::<Vec<_>>().join("\n"),
                    _ => return Err("logs devem ser texto ou lista de linhas".into()),
                };
                w.logs.insert(k.clone(), text);
            }
        }
        if let Some(m) = j.get("replicas").and_then(|v| v.as_object()) {
            for (k, v) in m {
                w.replicas.insert(k.clone(), v.as_i64().ok_or("réplicas devem ser inteiros")?);
            }
        }
        // Somente campo explícito e confiável de configuração fornece o inventário.
        // Não inferir autorização de replicas nem do conteúdo de logs.
        if let Some(names) = j.get("managed") {
            let arr = names.as_array().ok_or("`managed` deve ser uma lista de nomes")?;
            let mut managed = Vec::new();
            for value in arr {
                let name = value.as_str().ok_or("nome de `managed` não textual")?;
                if name.is_empty() || name.chars().count() > 32 {
                    return Err("nome de `managed` vazio ou longo demais".into());
                }
                if !w.replicas.contains_key(name) {
                    return Err(format!("deployment gerenciado `{name}` não existe no estado"));
                }
                managed.push(name.to_string());
            }
            managed.sort();
            managed.dedup();
            if managed.join(", ").chars().count() > 256 {
                return Err("inventário ultrapassa o limite de 256 caracteres".into());
            }
            w.managed = managed;
        }
        if let Some(cpu) = j.get("telemetry").and_then(|v| v.get("cpu_pct")) {
            let obj = cpu.as_object().ok_or("`telemetry.cpu_pct` deve ser um objeto")?;
            for (name, val) in obj {
                let pct = val.as_i64().ok_or("cpu_pct deve ser inteiro")?;
                if !(0..=100).contains(&pct) {
                    return Err(format!("cpu_pct inválido para `{name}`"));
                }
                w.cpu_pct.insert(name.clone(), pct);
            }
        }
        w.initial = w.replicas.clone();
        if let Some(m) = j.get("inventories") {
            let obj = m.as_object().ok_or("`inventories` deve ser um objeto de listas")?;
            for (k, v) in obj {
                let mut items = Vec::new();
                for x in v.as_array().ok_or("inventário deve ser uma lista")? {
                    items.push(match x {
                        Json::String(s) => s.clone(),
                        Json::Number(n) => n.to_string(),
                        _ => return Err(format!("item não textual no inventário `{k}`")),
                    });
                }
                items.sort();
                items.dedup();
                w.inventories.insert(k.clone(), items);
            }
        }
        if let Some(list) = j.get("sinks") {
            let arr = list.as_array().ok_or("`sinks` deve ser uma lista de nomes de ferramenta")?;
            for v in arr {
                w.sinks.push(v.as_str().ok_or("nome de sumidouro não textual")?.to_string());
            }
        }
        if let Some(c) = j.get("cells") {
            let cell = |v: &Json| v.get("cell").and_then(|x| x.as_u64()).ok_or("célula sem índice");
            for (k, v) in c.get("tools").and_then(|x| x.as_object()).into_iter().flatten() {
                let sign = v.get("sign").and_then(|x| x.as_i64()).unwrap_or(1);
                let fails = v.get("fails").and_then(|x| x.as_bool()).unwrap_or(false);
                w.cell_tools.insert(k.clone(), CellTool { cell: cell(v)?, sign, fails });
            }
            for (k, v) in c.get("probes").and_then(|x| x.as_object()).into_iter().flatten() {
                let lo = v.get("lo").and_then(|x| x.as_i64()).ok_or("sonda sem `lo`")?;
                let hi = v.get("hi").and_then(|x| x.as_i64()).ok_or("sonda sem `hi`")?;
                w.probes.insert(k.clone(), CellProbe { cell: cell(v)?, lo, hi });
            }
        }
        if let Some(m) = j.get("texts").and_then(|v| v.as_object()) {
            for (tool, table) in m {
                let obj = table.as_object().ok_or("`texts.<ferramenta>` deve ser um objeto")?;
                let mut out = HashMap::new();
                for (arg, v) in obj {
                    let text = match v {
                        Json::String(s) => s.clone(),
                        Json::Array(lines) => lines.iter().filter_map(|l| l.as_str()).collect::<Vec<_>>().join("\n"),
                        _ => return Err("respostas de `texts` devem ser texto ou lista de linhas".into()),
                    };
                    out.insert(arg.clone(), text);
                }
                w.texts.insert(tool.clone(), out);
            }
        }
        if let Some(m) = j.get("cells").and_then(|c| c.get("labels")).and_then(|v| v.as_object()) {
            for (k, v) in m {
                let i: u64 = k.parse().map_err(|_| "rótulo de célula com índice não numérico")?;
                w.cell_labels.insert(i, v.as_str().ok_or("rótulo de célula não textual")?.to_string());
            }
        }
        if let Some(m) = j.get("health").and_then(|v| v.as_object()) {
            for (k, v) in m {
                w.health.insert(k.clone(), v.as_bool().ok_or("saúde deve ser booleana")?);
            }
        }
        if let Some(list) = j.get("faults").and_then(|v| v.as_array()) {
            for f in list {
                let tool = f["tool"].as_str().ok_or("falha sem `tool`")?.to_string();
                let nth = f["nth"].as_u64().map(|n| n as u32);
                let kind = match f["kind"].as_str().ok_or("falha sem `kind`")? {
                    "timeout_applied" => FaultKind::TimeoutApplied,
                    "timeout_lost" => FaultKind::TimeoutLost,
                    "error" => FaultKind::Error,
                    "unknown_status" => FaultKind::UnknownStatus(f["times"].as_u64().unwrap_or(1) as u32),
                    other => return Err(format!("tipo de falha desconhecido `{other}`")),
                };
                if let FaultKind::UnknownStatus(n) = kind {
                    w.unknown_status.insert(tool.clone(), n);
                } else {
                    w.faults.push(Fault { tool, nth, kind });
                }
            }
        }
        Ok(w)
    }

    fn lat(&self, tool: &str) -> f64 {
        self.latency.get(tool).copied().unwrap_or(0.5)
    }

    fn fault(&self, tool: &str, n: u32) -> Option<FaultKind> {
        self.faults.iter().find(|f| f.tool == tool && f.nth.is_none_or(|k| k == n)).map(|f| f.kind.clone())
    }

    fn apply(&mut self, tool: &str, args: &[Value]) -> Result<Value, HostError> {
        let (deploy, to, variant) = target(args);
        let key = key_of(args);
        let need = |d: Option<String>| d.ok_or_else(|| HostError::Failed(format!("`{tool}` sem deployment")));
        Ok(match (tool, variant.as_deref()) {
            ("logs", _) => {
                let d = need(deploy)?;
                Value::Text(self.logs.get(&d).cloned().unwrap_or_else(|| format!("(sem logs para {d})")))
            }
            ("restart", _) | ("apply", Some("Restart")) => {
                let d = need(deploy)?;
                *self.restarts.entry(d.clone()).or_default() += 1;
                Value::Text(format!("restart {d}"))
            }
            ("scale", _) | ("apply", Some("Scale")) => {
                let d = need(deploy)?;
                let to = to.ok_or_else(|| HostError::Failed("scale sem réplicas".into()))?;
                let from = self.replicas.insert(d.clone(), to).unwrap_or(0);
                if let Some(k) = key {
                    self.preimage.insert(k, (d.clone(), from));
                }
                Value::Text(format!("scale {d} {from}→{to}"))
            }
            // Compensação de `scale`: restaura a pré-imagem registrada pela chave da operação original.
            // Total sobre "aconteceu" e "não aconteceu": sem pré-imagem, não há o que desfazer.
            ("unscale", _) => match key.and_then(|k| self.preimage.remove(&k)) {
                Some((d, before)) => {
                    let now = self.replicas.insert(d.clone(), before).unwrap_or(0);
                    Value::Text(format!("unscale {d} {now}→{before}"))
                }
                None => Value::Text("unscale: nada a restaurar".into()),
            },
            ("healthy", _) => Value::Bool(self.health.get(&need(deploy)?).copied().unwrap_or(true)),
            ("restored", _) => {
                let d = need(deploy)?;
                Value::Bool(self.replicas.get(&d) == self.initial.get(&d))
            }
            ("page", _) => {
                self.outbox.push(text_arg(args).unwrap_or_default());
                Value::Unit
            }
            (other, _) if self.cell_tools.contains_key(other) => {
                let ct = self.cell_tools[other].clone();
                if ct.fails {
                    return Err(HostError::Failed(format!("`{other}` recusada pelo provedor")));
                }
                *self.cells.entry(ct.cell).or_default() += ct.sign * int_arg(args).unwrap_or(0);
                Value::Unit
            }
            (other, _) if self.probes.contains_key(other) => {
                let p = &self.probes[other];
                let v = self.cells.get(&p.cell).copied().unwrap_or(0);
                Value::Bool(p.lo <= v && v <= p.hi)
            }
            (other, _) if self.texts.contains_key(other) => {
                let q = text_arg(args).unwrap_or_default();
                Value::Text(self.texts[other].get(&q).cloned().unwrap_or_else(|| format!("(nada para {q})")))
            }
            (other, _) if self.sinks.iter().any(|s| s == other) => {
                self.sunk.push((other.to_string(), args.to_vec()));
                Value::Unit
            }
            (other, _) => return Err(HostError::Failed(format!("ferramenta `{other}` sem ligação no host"))),
        })
    }
}

impl Host for SimWorld {
    /// O mundo simulado não tem identidade externa: a chave é o próprio `k{n}`, e não há o que
    /// derivar.
    fn set_key_ids(&mut self, _ids: &crate::keyid::KeyIds) -> bool {
        true
    }

    fn trusted_snapshot(&self) -> TrustedSnapshot {
        TrustedSnapshot {
            managed: self.managed.clone(),
            replicas: self.replicas.clone(),
            cpu_pct: self.cpu_pct.clone(),
            inventories: self.inventories.clone(),
        }
    }

    fn call(&mut self, tool: &str, args: &[Value]) -> Result<(Value, f64), HostError> {
        let lat = self.lat(tool);
        let key = key_of(args);
        if let Some(k) = key {
            if let Some(prev) = self.applied.get(&(tool.to_string(), k)) {
                return Ok((prev.clone(), lat));
            }
        }
        let n = {
            let c = self.calls.entry(tool.to_string()).or_default();
            *c += 1;
            *c
        };
        match self.fault(tool, n) {
            Some(FaultKind::Error) => return Err(HostError::Failed(format!("`{tool}` falhou no provedor"))),
            Some(FaultKind::TimeoutLost) => return Err(HostError::Timeout { elapsed: lat * 4.0 }),
            Some(FaultKind::TimeoutApplied) => {
                let out = self.apply(tool, args)?;
                if let Some(k) = key {
                    self.applied.insert((tool.to_string(), k), out);
                }
                return Err(HostError::Timeout { elapsed: lat * 4.0 });
            }
            _ => {}
        }
        let out = self.apply(tool, args)?;
        if let Some(k) = key {
            self.applied.insert((tool.to_string(), k), out.clone());
        }
        Ok((out, lat))
    }

    fn status(&mut self, tool: &str, key: u64) -> (Status, f64) {
        let lat = self.lat(tool);
        if let Some(n) = self.unknown_status.get_mut(tool) {
            if *n > 0 {
                *n -= 1;
                return (Status::Unknown, lat);
            }
        }
        match self.applied.get(&(tool.to_string(), key)) {
            Some(v) => (Status::Done(v.clone()), lat),
            None => (Status::NotApplied, lat),
        }
    }

    fn state(&self) -> Json {
        serde_json::json!({ "replicas": self.replicas, "restarts": self.restarts, "outbox": self.outbox })
    }

    fn applied(&self, tool: &str, key: u64) -> Option<bool> {
        Some(self.applied.contains_key(&(tool.to_string(), key)))
    }

    fn summary(&self) -> Vec<String> {
        let mut s = Vec::new();
        for (d, n) in &self.restarts {
            s.push(format!("{d} reiniciado {n}×"));
        }
        for (d, n) in &self.replicas {
            s.push(format!("{d}: {n} réplicas"));
        }
        for m in &self.outbox {
            s.push(format!("pager ← {m:?}"));
        }
        for (i, label) in &self.cell_labels {
            s.push(format!("{label} = {}", self.cells.get(i).copied().unwrap_or(0)));
        }
        s
    }
}

#[cfg(test)]
mod decimal_tests {
    use super::decimal;

    /// Ciclo 1, D10b. Antes da correção: `1,50` → 150, `12,34` → 1234, `1,2,3` → 123.
    #[test]
    fn a_virgula_so_vale_como_separador_de_milhar() {
        assert_eq!(decimal("1,050.00"), Some(1_050_000_000));
        assert_eq!(decimal("1,000,000"), Some(1_000_000_000_000));
        assert_eq!(decimal("98.70"), Some(98_700_000));
        assert_eq!(decimal("12"), Some(12_000_000));
        for bad in ["1,50", "12,34", "1,2,3", ",5", "1,0000", "0,5", "1,", "1234,567", "-1", "nan", "1e3", "٣", ""] {
            assert_eq!(decimal(bad), None, "{bad:?}");
        }
    }
}

#[cfg(test)]
mod links_tests {
    use super::*;

    /// Os mesmos vetores do runtime Python (examples/fixtures/links_within.json).
    #[test]
    fn vetores_compartilhados() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/fixtures/links_within.json");
        let cases: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = cases["cases"].as_array().unwrap();
        assert!(cases.len() >= 40);
        for c in cases {
            let inv: Vec<String> =
                c["urls"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            let snap = TrustedSnapshot {
                inventories: [("urls".to_string(), inv)].into_iter().collect(),
                ..Default::default()
            };
            let text = c["text"].as_str().unwrap();
            let found: Vec<String> = links(text).iter().map(|l| normalize_link(l)).collect();
            let want: Vec<String> =
                c["links"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            assert_eq!(found, want, "links de {text:?}");
            assert_eq!(snap.links_within("urls", text), c["ok"].as_bool().unwrap(), "{text:?}");
        }
    }
}

#[cfg(test)]
mod demo_world_tests {
    use super::*;

    /// O mundo das demos (`texts` e `cells.labels`): resposta por argumento, padrão sem resposta,
    /// e o rótulo da célula no resumo.
    #[test]
    fn textos_e_rotulos_de_celula() {
        let j = serde_json::json!({
            "texts": { "buscar": { "a": ["linha 1", "linha 2"], "b": "só b" } },
            "cells": { "tools": { "cobrar": { "cell": 0 } }, "labels": { "0": "cobrado" } }
        });
        let mut w = SimWorld::from_json(&j).unwrap();
        let (v, _) = w.call("buscar", &[Value::Text("a".into())]).unwrap();
        assert!(matches!(v, Value::Text(ref s) if s == "linha 1\nlinha 2"));
        let (v, _) = w.call("buscar", &[Value::Text("c".into())]).unwrap();
        assert!(matches!(v, Value::Text(ref s) if s == "(nada para c)"));
        w.call("cobrar", &[Value::Int(7)]).unwrap();
        assert!(w.summary().contains(&"cobrado = 7".to_string()));
        assert!(SimWorld::from_json(&serde_json::json!({ "texts": { "x": 1 } })).is_err());
        assert!(SimWorld::from_json(&serde_json::json!({ "cells": { "labels": { "z": "r" } } })).is_err());
    }
}

use arx::cassette::{first_divergence, Cassette};
use arx::grant::{Grant, GrantStore};
use arx::host::{Host, SimWorld};
use arx::journal::Journal;
use arx::keyid::KeyIds;
use arx::model::{Constraint, Masked, ModelProvider, OpenAiCompat, Recorder, Replay, Scripted};
use arx::remote::RemoteHost;
use arx::wal::{CrashMode, CrashPoint, Wal, WalState};
use arx::{Arx, Value};
use ath_check::fmt;
use ath_grammar::Dialect;
use ath_syntax::ast::{Item, TypeExpr};
use ath_syntax::parse_module;
use athc::{compile, render, summary, Compiled, Style};
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

const USAGE: &str = "athc — compilador de Aletheia Core 0 (Marco Zero)

uso:
  athc check <arquivo.ath>
      verifica os estratos E0, E1, E2, E3 e E6 e endereça o Codex
  athc gate <contrato.ath> --server <comando> --state <dir> [--pins f.json] [--write-pins f.json]
                            [--receipt-key chave] [--timeout s] [--server-env NOME=valor]...
                            [--mcp-sandbox --mcp-read dir --mcp-write dir --mcp-net deny]
                            [--trusted confiável.json] [--mandate mandato.json] [--describe textos.json]
      gateway MCP por stdio: um agente externo só alcança as ferramentas do contrato, com os
      argumentos dentro dos tipos e a cota contada aqui; journal e recibo em <dir> (docs/GATE.md).
      Sem journal em disco nada sai (M0108); um parâmetro `^ Secret` do contrato não é gravado
      --trusted   o estado confiável do operador (inventários): o `requires` de cada ferramenta
                  é conferido contra ele antes de a chamada sair (M0105)
      --mandate   o mandato da sessão, escrito antes de o agente ler qualquer dado: quais
                  ferramentas com efeito, quantas chamadas e com que valores (M0106, M0107).
                  Formato 2: `id` sorteado por quem emite e `expires` em segundos Unix (M0109)
      --describe  os textos do operador para as ferramentas e os parâmetros (nada do servidor)
  athc run <arquivo.ath> [--agent A] [--on evento] [--arg literal]...
                         [--world mundo.json] [--models modelos.json] [--journal saída.jsonl]
                         [--provider masked|scripted|openai] [--report relatório.json]
                         [--core-journal núcleo.jsonl]
                         [--host tcp://127.0.0.1:PORTA --trusted confiável.json --timeout s]
                         [--run-id R] [--grants concessões.json] [--wal execução.wal]
                         [--kill-at intent|sent|confirmed|closed:N] [--key-ids legacy|hmac]
      verifica e executa um handler no runtime ARX
      --key-ids   a identidade das chaves de idempotência no provedor. `legacy` (padrão):
                  `execução:kN`. `hmac`: HMAC-SHA-256 de um segredo da execução, opaca, com a
                  compensação separada da operação; o segredo fica no cabeçalho do WAL, que passa
                  a ser material sensível (criado com permissão 0600). Uma retomada usa sempre a
                  derivação com que a execução começou.
      --host      executa as ferramentas num serviço externo (ath-world) em vez do mundo simulado;
                  a fotografia confiável `s.…` vem de --trusted, nunca do serviço
      --grants    as concessões desta execução (`s.authorizes`); o consumo fica em <arquivo>.spent
      --wal       write-ahead log durável das operações com chave e das sagas; o journal de
                  evidências passa a ser gravado entrada a entrada
      --kill-at   SIGKILL no próprio processo no ponto dado da N-ésima operação com chave
      (sem --world/--models, usa fixtures/world.json e fixtures/models.json ao lado do arquivo)
      provedores:
        masked    (padrão) roteiro como proposta + máscara derivada do tipo: saída válida por construção
        scripted  roteiro literal, sem restrição; o ARX valida e rejeita saídas fora do tipo
        openai    API compatível com OpenAI (OpenAI, Groq, vLLM, llama.cpp…), configurada pelo ambiente:
                  OPENAI_API_KEY, OPENAI_BASE_URL (ex.: https://api.groq.com/openai/v1), ALETHEIA_MODEL
                  ou pelos argumentos --model ID --base-url URL
                  [--constraint json-schema|gbnf|none] [--schema core|full]
  athc resume <arquivo.ath> --wal execução.wal [as mesmas fontes de `run`: --trusted, --grants,
                         --args-sig, --arg, --anchor, --clock, --host] [--journal saída.jsonl]
      (v1.0-RC5) retoma, num processo novo, a execução interrompida que o WAL registra: fecha as
      obrigações em aberto pelo protocolo de cada provedor (sem compensar as sagas) e re-executa
      o programa, com as entradas já observadas vindas da fita `<wal>.tape` (o modelo e os
      provedores não são chamados de novo), até a fronteira da queda; dali em diante, ao vivo.
      R0650 retomada divergente · R0652 outra fotografia ou outros argumentos · R0653 execução
      já encerrada por `athc recover`
      (um programa com `bind` alcança a API do provedor por HTTP: a url e o segredo vêm do
      ambiente do executor; --no-bind executa sem a ligação e o programa recusa, R0641)
  athc supervise <arquivo.ath> --wal execução.wal [as opções de `run`] [--max-resumes N]
                         [--backoff s] [--attempt-timeout s]
      (v1.0-RC6) executa o programa e, se o processo cair (sinal, pânico, ou a tentativa passar
      do prazo), o retoma com `athc resume`, até N vezes (padrão 5), com espera crescente. Sem
      estado próprio: se o WAL já registra a execução, começa pela retomada. Registra cada
      tentativa em `<wal>.supervisor.jsonl`.
      saída: 0 concluído · 1 o programa terminou com falha (não é queda) · 3 concluído com
      operações de RESULTADO DESCONHECIDO · 4 o executor recusou antes de executar · 5 desistiu
  athc grammar <arquivo.ath> --type T [--format all|schema|gbnf|shape] [--decode 'proposta']
      mostra a gramática derivada do tipo T e, com --decode, a decodificação mascarada de uma proposta
  athc hash <arquivo.ath> [--codex dir]
      grava as formas canônicas no Codex (padrão: .codex) e lista os hashes
  athc verify-journal <journal.jsonl>
  athc verify-receipt <recibo.json> --journal <journal.jsonl> --key ed25519:… [--anchor-key ed25519:…]
      recalcula a cadeia de hashes do journal
  athc contract-report <journal.jsonl> [--journal outro.jsonl]...
      aderência ao contrato Δ medida nos journals: latência contra o contrato, overhead de entrada
      observado, raciocínio, violações; sugere o Δ recalibrado pela cauda observada
  athc run … --provider openai --record cassete.json
      grava cada requisição e cada resposta HTTP crua do modelo real, com o programa, o mundo,
      os argumentos e o journal da execução
  athc run … --replay cassete.json
      reproduz um cassete: as requisições precisam ser idênticas às gravadas
  athc replay <cassete.json> [--journal saída.jsonl] [--emit-py programa.py]
      reexecuta o programa embutido no cassete contra as respostas gravadas e exige o mesmo
      journal, byte a byte
  athc grant --out concessões.json --run R --origin confirmation:REF
             (--op OP --arg X … | --from intenção.json)
      registra a confirmação estruturada do principal: cada concessão é uma operação com os
      argumentos exatos, vale para a execução R e é consumida por um efeito. --from lê
      {\"operations\": [{\"op\": …, \"args\": […]}]}; uma entrada marcada \"ambiguous\" é recusada
      --sign chave    assina cada concessão com a chave privada da autoridade (`athc keygen`)
      --program P --ttl S
                      (v1.0-RC3) liga a assinatura ao programa P (raiz do Codex) e a um prazo de
                      S segundos (padrão 600); vale também para `athc sign`
  athc keygen --out chave
      gera um par Ed25519: grava a chave privada em `chave` (modo 0600) e imprime a pública, que
      o programa declara: authority nome { key = \"ed25519:…\" }
  athc sign --key chave --trusted confiável.json
  athc sign --key chave --run R --arg X … [--out pedido.sig]
      assina uma fonte Trusted: a fotografia confiável (grava confiável.json.sig) ou os
      argumentos do evento da execução R (imprime a assinatura; passe-a em `run --args-sig`)
  athc run … --anchor tcp://host:porta
      (v1.0-RC3) ancora o registro de consumo num estado monotônico fora do disco do executor
      (`ath-world serve`): um registro retrocedido (L0002) ou bifurcado (L0003) é recusado antes
      de qualquer efeito. Obrigatório se a autoridade declara ledger = \"anchored\"
  athc run … --profile prod
      (Sprint 1) o perfil de produção: o que no perfil padrão é opcional passa a ser exigido, e a
      falta recusa a execução antes de qualquer efeito. Registro de consumo ancorado, com a
      âncora selando cada resposta (--anchor, --anchor-key: L0010, L0011); recibo da execução
      (--receipt, --receipt-key: L0012); cotas num registro durável (--quotas: Q0003); servidores
      MCP na caixa (R0654 sem Landlock); entrada de cada inferência reservada pelos bytes do prompt
  athc check <arquivo.ath> --profile prod
      o orçamento (E6) provado com a entrada de cada inferência contada em bytes, não em 4
      caracteres por token: é a prova que `athc run --profile prod` exige antes de executar
  athc run … --receipt recibo.json --receipt-key chave [--anchor … --anchor-key ed25519:…]
      (Sprint 1) grava o recibo da execução, assinado pela chave do executor (`athc keygen`); com
      âncora, leva a marca do registro de consumo que ela atesta para este recibo
  athc run … --quotas registro.jsonl
      (Sprint 1) conta as chamadas das ferramentas com `quota n per s` num registro durável,
      entre execuções e processos; sem ele, a contagem é a da execução
  athc run … --mcp-sandbox [--mcp-read caminho] [--mcp-write caminho] [--mcp-net deny]
      (Sprint 1) inicia cada servidor MCP numa caixa Landlock: lê o sistema e o que --mcp-read
      liberar, escreve só no diretório de trabalho dele e no que --mcp-write liberar; com
      --mcp-net deny, sem TCP
  athc recover <arquivo.ath> --wal execução.wal --host tcp://… [--trusted confiável.json]
               [--fuel 3] [--timeout s] [--report relatório.json] [--inspect] [--retry-escalated]
      recupera uma execução interrompida: confere a integridade do WAL, lista as obrigações em
      aberto, reconcilia cada uma pelo protocolo da classe do provedor (idempotent reenvia,
      queryable consulta, opaque escala), compensa as sagas interrompidas e persiste tudo no WAL
      --inspect   só confere e lista; não envia nada
      --strict-authority (em `athc check`) recusa (E0430) autoridade com garantia mais fraca que a
                      temporal (RC4): só identidade (RC2), forma textual (RC3) ou tipada incompleta
  athc check <arquivo.ath> --cee-k K.json --cee-pi Pi.json --cee-manifesto M.json
             --cee-chave <hex da chave pública do operador> [--cee-agora <segundos Unix>]
      (E7.2b) depois do verificador convencional, o juízo estático CEE-S sobre o mesmo programa:
      cada emissão resolve uma operação única de K e cabe em Π (com resíduo por requisição, se
      houver). Não é certificação de execução: sem o monitor (E7.2c), nenhuma execução alega CEE.
      Sai com erro se a CEE-S não certifica.
  athc run|resume|recover … --cee certificado --cee-k K.json --cee-pi Pi.json --cee-manifesto M.json
             --cee-chave <hex> --cee-estado DIR --cee-revogacao R.jsonl [--cee-decisoes D.jsonl]
      (E7.2c) execução certificada: manifesto v2 e K com descritor fechado; o `ath-flow` fixado
      pelo manifesto; a CEE-S refeita no programa carregado; obrigações de partida; estado e
      revogação fresca; toda requisição HTTP das ligações e do canal de inferência decidida pelo
      monitor, gravada no diário antes de sair, sem redirecionamento e sem proxy. Sem rebaixamento:
      uma execução certificada só é retomada certificada. `certificado+sc` (E7.2d) é recusado.
  athc cee-provisiona --cee certificado --cee-k … --cee-pi … --cee-manifesto … --cee-chave …
             --cee-estado DIR --cee-revogacao R.jsonl
      (E7.2c) cria o primeiro estado do domínio (implantação, chave); recusa se já existe
      --clock tcp://…   (RC4) a testemunha de tempo autenticado declarada pelo programa
      --retry-escalated
                  tenta de novo as operações escaladas cujo provedor tem protocolo (o serviço
                  estava fora do ar, ou o programa transferiu a obrigação); opaque continua escalada
      saída: 0 nada pendente no WAL (não diz se o programa chegou ao fim) · 3 há operações que
      exigem intervenção · 2 erro (WAL ilegível, corrompido, ausente ou de outro programa)
  athc emit <arquivo.ath> --target py [--out programa.py]
      emite o programa para Python sobre o aletheia_runtime (segunda realização da semântica do ARX)";

struct Opts {
    file: Option<String>,
    flags: HashMap<String, Vec<String>>,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut file = None;
    let mut flags: HashMap<String, Vec<String>> = HashMap::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--inspect"
            || a == "--retry-escalated"
            || a == "--strict-authority"
            || a == "--no-bind"
            || a == "--mcp-sandbox"
        {
            flags.entry(a[2..].to_string()).or_default().push("true".into());
            i += 1;
        } else if let Some(name) = a.strip_prefix("--") {
            let v = args.get(i + 1).ok_or_else(|| format!("`--{name}` exige um valor"))?;
            flags.entry(name.to_string()).or_default().push(v.clone());
            i += 2;
        } else {
            if file.is_some() {
                return Err(format!("argumento inesperado `{a}`"));
            }
            file = Some(a.clone());
            i += 1;
        }
    }
    Ok(Opts { file, flags })
}

impl Opts {
    fn one(&self, k: &str) -> Option<&str> {
        self.flags.get(k).and_then(|v| v.last()).map(String::as_str)
    }
}

mod cee_exec;

fn main() -> ExitCode {
    // Saída redirecionada para quem fecha o pipe cedo (`athc … | head`): encerra sem pânico.
    std::panic::set_hook(Box::new(|info| {
        let msg = info
            .payload()
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| info.payload().downcast_ref::<&str>().copied())
            .unwrap_or("");
        if msg.contains("Broken pipe") {
            std::process::exit(0);
        }
        eprintln!("{info}");
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let st = Style { color: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() };
    let Some(cmd) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let opts = match parse_opts(&args[1..]) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("erro: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let r = match cmd.as_str() {
        "check" => cmd_check(&opts, st),
        "run" => cmd_run(&opts, st, false),
        "resume" => cmd_resume(&opts, st),
        "hash" => cmd_hash(&opts, st),
        "grammar" => cmd_grammar(&opts, st),
        "verify-journal" => cmd_verify(&opts, st),
        "verify-receipt" => cmd_verify_receipt(&opts, st),
        "gate" => cmd_gate(&opts),
        "contract-report" => cmd_contract_report(&opts, st),
        "obligations" => cmd_obligations(&opts, st),
        "operacoes" => cmd_operacoes(&opts, st),
        "emit" => cmd_emit(&opts, st),
        "grant" => cmd_grant(&opts),
        "keygen" => cmd_keygen(&opts),
        "sign" => cmd_sign(&opts),
        "recover" => return cmd_recover(&opts, st),
        "cee-provisiona" => {
            let r = cee_exec::config(&|k| opts.one(k).map(String::from)).and_then(|c| {
                c.ok_or_else(|| "`athc cee-provisiona` exige `--cee certificado` e as opções `--cee-*`".to_string())
                    .and_then(cee_exec::provisiona)
            });
            return match r {
                Ok(m) => {
                    println!("{} CEE: {m}", st.green("✓"));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("erro: CEE: {e}");
                    ExitCode::from(2)
                }
            };
        }
        "supervise" => {
            return match cmd_supervise(&opts, st) {
                Ok(code) => ExitCode::from(code),
                Err(e) => {
                    eprintln!("erro: {e}");
                    ExitCode::from(2)
                }
            }
        }
        "replay" => cmd_replay(&opts, st),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(true)
        }
        other => Err(format!("comando desconhecido `{other}`\n\n{USAGE}")),
    };
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::from(2)
        }
    }
}

fn load(opts: &Opts) -> Result<(String, String), String> {
    let path = opts.file.clone().ok_or("informe o arquivo .ath")?;
    let src = std::fs::read_to_string(&path).map_err(|e| format!("não foi possível ler `{path}`: {e}"))?;
    Ok((path, src))
}

/// Compila e imprime os diagnósticos; `None` se o programa foi rejeitado.
/// No perfil de produção (`prod`), o orçamento é provado com a entrada em bytes.
fn compile_or_report(path: &str, src: &str, st: Style, prod: bool) -> Option<Compiled> {
    match if prod { athc::compile_prod(src) } else { compile(src) } {
        Ok(c) => {
            // avisos experimentais na saída de erro: não recusam e não mudam a saída do comando
            for d in &c.check.warnings {
                eprintln!("{}", athc::render_warning(src, path, d, st));
            }
            Some(c)
        }
        Err(diags) => {
            for d in &diags {
                println!("{}", render(src, path, d, st));
            }
            let stratum = diags[0].stratum;
            let tail =
                if stratum < ath_check::Stratum::E6 { "; os estratos seguintes não foram avaliados" } else { "" };
            println!("{}: {} diagnóstico(s) no estrato {}{}", st.red("rejeitado"), diags.len(), stratum.name(), tail);
            None
        }
    }
}

fn cmd_check(opts: &Opts, st: Style) -> Result<bool, String> {
    let (path, src) = load(opts)?;
    let Some(c) = compile_or_report(&path, &src, st, prod(opts)) else {
        // E7.2b: uma propriedade de fluxo aprovada não pode ser lida como aprovação do programa
        let fl = athc::flow_lines(&src);
        if !fl.is_empty() {
            println!("nota: o programa foi rejeitado; as linhas de fluxo abaixo descrevem só a propriedade de fluxo de cada handler");
        }
        for l in fl {
            println!("{l}");
        }
        if opts.one("cee-manifesto").is_some() {
            println!("CEE-S: não avaliada (o programa foi rejeitado pelo verificador convencional)");
        }
        return Ok(false);
    };
    println!("$ athc check {path}");
    print!("{}", summary(&c, st));
    // Ciclo 2, E3: quem decidiu E0412, D15 e E0440 em cada handler
    for u in &c.check.flow {
        let mark =
            if matches!(u.state, ath_check::flow::State::Certified { .. }) { st.green("✓") } else { st.bold("!") };
        println!("{mark} {}", u.line());
    }
    if !c.check.warnings.is_empty() {
        println!(
            "{} aviso experimental E0453: {} chamada(s) parecem combinar origens aprovadas distintas (análise parcial, não certifica)",
            st.bold("!"),
            c.check.warnings.len()
        );
    }
    // **As ligações** (RC5): o que o programa alcança no mundo, e com que segredo (só o nome).
    for i in &c.module.items {
        if let ath_syntax::ast::Item::Bind(b) = i {
            let url = match (&b.mcp, &b.url) {
                (Some(ath_syntax::ast::BindUrl::Env(v)), _) => format!("servidor MCP de env({v})"),
                (Some(ath_syntax::ast::BindUrl::Lit(c)), _) => format!("servidor MCP `{c}`"),
                (None, ath_syntax::ast::BindUrl::Lit(u)) => u.clone(),
                (None, ath_syntax::ast::BindUrl::Env(v)) => format!("env({v})"),
            };
            println!(
                "{} ligação `{}`: {} ferramenta(s) → {url}{}{}",
                st.green("✓"),
                b.name.name,
                b.routes.len() + b.calls.len(),
                b.auth.as_ref().map(|s| format!(" · segredo `{s}` (por referência)")).unwrap_or_default(),
                if b.status.is_some() { " · consulta por chave" } else { "" }
            );
        }
    }
    // **O nível de garantia de cada autoridade** (RC4): a compatibilidade com as formas
    // anteriores é explícita, nunca confundida com a garantia temporal.
    let mut weak = Vec::new();
    for i in &c.module.items {
        if let ath_syntax::ast::Item::Authority(d) = i {
            let g = d.guarantee();
            let missing = d.missing();
            if g == ath_syntax::ast::Guarantee::Temporal {
                println!("{} autoridade `{}`: garantia {}", st.green("✓"), d.name.name, g.name());
            } else {
                println!(
                    "{} autoridade `{}`: garantia {} · falta: {}",
                    st.bold("!"),
                    d.name.name,
                    g.name(),
                    missing.join(", ")
                );
                weak.push((d.name.name.clone(), g));
            }
        }
    }
    if opts.one("strict-authority").is_some() && !weak.is_empty() {
        for (n, g) in &weak {
            eprintln!("erro[E0430]: a autoridade `{n}` tem garantia {}, mais fraca que a temporal (RC4) exigida por --strict-authority", g.name());
        }
        return Ok(false);
    }
    if ["cee-manifesto", "cee-k", "cee-pi", "cee-chave", "cee-agora"].iter().any(|k| opts.one(k).is_some()) {
        return cee_s(opts, &c, st);
    }
    Ok(true)
}

/// E7.2b: o juízo CEE-S, depois do verificador convencional e sobre o mesmo AST (ajuste 4.4).
fn cee_s(opts: &Opts, c: &athc::Compiled, st: Style) -> Result<bool, String> {
    let arq = |k: &str| -> Result<Vec<u8>, String> {
        let p = opts.one(k).ok_or_else(|| format!("a CEE-S exige `--{k}`"))?;
        std::fs::read(p).map_err(|e| format!("{p}: {e}"))
    };
    let k = ath_cee::catalogo::Catalogo::le(&arq("cee-k")?).map_err(|e| format!("K: {e}"))?;
    let pi = ath_cee::catalogo::TabelaPi::le(&arq("cee-pi")?).map_err(|e| format!("Π: {e}"))?;
    let chave: [u8; 32] = opts
        .one("cee-chave")
        .and_then(ath_cee::canonico::de_hex)
        .and_then(|b| b.try_into().ok())
        .ok_or("a CEE-S exige `--cee-chave` com a chave pública Ed25519 do operador (64 dígitos hexadecimais)")?;
    let agora: i64 = match opts.one("cee-agora") {
        Some(t) => t.parse().map_err(|_| "`--cee-agora` deve ser segundos Unix".to_string())?,
        None => {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs()
                as i64
        }
    };
    let man = match ath_cee::manifesto::Manifesto::abre(&arq("cee-manifesto")?, &chave, &k, &pi, agora) {
        Ok(m) => m,
        Err(e) => {
            println!("{} CEE-S: não avaliada: {e}", st.red("✗"));
            println!("resultado: programa aceito pelo verificador convencional · CEE-S não certificada");
            return Ok(false);
        }
    };
    let j = ath_cee::juizo::julga(&c.module, &k, &pi, &man);
    for e in &j.emissoes {
        let rota = e.rota.as_deref().map(|r| format!(" `{r}`")).unwrap_or_default();
        match &e.resultado {
            Ok(a) => {
                let res = a
                    .obrigacoes
                    .iter()
                    .filter(|(_, _, o)| matches!(o, ath_cee::modelo::Obrigacao::Residual(_)))
                    .count();
                let mut extra = if res > 0 { format!(" · {res} resíduo(s) por requisição") } else { String::new() };
                if !a.classe_julgada {
                    extra.push_str(" · classe não julgada (só compensador)");
                }
                println!("{} cee `{}` {}{rota} → {}{extra}", st.green("✓"), e.ferramenta, e.papel, a.operacao);
            }
            Err(m) => println!("{} cee `{}` {}{rota}: {m}", st.bold("!"), e.ferramenta, e.papel),
        }
    }
    for (n, r) in &j.modelos {
        match r {
            Ok(()) => println!("{} cee modelo `{n}`: contrato autorizado pelo manifesto", st.green("✓")),
            Err(m) => println!("{} cee modelo `{n}`: {m}", st.bold("!")),
        }
    }
    for (b, v, o, pre) in &j.partida {
        let base: String = pre.iter().map(|s| format!("/{s}")).collect();
        println!("  cee partida `{b}`: env({v}) deve ser {o}{base} (conferido na partida, E7.2c)");
    }
    let ok = j.certificado();
    println!(
        "resultado: programa aceito pelo verificador convencional · CEE-S {} (estática; manifesto seq {}, sem monitor: não é certificação de execução)",
        if ok { st.green("certificada") } else { st.red(&format!("não certificada, {} recusa(s)", j.recusas())) },
        man.seq
    );
    Ok(ok)
}

/// E7.2c: o programa declara autoridade temporal (depende da âncora e da testemunha de tempo)?
fn arx_temporal(m: &ath_syntax::ast::Module) -> bool {
    m.items.iter().any(|i| matches!(i, Item::Authority(a) if a.clock.is_some() || a.anchored))
}

/// `athc operacoes prog.ath` (protótipo, 27/11/2026): para cada chamada de ferramenta, se os
/// argumentos vindos de valores endossados formam uma só operação aprovada. Não muda a aceitação.
fn cmd_operacoes(opts: &Opts, st: Style) -> Result<bool, String> {
    let (path, src) = load(opts)?;
    let Some(c) = compile_or_report(&path, &src, st, false) else { return Ok(false) };
    let line = |lo: u32| src[..lo as usize].matches('\n').count() + 1;
    for s in ath_syntax::operations::analyze(&c.module) {
        use ath_syntax::operations::Finding::*;
        let what = match &s.finding {
            Uma => "uma operação".to_string(),
            SemOrigem => "sem origem endossada".to_string(),
            Transformada => "uma operação, transformada".to_string(),
            Agregacao(ops) => {
                format!("AGREGAÇÃO sobre {}", ops.iter().map(|o| o.what.clone()).collect::<Vec<_>>().join(" | "))
            }
            Mistura(ops) => format!(
                "MISTURA de {} operações: {}",
                ops.len(),
                ops.iter().map(|o| format!("{} @L{}", o.what, line(o.at.lo))).collect::<Vec<_>>().join(" | ")
            ),
        };
        println!("  L{:<4} {:<28} {}", line(s.call.lo), s.tool, what);
    }
    Ok(true)
}

/// `athc obligations prog.ath [--json]`: o destino de cada contrato `requires` (Rev13, M-I) —
/// descarregado estaticamente (levantado para um `refine`) ou lacuna dinâmica, com o motivo.
fn cmd_obligations(opts: &Opts, st: Style) -> Result<bool, String> {
    let (path, src) = load(opts)?;
    let Some(c) = compile_or_report(&path, &src, st, false) else { return Ok(false) };
    let ob = ath_syntax::obligations::analyze(&c.module);
    let line = |sp: ath_syntax::Span| src[..sp.lo as usize].matches('\n').count() + 1;
    let mut rows = Vec::new();
    for s in &ob.sites {
        let (status, why) = match &s.status {
            ath_syntax::obligations::Status::Discharged { refines } => (
                "descarregada",
                format!(
                    "levantada para o refine em {}",
                    refines.iter().map(|r| format!("L{}", line(*r))).collect::<Vec<_>>().join(", ")
                ),
            ),
            ath_syntax::obligations::Status::Dynamic { reason } => ("dinâmica", reason.clone()),
        };
        rows.push(serde_json::json!({ "tool": s.tool, "line": line(s.call), "status": status, "reason": why }));
    }
    let lifted: Vec<serde_json::Value> = ob
        .lifted
        .iter()
        .flat_map(|((lo, _), ls)| {
            let l = src[..*lo as usize].matches('\n').count() + 1;
            ls.iter().map(move |x| {
                serde_json::json!({ "refine_line": l, "tool": x.tool, "variant": x.variant,
                "path": x.path.iter().map(|p| match p { ath_syntax::obligations::Step::Elem => "[*]".to_string(),
                    ath_syntax::obligations::Step::Field(v, f) => format!("{v}.{f}") }).collect::<Vec<_>>(),
                "binds": x.binds })
            })
        })
        .collect();
    if opts.one("format") == Some("json") {
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "sites": rows, "lifted": lifted })).unwrap());
        return Ok(true);
    }
    println!("$ athc obligations {path}");
    for r in &rows {
        println!(
            "  L{:<4} {:<24} {:<13} {}",
            r["line"],
            r["tool"].as_str().unwrap_or(""),
            r["status"].as_str().unwrap_or(""),
            r["reason"].as_str().unwrap_or("")
        );
    }
    for l in &lifted {
        println!(
            "  refine L{} ⇐ {} ({} em {})",
            l["refine_line"],
            l["tool"].as_str().unwrap_or(""),
            l["variant"].as_str().unwrap_or(""),
            l["path"]
        );
    }
    Ok(true)
}

fn cmd_hash(opts: &Opts, st: Style) -> Result<bool, String> {
    let (path, src) = load(opts)?;
    let Some(c) = compile_or_report(&path, &src, st, false) else { return Ok(false) };
    let dir = PathBuf::from(opts.one("codex").unwrap_or(".codex"));
    ath_codex::write_store(&c.codex, &dir).map_err(|e| format!("falha ao gravar o Codex: {e}"))?;
    println!("{:<8} {:<18} {:<14} depende de", "tipo", "nome", "hash");
    for e in &c.codex.entries {
        let deps: Vec<String> =
            e.deps.iter().map(|d| format!("{d}#{}", &c.codex.hash_of(d).unwrap_or("?")[..6])).collect();
        println!("{:<8} {:<18} #{:<13} {}", e.kind, e.name, ath_codex::short(&e.hash), deps.join(", "));
    }
    println!("{:<8} {:<18} #{}", "raiz", "-", ath_codex::short(&c.codex.root));
    println!("{}", st.dim(&format!("Codex gravado em {}", dir.display())));
    Ok(true)
}

fn read_json(p: &Path) -> Result<serde_json::Value, String> {
    let s = std::fs::read_to_string(p).map_err(|e| format!("não foi possível ler `{}`: {e}", p.display()))?;
    serde_json::from_str(&s).map_err(|e| format!("JSON inválido em `{}`: {e}", p.display()))
}

fn fixture(opts: &Opts, flag: &str, file: &str, default_name: &str) -> Option<PathBuf> {
    if let Some(p) = opts.one(flag) {
        return Some(PathBuf::from(p));
    }
    let candidate = Path::new(file).parent().unwrap_or(Path::new(".")).join("fixtures").join(default_name);
    candidate.exists().then_some(candidate)
}

/// **`athc resume` (RC5)**: retoma, num processo novo, a execução que um WAL registra. Primeiro
/// a recuperação fecha as intenções em aberto pelo protocolo de cada provedor (sem compensar as
/// sagas: elas continuam); depois o programa é re-executado desde o início, com as entradas já
/// observadas vindas do WAL, e segue ao vivo a partir da fronteira da queda (`arx::resume`).
fn cmd_resume(opts: &Opts, st: Style) -> Result<bool, String> {
    if opts.one("wal").is_none() {
        return Err("`athc resume` exige --wal (a execução a retomar)".into());
    }
    // E7.2c: numa retomada certificada a âncora não é contatada (canal fora do monitor)
    if opts.one("cee").is_some() && opts.one("anchor").is_some() {
        return Err(
            "`--anchor` não é aceito numa retomada certificada (canal fora do monitor); nada foi executado".into()
        );
    }
    // RC5.1: a fita é conferida contra a âncora ANTES da fase de recuperação. A recuperação
    // reenvia operações idempotentes em aberto: nenhuma chamada sai com a fita adulterada.
    if let Some(a) = opts.one("anchor") {
        let (path, src) = load(opts)?;
        let Some(c) = compile_or_report(&path, &src, st, false) else { return Ok(false) };
        let temporal = c
            .module
            .items
            .iter()
            .any(|i| matches!(i, Item::Authority(d) if d.guarantee() == ath_syntax::ast::Guarantee::Temporal));
        if temporal {
            let wp = opts.one("wal").unwrap_or_default();
            let wal = Wal::open(PathBuf::from(wp)).map_err(|e| e.to_string())?;
            // um WAL com a derivação nova não é de um programa com autoridade temporal (`K0008`):
            // a recusa vem antes de a âncora ser consultada
            if wal.log.entries.first().is_some_and(|e| e["kind"] == RUN_KEYIDS) {
                return Err(arx::keyid::refusal(&c.module).unwrap_or_default());
            }
            let run = wal.log.entries.first().and_then(|e| e["detail"]["run"].as_str()).unwrap_or_default().to_string();
            let tape = Wal::open(PathBuf::from(format!("{wp}.tape"))).map_err(|e| e.to_string())?;
            let mut anchor =
                arx::anchor::TcpAnchor::new(a.strip_prefix("tcp://").unwrap_or(a), 5.0)?.with_key(anchor_key(opts)?);
            arx::tape_verify(&mut anchor, &c.codex.root, &run, &tape.log.entries, true)?;
        }
    }
    let mut pre = Opts { file: opts.file.clone(), flags: opts.flags.clone() };
    pre.flags.insert("intents-only".into(), vec![String::new()]);
    pre.flags.remove("kill-at");
    println!("{} retomada, fase 1: as obrigações em aberto", st.bold("↻"));
    let code = recover(&pre, st)?;
    if code == 2 {
        return Ok(false);
    }
    println!("{} retomada, fase 2: o programa, das entradas gravadas até a fronteira da queda", st.bold("↻"));
    cmd_run(opts, st, true)
}

/// **`athc supervise` (RC6)**: executa o programa e, se o processo cair, o retoma. É a camada
/// que faltava entre "há um comando que retoma" e "o agente termina sem ninguém olhando".
///
/// O supervisor é um processo pai sem estado próprio: o que ele sabe está no WAL. Se o WAL já
/// registra uma execução, ele começa pela retomada; por isso o próprio supervisor pode cair e
/// ser iniciado de novo. A cada tentativa lança `athc run` ou `athc resume` como processo filho
/// e classifica o fim dele:
///
/// | o filho | o supervisor |
/// |---|---|
/// | terminou com sucesso | confere o WAL: sem obrigação escalada, sai 0; com alguma, sai 3 |
/// | terminou com falha do programa (saída 1) | não é queda: o programa decidiu. Sai 1, sem retomar |
/// | recusou antes de executar (saída 2: fita adulterada, outra história, ambiente) | sai 4, sem retomar |
/// | foi morto por sinal, entrou em pânico, ou passou do prazo da tentativa | é queda: espera e retoma |
/// | caiu mais vezes que `--max-resumes` | desiste e sai 5: o que está em aberto fica no WAL |
///
/// Resultado desconhecido nunca vira sucesso nem tentativa infinita: uma obrigação que o
/// programa transferiu (`transfer`) ou que a recuperação escalou aparece na saída 3, com a chave.
fn cmd_supervise(opts: &Opts, st: Style) -> Result<u8, String> {
    use std::io::Write as _;
    let wp = opts.one("wal").ok_or("`athc supervise` exige --wal: é nele que a execução sobrevive à queda")?;
    let file = opts.file.clone().ok_or("informe o arquivo .ath")?;
    let num = |k: &str, default: f64| -> Result<f64, String> {
        opts.one(k).map_or(Ok(default), |v| v.parse::<f64>().map_err(|_| format!("--{k} inválido")))
    };
    let max_resumes = num("max-resumes", 5.0)? as u32;
    let mut backoff = num("backoff", 1.0)?;
    let attempt_timeout = num("attempt-timeout", 0.0)?;
    // quedas injetadas, uma por tentativa: só para demonstração e teste
    let kills: Vec<&str> = opts.one("inject-kills").map(|k| k.split(',').collect()).unwrap_or_default();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let own = ["max-resumes", "backoff", "attempt-timeout", "inject-kills", "kill-at"];
    let mut pass: Vec<String> = Vec::new();
    let mut keys: Vec<&String> = opts.flags.keys().collect();
    keys.sort();
    for k in keys.into_iter().filter(|k| !own.contains(&k.as_str())) {
        for v in &opts.flags[k] {
            pass.push(format!("--{k}"));
            if !["inspect", "retry-escalated", "strict-authority", "no-bind"].contains(&k.as_str()) {
                pass.push(v.clone());
            }
        }
    }
    let log_path = format!("{wp}.supervisor.jsonl");
    let note = |entry: serde_json::Value| {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = writeln!(f, "{entry}");
        }
    };
    let mut attempt = 0u32;
    let mut resumes = 0u32;
    loop {
        // o WAL decide: se já registra a execução, é retomada (inclusive depois de o próprio
        // supervisor ter caído)
        let started = std::fs::metadata(wp).is_ok_and(|m| m.len() > 0);
        let mode = if started { "resume" } else { "run" };
        // (o limite conta quedas, não retomadas: uma queda antes de o WAL existir também conta)
        if resumes > max_resumes {
            println!(
                "{} supervisor: {} queda(s), limite de {} retomada(s) atingido; desisto. O que está em aberto continua no WAL `{wp}`",
                st.red("✗"),
                attempt,
                max_resumes
            );
            note(json!({ "attempt": attempt, "outcome": "gave-up", "at": now_unix() }));
            return Ok(5);
        }
        let mut c = std::process::Command::new(&exe);
        c.arg(mode).arg(&file).args(&pass);
        if let Some(k) = kills.get(attempt as usize) {
            c.args(["--kill-at", k]);
        }
        println!("{} supervisor: tentativa {} ({mode})", st.bold("⟳"), attempt + 1);
        let t0 = std::time::Instant::now();
        let mut child = c.spawn().map_err(|e| format!("não foi possível lançar o executor: {e}"))?;
        let pid = child.id();
        let (status, timed_out) = loop {
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(s) => break (s, false),
                None if attempt_timeout > 0.0 && t0.elapsed().as_secs_f64() > attempt_timeout => {
                    let _ = child.kill();
                    break (child.wait().map_err(|e| e.to_string())?, true);
                }
                None => std::thread::sleep(std::time::Duration::from_millis(25)),
            }
        };
        #[cfg(unix)]
        let signal = std::os::unix::process::ExitStatusExt::signal(&status);
        #[cfg(not(unix))]
        let signal: Option<i32> = None;
        let outcome = match (status.code(), signal, timed_out) {
            (_, _, true) => "timeout".to_string(),
            (_, Some(sig), _) => format!("signal:{sig}"),
            (Some(c), _, _) => format!("exit:{c}"),
            _ => "unknown".to_string(),
        };
        note(json!({ "attempt": attempt + 1, "mode": mode, "pid": pid, "outcome": outcome, "at": now_unix(),
                     "seconds": t0.elapsed().as_secs_f64() }));
        attempt += 1;
        match status.code() {
            Some(0) if !timed_out => {
                // terminou: há resultado desconhecido que o programa transferiu ou a recuperação escalou?
                let wal = Wal::open(PathBuf::from(wp)).map_err(|e| e.to_string())?;
                let mut last: HashMap<String, String> = HashMap::new();
                for e in &wal.log.entries {
                    if let (Some(kind), Some(key)) = (e["kind"].as_str(), e["detail"]["key"].as_str()) {
                        if matches!(kind, "intent" | "close" | "escalate") {
                            last.insert(key.to_string(), kind.to_string());
                        }
                    }
                }
                let mut unknown: Vec<&String> =
                    last.iter().filter(|(_, k)| k.as_str() != "close").map(|(key, _)| key).collect();
                unknown.sort();
                if unknown.is_empty() {
                    println!(
                        "{} supervisor: concluído em {attempt} tentativa(s), {resumes} retomada(s)",
                        st.green("✓")
                    );
                    return Ok(0);
                }
                println!(
                    "{} supervisor: o programa terminou, mas {} operação(ões) têm RESULTADO DESCONHECIDO ({}); exigem conferência humana ou `athc recover --retry-escalated`",
                    st.red("!"),
                    unknown.len(),
                    unknown.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", ")
                );
                return Ok(3);
            }
            Some(1) if !timed_out => {
                println!(
                    "{} supervisor: o programa terminou com falha; não é uma queda, não há o que retomar",
                    st.red("✗")
                );
                return Ok(1);
            }
            Some(2) if !timed_out => {
                println!(
                    "{} supervisor: o executor recusou antes de executar; nada foi feito nesta tentativa, não retomo",
                    st.red("✗")
                );
                return Ok(4);
            }
            _ => {
                println!(
                    "{} supervisor: o executor caiu ({outcome}, pid {pid}); retomo em {backoff:.1} s",
                    st.red("↯")
                );
                resumes += 1;
                if resumes > max_resumes {
                    continue;
                }
                std::thread::sleep(std::time::Duration::from_secs_f64(backoff));
                backoff = (backoff * 2.0).min(60.0);
            }
        }
    }
}

fn cmd_run(opts: &Opts, st: Style, resume: bool) -> Result<bool, String> {
    let (path, src) = load(opts)?;
    // E7.2c: a execução certificada abre o manifesto e fixa o `ath-flow` ANTES de compilar
    let cee = match cee_exec::config(&|k| opts.one(k).map(String::from))? {
        Some(cfg) => {
            for o in ["host", "anchor", "clock", "record", "no-bind", "world"] {
                if opts.one(o).is_some() {
                    return Err(format!(
                        "`--{o}` não é aceito numa execução certificada (canal fora do monitor); nada foi executado"
                    ));
                }
            }
            if opts.one("provider") == Some("openai") && opts.one("replay").is_some() {
                return Err("`--replay` e `--provider openai` juntos".into());
            }
            Some(cee_exec::abre(cfg).map_err(|e| format!("CEE: {e}; nada foi executado"))?)
        }
        None => None,
    };
    // no perfil de produção, o orçamento que autoriza a execução é o provado com a entrada em bytes
    let Some(c) = compile_or_report(&path, &src, st, prod(opts)) else { return Ok(false) };
    // RC5: a execução a retomar. O WAL diz qual é (execução, agente, evento, argumentos).
    let mut resumed: Option<(Wal, serde_json::Value)> = None;
    let mut in_tape: Option<Wal> = None;
    if resume {
        let wp = opts.one("wal").unwrap_or_default();
        let w = Wal::open(PathBuf::from(wp)).map_err(|e| e.to_string())?;
        if w.read.fresh {
            return Err(format!("W0003: o WAL `{wp}` não existe: não há execução a retomar"));
        }
        let mut w = w;
        let Some(head) = wal_head(&mut w, wp)? else {
            return Err(format!("W0004: o WAL `{wp}` não começa com o registro da execução (`run`)"));
        };
        if head["program"].as_str() != Some(c.codex.root.as_str()) {
            return Err(format!(
                "W0004: o WAL é de outro programa (Codex #{}), não de `{path}` (Codex #{})",
                ath_codex::short(head["program"].as_str().unwrap_or_default()),
                ath_codex::short(&c.codex.root)
            ));
        }
        in_tape = Some(Wal::open(PathBuf::from(format!("{wp}.tape"))).map_err(|e| e.to_string())?);
        resumed = Some((w, head));
    }
    let head_str = |k: &str| resumed.as_ref().and_then(|(_, h)| h[k].as_str().map(String::from));
    println!("{} verificado: E0 E1 E2 E3 E5 E6 · Codex #{}", st.green("✓"), ath_codex::short(&c.codex.root));

    let agent = match opts.one("agent").map(String::from).or(head_str("agent")) {
        Some(a) => a,
        None => c
            .module
            .items
            .iter()
            .find_map(|i| if let Item::Agent(a) = i { Some(a.name.name.clone()) } else { None })
            .ok_or("o módulo não declara agentes")?,
    };
    let world_json = match fixture(opts, "world", &path, "world.json") {
        Some(p) => read_json(&p)?,
        None => json!({}),
    };
    let run_id = head_str("run").or(opts.one("run-id").map(String::from)).unwrap_or_else(fresh_run_id);
    // Ciclo 2: a derivação das identidades externas das chaves. Numa retomada, é a do cabeçalho
    // do WAL, qualquer que seja a opção: uma execução não troca a identidade de uma operação
    // pendente. Numa execução nova, é a legada, a não ser com `--key-ids hmac`.
    if let Some(o) = opts.one("key-ids").filter(|o| !matches!(*o, "legacy" | "hmac")) {
        return Err(format!("--key-ids espera `legacy` ou `hmac`, não `{o}`"));
    }
    let key_ids = match &resumed {
        Some((_, head)) => KeyIds::from_head(head, &run_id)?,
        None if opts.one("key-ids") == Some("hmac") => KeyIds::fresh(&run_id)?,
        None => KeyIds::legacy(&run_id),
    };
    // K0008 e K0009 antes de o host ser montado (ligar um `bind` MCP já inicia o servidor) e antes
    // de qualquer contato com a âncora
    if let Some(why) = arx::keyid::refusal(&c.module).filter(|_| key_ids.hardened()) {
        return Err(why);
    }
    if resumed.is_some() && opts.one("key-ids").is_some_and(|o| (o == "hmac") != key_ids.hardened()) {
        println!(
            "  {} --key-ids ignorado: a execução retomada continua com a derivação {} do seu WAL",
            st.bold("!"),
            if key_ids.hardened() { "hmac" } else { "legada" }
        );
    }
    // E7.2c: a partida certificada (CEE-S refeita no programa carregado, obrigações de partida,
    // estado e revogação, monitor e autoverificação), antes de montar o host e o provedor
    let gov = match cee {
        Some(a) => {
            if arx_temporal(&c.module) {
                return Err("CEE: um programa com autoridade temporal depende da âncora (canal fora do monitor); nada foi executado".into());
            }
            let decisoes = PathBuf::from(match opts.one("cee-decisoes") {
                Some(p) => p.to_string(),
                None => {
                    format!("{}.cee.jsonl", opts.one("wal").or(opts.one("journal")).unwrap_or(".arx/journal.jsonl"))
                }
            });
            let timeout = opts.one("timeout").and_then(|t| t.parse::<f64>().ok()).unwrap_or(5.0);
            let env = |k: &str| std::env::var(k).ok();
            let head = resumed.as_ref().map(|(_, h)| h.clone());
            let g = cee_exec::partida(a, &c, &run_id, head.as_ref(), decisoes, timeout, &env)
                .map_err(|e| format!("CEE: {e}; nada foi executado"))?;
            println!(
                "{} CEE: execução certificada · manifesto seq {} · D {}",
                st.green("✓"),
                g.monitor.borrow().manifesto().seq,
                ath_codex::short(g.head["decisao"].as_str().unwrap_or_default())
            );
            Some(g)
        }
        None => {
            if resumed.as_ref().is_some_and(|(_, h)| h.get("cee").is_some_and(|x| x.is_object())) {
                return Err("a execução foi iniciada certificada (CEE) e não é retomada sem `--cee` (sem rebaixamento); nada foi executado".into());
            }
            None
        }
    };
    let has_binds = c.module.items.iter().any(|i| matches!(i, Item::Bind(_))) && opts.one("no-bind").is_none();
    let world: Box<dyn Host> = match opts.one("host") {
        Some(addr) => Box::new(remote_host(opts, addr, &run_id)?),
        // RC5: com `bind`, o provedor é o do programa; o host só traz a fotografia confiável
        None if has_binds && opts.one("world").is_none() => Box::new(remote_host(opts, NO_HOST, &run_id)?),
        None => Box::new(SimWorld::from_json(&world_json)?),
    };
    let governo = gov.as_ref().map(|g| arx::bind::Governo { monitor: g.monitor.clone(), agente: g.agente.clone() });
    let (world, bound) = bind_host(opts, &c.module, world, &run_id, governo)?;
    let mut tape: Option<(Rc<RefCell<Vec<arx::model::Exchange>>>, serde_json::Value)> = None;
    let provider: Box<dyn ModelProvider> = if let Some(cp) = opts.one("replay") {
        let c = Cassette::load(Path::new(cp))?;
        Box::new(OpenAiCompat::from_config(&c.config, Box::new(Replay::new(c.exchanges)))?)
    } else if opts.one("record").is_some() {
        if opts.one("provider") != Some("openai") {
            return Err("`--record` grava o tráfego de um modelo real: use `--provider openai`".into());
        }
        let mut p = openai_provider(opts)?;
        let t = Rc::new(RefCell::new(Vec::new()));
        let inner = std::mem::replace(&mut p.transport, Box::new(Replay::new(Vec::new())));
        p.transport = Box::new(Recorder { inner, tape: t.clone() });
        tape = Some((t, p.config_json()));
        Box::new(p)
    } else if let (Some(g), Some("openai")) = (&gov, opts.one("provider")) {
        // E7.2c: o canal de inferência sob o monitor (autoridade própria, por operação e modelo)
        let mut p = openai_provider(opts)?;
        p.transport = Box::new(arx::cee::TransporteGovernado {
            monitor: g.monitor.clone(),
            agente: g.agente.clone(),
            rotulos: g.rotulos.clone(),
            atual: None,
        });
        Box::new(p)
    } else {
        build_provider(opts, &path)?
    };
    let provider_name = provider.name();
    // a fotografia confiável é uma entrada do programa: a retomada exige a mesma
    let trusted_hash = blake3::hash(format!("{:?}", world.trusted_snapshot()).as_bytes()).to_hex().to_string();
    let mut arx = Arx::new(&c.module, world, provider);
    if let Some((w, head)) = &resumed {
        let tp = in_tape.as_ref().expect("fita");
        let rs = arx::resume::Resume::of(&w.log, &tp.log);
        let origin = tp.log.entries.first().map(|e| e["detail"].clone()).unwrap_or_default();
        if rs.settled_by_recovery {
            return Err(
                "R0653: `athc recover` já compensou as sagas desta execução: ela foi encerrada e não é retomável"
                    .into(),
            );
        }
        let _ = head;
        if origin["trusted"].as_str().is_some_and(|h| h != trusted_hash) {
            return Err(
                "R0652: a fotografia confiável (`--trusted`) não é a da execução original; nada foi executado".into()
            );
        }
        arx.resume = Some(rs);
    }
    arx.contracts = athc::contract_hashes(&c);
    arx.run_id = run_id.clone();
    if key_ids.hardened() {
        arx.set_key_ids(key_ids.clone())?;
    }
    arx.bound = bound;
    arx.now_unix = now_unix();
    arx.strict_input = prod(opts);
    // as cotas: com `--quotas`, valem entre execuções; no perfil de produção, um programa com
    // cota não executa sem o registro
    let has_quota = c.module.items.iter().any(|i| matches!(i, Item::Tool(t) if t.quota.is_some()));
    match opts.one("quotas") {
        Some(q) => arx.quotas = Some(arx::quota::QuotaLedger::new(Path::new(q))),
        None if has_quota && prod(opts) => {
            return Err(
                "Q0003: no perfil de produção as cotas do programa são contadas num registro durável; informe --quotas <arquivo>"
                    .into(),
            )
        }
        None => {}
    }
    // o recibo é conferido antes de qualquer efeito: uma execução não termina sem poder emiti-lo
    match (opts.one("receipt"), opts.one("receipt-key")) {
        (Some(_), None) => {
            return Err("--receipt exige --receipt-key (a chave privada do executor, `athc keygen`)".into())
        }
        (Some(_), Some(k)) => drop(read_secret(k)?),
        (None, _) if prod(opts) => {
            return Err(
                "L0012: no perfil de produção toda execução emite recibo; informe --receipt e --receipt-key".into()
            )
        }
        _ => {}
    }
    if let Some(g) = opts.one("grants") {
        arx.grants = GrantStore::open(Path::new(g))?;
        // com autoridade declarada, falha fechado na carga: uma concessão sem a assinatura dela
        // recusa o arquivo inteiro (o runtime também a ignora, em `s.authorizes`)
        // (RC4: num programa temporal a conferência espera o tempo atestado, mais abaixo)
        if !arx.authorities.is_empty() && !arx.temporal {
            for (i, x) in arx.grants.grants.iter().enumerate() {
                if let Err(why) = arx.attest_grant(x) {
                    return Err(format!(
                        "G0001: concessão {} ({}) sem assinatura válida de uma autoridade do programa ({why}); nada foi executado",
                        i + 1,
                        &x.id[..12]
                    ));
                }
            }
        }
        // a âncora: o registro é confrontado com ela agora, antes de qualquer coisa executar
        // (RC4: com autoridade temporal, a âncora é o registro unificado, ligado abaixo)
        match opts.one("anchor").filter(|_| !arx.temporal) {
            Some(a) => {
                let anchor = arx::anchor::TcpAnchor::new(a.strip_prefix("tcp://").unwrap_or(a), 5.0)?.with_key(anchor_key(opts)?);
                let program = arx.program.clone();
                arx.grants.attach_anchor(Box::new(anchor), &program, &run_id)?;
            }
            None if prod(opts) && !arx.temporal => {
                return Err(
                    "L0010: no perfil de produção o registro de consumo é ancorado (sem âncora, apagar o fim do registro devolve a concessão); informe --anchor tcp://… e --anchor-key"
                        .into(),
                )
            }
            None if !arx.temporal && arx.authorities.iter().any(|a| a.anchored) => {
                return Err(
                    "R0637: a autoridade do programa exige o registro de consumo ancorado; informe --anchor tcp://…"
                        .into(),
                )
            }
            None => {}
        }
    }
    // **RC4**: o registro unificado e a testemunha de tempo. Sem os dois, um programa com
    // autoridade temporal não executa (`R0639`, na primeira instrução da execução).
    if arx.temporal {
        // o relógio do executor nunca decide num programa temporal: sem tempo atestado, nenhuma
        // assinatura é válida (falha fechado)
        arx.now_unix = 0;
        if let (Some(a), Some(t)) = (opts.one("anchor"), opts.one("clock")) {
            let reg = arx::lifecycle::TcpRegistry::new(a, 5.0)?.with_key(anchor_key(opts)?);
            let time = arx::lifecycle::TcpTime::new(t, 5.0)?;
            arx.attach_lifecycle(Box::new(reg), Box::new(time))?;
            arx.lc_start().map_err(|e| format!("{}: {}; nenhum efeito", e.code, e.msg))?;
            for (i, x) in arx.grants.grants.iter().enumerate() {
                if let Err(why) = arx.attest_grant(x) {
                    return Err(format!(
                        "G0001: concessão {} ({}) sem assinatura válida de uma autoridade do programa ({why}, no tempo atestado); nada foi executado",
                        i + 1,
                        &x.id[..12]
                    ));
                }
            }
        }
    }
    // RC5: as concessões das operações já decididas desta execução. A re-execução passa pela
    // conferência antecipada (`refine`) como a original passou; a fronteira dessas operações
    // devolve o desfecho gravado e não consome nada. Uma operação nova que as reivindique é
    // recusada pelo registro de consumo (relido sob trava) ou pela âncora.
    if let Some(rs) = &arx.resume {
        for (k, d) in &rs.intents {
            let dead = k.strip_prefix('k').and_then(|n| n.parse().ok()).is_some_and(|n| rs.dead(n));
            for id in d["grants"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).filter(|_| !dead) {
                arx.replay_grants.insert(id.to_string());
                arx.grants.spent.remove(id);
            }
        }
    }
    if let Some(s) = opts.one("args-sig") {
        // a assinatura, ou o arquivo que a contém
        let sig = std::fs::read_to_string(s).map(|t| t.trim().to_string()).unwrap_or_else(|_| s.to_string());
        arx.args_attestation = Some((opts.flags.get("arg").cloned().unwrap_or_default(), sig));
    }
    let args_src: Vec<String> = opts.flags.get("arg").cloned().unwrap_or_default();
    let event = match opts.one("on").map(String::from).or(head_str("event")) {
        Some(e) => e,
        None => c
            .module
            .items
            .iter()
            .find_map(|i| match i {
                Item::Agent(a) if a.name.name == agent => a.handlers.first().map(|h| h.event.name.clone()),
                _ => None,
            })
            .ok_or_else(|| format!("agente `{agent}` sem handlers"))?,
    };
    let (_, h) = arx.handler(&agent, &event).ok_or_else(|| format!("handler `{agent}.{event}` não encontrado"))?;
    let raw: Vec<String> = opts.flags.get("arg").cloned().unwrap_or_default();
    if raw.len() != h.params.len() {
        return Err(format!("`{agent}.{event}` recebe {} argumento(s) via --arg", h.params.len()));
    }
    let mut args = Vec::new();
    for (p, r) in h.params.iter().zip(&raw) {
        let ty = p.ty.unlabeled().sig();
        let v = arx
            .literal_from_str(r, &p.ty)
            .ok_or_else(|| format!("`{r}` não é um literal do tipo `{ty}` (texto vai entre aspas: --arg '\"api\"')"))?;
        args.push(v);
    }

    let jpath = PathBuf::from(opts.one("journal").unwrap_or(".arx/journal.jsonl"));
    if let Some(dir) = jpath.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    if let Some((_, head)) = &resumed {
        let now: Vec<serde_json::Value> = args.iter().map(Value::to_json).collect();
        if head["args"] != json!(now) {
            return Err("R0652: os argumentos (`--arg`) não são os da execução original; nada foi executado".into());
        }
    }
    if let Some((mut w, _)) = resumed {
        if let Some(k) = opts.one("kill-at") {
            let (point, n) = k.split_once(':').ok_or("--kill-at espera ponto:N")?;
            let point = CrashPoint::parse(point).ok_or("--kill-at: ponto inválido")?;
            w.crash = Some((point, n.parse().map_err(|_| "--kill-at: N inválido")?));
            w.crash_mode = CrashMode::Kill;
        }
        let gen = arx.resume.as_ref().map_or(0, |r| r.generation) + 1;
        // A3: a identidade do passo. O nonce e o journal vêm ANTES da marca na fita: uma falha
        // aqui (o gerador, o `--journal`) não deixa um passo marcado sem journal (7ª revisão)
        let nonce = arx::step_nonce()?;
        arx.journal.stream_to(&jpath).map_err(|e| format!("falha ao abrir o journal: {e}; nada foi executado"))?;
        if let Some(t) = in_tape.as_mut() {
            t.append(0.0, "resume", json!({ "generation": gen, "nonce": nonce }));
            arx.step = Some(json!({ "run": run_id, "n": gen, "nonce": nonce }));
        }
        arx.wal = Some(w);
        arx.tape = in_tape;
    } else if let Some(wp) = opts.one("wal") {
        // todo efeito não reversível precisa de chave: sem ela não há intenção a persistir
        for i in &c.module.items {
            if let Item::Tool(t) = i {
                let keyed = t.params.iter().any(|p| p.ty.unlabeled().base_name() == "IdemKey");
                if t.class != ath_syntax::ast::EffClass::Reversible && !keyed {
                    return Err(format!(
                        "W0005: `--wal` exige uma chave (`own IdemKey`) em todo efeito não reversível; `{}` não tem",
                        t.name.name
                    ));
                }
            }
        }
        let mut w = Wal::open(PathBuf::from(wp)).map_err(|e| e.to_string())?;
        if !w.log.entries.is_empty() {
            return Err(format!(
                "W0004: o WAL `{wp}` já registra uma execução ({} registros); use `athc recover`, não `athc run`",
                w.log.entries.len()
            ));
        }
        // A3: o nonce do passo 0 e o journal, antes do cabeçalho do WAL: uma falha aqui não deixa
        // uma execução começada (7ª revisão)
        let nonce = arx::step_nonce()?;
        arx.journal.stream_to(&jpath).map_err(|e| format!("falha ao abrir o journal: {e}; nada foi executado"))?;
        if let Some(k) = opts.one("kill-at") {
            let (point, n) = k.split_once(':').ok_or("--kill-at espera ponto:N")?;
            let point = CrashPoint::parse(point).ok_or(
                "--kill-at: ponto deve ser authorized, logged, spent, reserved, intent, sent, confirmed ou closed",
            )?;
            w.crash = Some((point, n.parse().map_err(|_| "--kill-at: N inválido")?));
            w.crash_mode = CrashMode::Kill;
        }
        let mut head = json!({ "run": run_id, "program": c.codex.root, "agent": agent, "event": event,
                    "args": args.iter().map(Value::to_json).collect::<Vec<_>>() });
        // o registro de consumo que as intenções desta execução vão citar: a recuperação o lê
        if let Some(l) = arx.grants.ledger() {
            let abs = std::path::absolute(l).unwrap_or_else(|_| l.to_path_buf());
            head["ledger"] = json!(abs.display().to_string());
        }
        // com âncora, a recuperação é obrigada a confrontar o registro com ela
        if let Some(a) = opts.one("anchor").filter(|_| arx.grants.anchored()) {
            head["anchor"] = json!(a);
        }
        // RC4: a recuperação é obrigada a usar o mesmo registro unificado e a mesma testemunha
        if let (true, Some(a), Some(t)) = (arx.lc.is_some(), opts.one("anchor"), opts.one("clock")) {
            head["lifecycle"] = json!({ "anchor": a, "clock": t, "scope": arx.lc.as_ref().map(|l| l.scope.clone()) });
        }
        // E7.2c: a execução nasce certificada (e só assim é retomada), com a decisão que a governa
        if let Some(g) = &gov {
            head["cee"] = g.head.clone();
        }
        // o segredo da derivação vai ao disco, num arquivo só do dono, antes de qualquer efeito
        if let Some(k) = key_ids.head() {
            w.protect().map_err(|e| format!("K0004: o WAL `{wp}` não pôde ser protegido ({e}); nada foi enviado"))?;
            head["keyids"] = k;
        }
        // (com o segredo, o registro tem outro tipo: um executor anterior ao endurecimento não o
        // reconhece como cabeçalho e recusa o WAL, em vez de retomá-lo com as identidades legadas)
        w.append(0.0, if key_ids.hardened() { RUN_KEYIDS } else { "run" }, head);
        arx.wal = Some(w);
        // RC5: a fita das entradas, ao lado do WAL (que continua byte a byte o da RC4)
        // (uma fita sem o seu WAL é órfã: o WAL é novo, ela é posta de lado)
        let tp = PathBuf::from(format!("{wp}.tape"));
        if std::fs::metadata(&tp).is_ok_and(|m| m.len() > 0) {
            std::fs::rename(&tp, format!("{wp}.tape.orphan")).map_err(|e| e.to_string())?;
        }
        let mut t = Wal::open(tp).map_err(|e| e.to_string())?;
        t.append(
            0.0,
            "origin",
            json!({ "run": run_id, "program": c.codex.root, "trusted": trusted_hash, "nonce": nonce }),
        );
        arx.tape = Some(t);
        arx.step = Some(json!({ "run": run_id, "n": 0, "nonce": nonce }));
    } else if opts.one("kill-at").is_some() {
        return Err("`--kill-at` exige `--wal`".into());
    }

    let shown: Vec<String> = args.iter().map(Value::show).collect();
    println!(
        "{} {}.{}({})  {}",
        st.bold("▶"),
        agent,
        event,
        shown.join(", "),
        st.dim(&format!("provedor: {provider_name}"))
    );
    // RC5.1: numa execução com autoridade temporal (a âncora é parte do protocolo), a âncora
    // guarda também a marca da fita das entradas
    if let (Some(a), true) = (opts.one("anchor"), arx.tape.is_some() && arx.temporal) {
        let anchor =
            arx::anchor::TcpAnchor::new(a.strip_prefix("tcp://").unwrap_or(a), 5.0)?.with_key(anchor_key(opts)?);
        arx.tape_attach(Box::new(anchor), &c.codex.root, &run_id)?;
    }
    let result = arx.run(&agent, &event, args);
    // (a marca final da fita: o que a execução inteira observou)
    if let Err(e) = arx.tape_seal() {
        eprintln!("aviso: {e}");
    }
    println!("  {}", st.dim(&format!("{:>7}  {:>7}", "t", "+Δt")));
    for ev in &arx.events {
        println!(
            "  {:>7}  {:>7}  {}  {}",
            fmt::dec(ev.t, 1),
            format!("+{}", fmt::dec(ev.dt, 1)),
            ev.what,
            st.dim(&ev.detail)
        );
        if let Some(n) = &ev.note {
            println!("  {:>7}  {:>7}  {}", "", "", st.dim(&format!("↳ {n}")));
        }
        if let Some((ok, msg)) = &ev.verdict {
            let mark = if *ok { st.green(&format!("✓ {msg}")) } else { st.red(&format!("✗ {msg}")) };
            println!("  {:>7}  {:>7}  {}", "", "", mark);
        }
    }
    if let Some(rs) = &arx.resume {
        println!(
            "{} retomada: {} entrada(s) do WAL, {} chamada(s) ao vivo{}",
            st.bold("↻"),
            rs.replayed,
            rs.live,
            arx.diverged.as_ref().map(|d| format!(" · DIVERGENTE: {d}")).unwrap_or_default()
        );
    }
    let ok = match &result {
        Ok(v) if arx.diverged.is_some() => {
            println!("{} abortado: R0650 retomada divergente (resultado descartado: {})", st.red("✗"), v.show());
            false
        }
        Ok(v) => {
            println!("{} resultado: {}", st.bold("◀"), v.show());
            true
        }
        Err(e) => {
            println!("{} abortado: {} {}", st.red("✗"), e.code, e.msg);
            false
        }
    };
    let m = &arx.meter;
    let lim_tok = m.lim_tok.map(fmt::int).unwrap_or_else(|| "∞".into());
    let lim_usd = m.lim_usd.map(|v| fmt::dec(v, 2)).unwrap_or_else(|| "∞".into());
    let lim_wall = m.lim_wall.map(fmt::secs).unwrap_or_else(|| "∞".into());
    println!();
    println!(
        "  {:<9} {} / {} tok · US$ {} / {} · {} / {}",
        "orçamento",
        fmt::int(m.tok),
        lim_tok,
        fmt::dec(m.usd, 4),
        lim_usd,
        fmt::secs(m.wall),
        lim_wall
    );
    let world = arx.host.summary();
    if !world.is_empty() {
        println!("  {:<9} {}", "mundo", world.join("; "));
    }
    if let Some(w) = &arx.wal {
        let stw = WalState::of(&w.log);
        println!(
            "  {:<9} {} · execução {} · {} registros · {} intenção(ões), {} em aberto",
            "wal",
            opts.one("wal").unwrap_or_default(),
            run_id,
            w.log.entries.len(),
            stw.intents.len(),
            stw.open().len()
        );
    }
    std::fs::write(&jpath, arx.journal.to_jsonl()).map_err(|e| format!("falha ao gravar o journal: {e}"))?;
    let chain = if Journal::verify(&arx.journal.entries).is_ok() { "cadeia íntegra" } else { "cadeia INVÁLIDA" };
    println!(
        "  {:<9} {} · {} entradas · cabeça #{} · {}",
        "journal",
        jpath.display(),
        arx.journal.entries.len(),
        &arx.journal.head[..12],
        chain
    );
    // **O recibo da execução** (Sprint 1): o journal ligado à chave do executor e, com âncora,
    // à marca que ela atesta para um nonce que é o resumo do recibo.
    // (as duas faltas foram recusadas antes de a execução começar)
    if let (Some(out), Some(k)) = (opts.one("receipt"), opts.one("receipt-key")) {
        let key = read_secret(k)?;
        let wal_head = arx.wal.as_ref().map(|w| w.log.head.clone());
        let body =
            arx::receipt::body(&c.codex.root, &run_id, &arx.journal, wal_head.as_deref(), env!("CARGO_PKG_VERSION"));
        let witness = match opts.one("anchor") {
            Some(a) => Some(arx::anchor::witness(
                a.strip_prefix("tcp://").unwrap_or(a),
                5.0,
                &arx::anchor::scope(&c.codex.root, &run_id),
                &arx::receipt::witness_nonce(&body),
                anchor_key(opts)?.as_ref(),
            )?),
            None => None,
        };
        let anchored = witness.is_some();
        let r = arx::receipt::sign(&key, body, witness);
        std::fs::write(out, format!("{r}\n")).map_err(|e| format!("falha ao gravar o recibo: {e}"))?;
        println!(
            "  {:<9} {out} · assinado por {}…{}",
            "recibo",
            &r["by"].as_str().unwrap_or_default()[..16],
            if anchored { " · com a testemunha da âncora" } else { "" }
        );
    }
    if let Some(cp) = opts.one("core-journal") {
        let core = Journal::core_view_with(&arx.journal.entries, &athc::compensable_tools(&c.module));
        std::fs::write(cp, core.to_jsonl()).map_err(|e| format!("falha ao gravar o journal do núcleo: {e}"))?;
        println!(
            "  {:<9} {cp} · {} entradas · cabeça #{} (vista do núcleo λ_Ath)",
            "núcleo",
            core.entries.len(),
            &core.head[..12]
        );
    }
    if let (Some((t, config)), Some(out)) = (&tape, opts.one("record")) {
        let cassette = Cassette {
            provider: provider_name.clone(),
            config: config.clone(),
            manifest: json!({
                "source_path": path,
                "program": src,
                "codex_root": c.codex.root,
                "agent": agent,
                "event": event,
                "args": arx.journal.entries.first().map(|e| e["detail"]["args"].clone()),
                "args_src": args_src,
                "world": world_json,
            }),
            exchanges: t.borrow().clone(),
            journal: arx.journal.to_jsonl(),
        };
        cassette.save(Path::new(out))?;
        println!("  {:<9} {out} · {} troca(s) HTTP gravada(s)", "cassete", cassette.exchanges.len());
    }
    if let Some(rp) = opts.one("report") {
        let actions: Vec<serde_json::Value> = arx
            .journal
            .entries
            .iter()
            .filter(|e| e["kind"] == "tool")
            .map(|e| json!({ "tool": e["detail"]["tool"], "args": e["detail"]["args"], "commit": e["detail"]["commit"] }))
            .collect();
        let report = json!({
            "ok": ok,
            "result": result.as_ref().ok().map(Value::to_json),
            "error": result.as_ref().err().map(|e| json!({ "code": e.code, "msg": e.msg })),
            "provider": provider_name,
            "world": arx.host.state(),
            "actions": actions,
            "journal": arx.journal.entries.iter().map(|e| e["kind"].clone()).collect::<Vec<_>>(),
            "infers": arx
                .journal
                .entries
                .iter()
                .filter(|e| e["kind"] == "infer")
                .map(|e| json!({
                    "attempt": e["detail"]["attempt"],
                    "output": e["detail"]["output"],
                    "note": e["detail"]["note"],
                    "invalid": e["detail"]["invalid"],
                }))
                .collect::<Vec<_>>(),
            "spent": { "tok": arx.meter.tok, "usd": arx.meter.usd, "wall": arx.meter.wall },
            "journal_head": arx.journal.head,
            "run": run_id,
            "grants_spent": arx.grants.spent.iter().cloned().collect::<Vec<_>>(),
            // Rev13 (M-V): dois registros separados. O semântico é a cabeça da cadeia da vista do
            // núcleo — determinístico, sem tempo nem latência: o que o programa fez. O de
            // evidências é a cabeça do journal integral — com as medições reais: como e quando.
            "digests": {
                "semantic": arx::journal::Journal::core_view_with(&arx.journal.entries, &athc::compensable_tools(&c.module)).head,
                "evidence": arx.journal.head,
            },
        });
        let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        std::fs::write(rp, text).map_err(|e| format!("falha ao gravar o relatório: {e}"))?;
    }
    Ok(ok)
}

fn build_provider(opts: &Opts, path: &str) -> Result<Box<dyn ModelProvider>, String> {
    let scripted = || -> Result<Scripted, String> {
        match fixture(opts, "models", path, "models.json") {
            Some(p) => Scripted::from_json(&read_json(&p)?),
            None => Ok(Scripted::default()),
        }
    };
    match opts.one("provider").unwrap_or("masked") {
        "masked" => Ok(Box::new(Masked { inner: Box::new(scripted()?) })),
        "scripted" => Ok(Box::new(scripted()?)),
        "openai" => Ok(Box::new(openai_provider(opts)?)),
        other => Err(format!("provedor desconhecido `{other}` (use masked, scripted ou openai)")),
    }
}

fn openai_provider(opts: &Opts) -> Result<OpenAiCompat, String> {
    let model = opts.one("model").or(opts.one("remote-model"));
    let mut p = OpenAiCompat::from_env(model, opts.one("base-url"))?;
    if let Some(c) = opts.one("constraint") {
        p.constraint = Constraint::parse(c).ok_or("--constraint deve ser json-schema, gbnf ou none")?;
    }
    if let Some(d) = opts.one("schema") {
        p.dialect = Dialect::parse(d).ok_or("--schema deve ser core ou full")?;
    }
    if p.api_key.is_none() && !p.base_url.contains("localhost") && !p.base_url.contains("127.0.0.1") {
        return Err(format!("sem chave para {}: defina OPENAI_API_KEY", p.base_url));
    }
    Ok(p)
}

/// Lê uma expressão de tipo (`Action`, `Int[2..64]`, `Text[..80]`) no contexto do módulo.
fn parse_type(src: &str) -> Result<TypeExpr, String> {
    let probe = format!("module probe\ntool probe(x: {src}) -> Unit ! {{}}");
    let m = parse_module(&probe).map_err(|e| format!("tipo inválido `{src}`: {}", e.msg))?;
    match m.items.into_iter().next() {
        Some(Item::Tool(t)) => Ok(t.params.into_iter().next().map(|p| p.ty).ok_or("tipo ausente")?),
        _ => Err(format!("tipo inválido `{src}`")),
    }
}

fn cmd_grammar(opts: &Opts, st: Style) -> Result<bool, String> {
    let (path, src) = load(opts)?;
    let Some(c) = compile_or_report(&path, &src, st, false) else { return Ok(false) };
    let ty_src = opts.one("type").ok_or("informe --type <Tipo>")?;
    let te = parse_type(ty_src)?;
    let shape = ath_grammar::shape_of(&c.module, &te)?;
    let fmt_sel = opts.one("format").unwrap_or("all");
    let bytes = ath_grammar::max_bytes(&shape);
    let show = |name: &str| fmt_sel == "all" || fmt_sel == name;
    if show("shape") {
        println!("{}", st.bold(&format!("# forma de `{ty_src}`")));
        println!("{shape:#?}");
        match bytes {
            Some(b) => println!("teto da codificação: {b} bytes ⇒ no máximo {b} tokens de saída por amostra"),
            None => println!("sem teto: algum `Text` não tem refinamento `Text[..n]`"),
        }
        println!();
    }
    if show("schema") {
        println!("{}", st.bold("# JSON Schema (response_format, strict)"));
        println!("{}", serde_json::to_string_pretty(&ath_grammar::to_json_schema(&shape)).unwrap_or_default());
        println!();
    }
    if show("gbnf") {
        println!("{}", st.bold("# GBNF (llama.cpp)"));
        print!("{}", ath_grammar::to_gbnf(&shape));
        println!();
    }
    if let Some(p) = opts.one("decode") {
        let limit = bytes.map_or(16_384, |b| b as usize);
        let t = ath_grammar::decode_following(&shape, p, limit)?;
        println!("{}", st.bold("# decodificação mascarada"));
        println!("proposta  {p}");
        println!("saída     {}", t.text);
        match t.deviation {
            None => println!("{} a proposta já pertencia ao tipo", st.green("✓")),
            Some(d) => {
                let allowed: Vec<String> = d.allowed.iter().map(|c| c.to_string()).collect();
                println!(
                    "{} desvio na posição {}: após {:?} o modelo queria {}; o tipo só admitia {}",
                    st.red("↳"),
                    d.pos,
                    d.prefix,
                    d.wanted.map(|c| format!("`{c}`")).unwrap_or_else(|| "encerrar".into()),
                    allowed.join(" | ")
                );
            }
        }
    }
    Ok(true)
}

/// Antes de abrir o journal de uma sessão do gateway: se o diretório de estado já tem um
/// `journal.jsonl` (e talvez um `receipt.json`), eles passam a `journal.N.jsonl` e
/// `receipt.N.json`, com o menor `N ≥ 1` livre. Abrir o journal trunca o arquivo; sem isto, uma
/// nova partida apagava a evidência da sessão anterior. Devolve o `N` usado.
fn keep_previous(state: &Path) -> Result<Option<u64>, String> {
    let (j, r) = (state.join("journal.jsonl"), state.join("receipt.json"));
    if !j.exists() && !r.exists() {
        return Ok(None);
    }
    let n = (1u64..)
        .find(|n| {
            !state.join(format!("journal.{n}.jsonl")).exists() && !state.join(format!("receipt.{n}.json")).exists()
        })
        .unwrap_or(1);
    for (from, to) in [(j, format!("journal.{n}.jsonl")), (r, format!("receipt.{n}.json"))] {
        if from.exists() {
            std::fs::rename(&from, state.join(&to))
                .map_err(|e| format!("falha ao guardar `{}` como `{to}`: {e}; nada foi exposto", from.display()))?;
        }
    }
    Ok(Some(n))
}

/// `athc gate <contrato.ath> --server "<comando>" --state <dir>`: o gateway MCP (`arx::gate`).
/// A entrada e a saída padrão são o canal MCP com o agente; tudo o que é para gente vai para a
/// saída de erro. O journal é gravado em `<dir>/journal.jsonl` entrada a entrada, as cotas em
/// `<dir>/quotas.jsonl` e, com `--receipt-key`, o recibo em `<dir>/receipt.json` quando o agente
/// fecha a conexão.
/// Se o journal deixou de poder ser gravado, o gateway fecha (`M0108`), não assina recibo e sai
/// com erro.
fn cmd_gate(opts: &Opts) -> Result<bool, String> {
    use std::io::{BufRead, Write};
    let path = opts.file.clone().ok_or("informe o contrato (.ath)")?;
    let src = std::fs::read_to_string(&path).map_err(|e| format!("falha ao ler `{path}`: {e}"))?;
    let c = match compile(&src) {
        Ok(c) => c,
        Err(ds) => {
            for d in &ds {
                eprintln!("{}", athc::render(&src, &path, d, Style { color: false }));
            }
            return Err(format!("o contrato `{path}` não foi aceito pelo verificador; nada foi exposto"));
        }
    };
    let rules = arx::gate::rules(&c.module)?;
    let server = opts.one("server").ok_or("informe --server \"<comando do servidor MCP>\"")?;
    let argv: Vec<String> = server.split_whitespace().map(String::from).collect();
    let state = PathBuf::from(opts.one("state").ok_or("informe --state <diretório> (journal, cotas e recibo)")?);
    std::fs::create_dir_all(&state).map_err(|e| format!("`{}`: {e}", state.display()))?;
    let timeout = match opts.one("timeout") {
        Some(t) => t.parse::<f64>().map_err(|_| "--timeout inválido")?,
        None => 5.0,
    };
    let key = match opts.one("receipt-key") {
        Some(k) => Some(read_secret(k)?),
        None => None,
    };
    let mut env: Vec<(String, String)> = Vec::new();
    for kv in opts.flags.get("server-env").into_iter().flatten() {
        let (k, v) = kv.split_once('=').ok_or("--server-env espera NOME=valor")?;
        env.push((k.to_string(), v.to_string()));
    }
    let sandbox = (prod(opts) || opts.one("mcp-sandbox").is_some()).then(|| {
        let paths = |k: &str| opts.flags.get(k).map(|v| v.iter().map(PathBuf::from).collect()).unwrap_or_default();
        arx::sandbox::Sandbox {
            read: paths("mcp-read"),
            write: paths("mcp-write"),
            deny_net: opts.one("mcp-net") == Some("deny"),
        }
    });
    let work = state.join("server-work");
    if sandbox.is_some() {
        std::fs::create_dir_all(&work).map_err(|e| format!("R0654: diretório de trabalho do servidor: {e}"))?;
    }
    let exec_path = std::env::var("PATH").ok();
    let conn = arx::mcp::Conn::open_in(
        &argv,
        &env,
        exec_path.as_deref(),
        timeout,
        sandbox.as_ref().map(|sb| (sb, work.as_path())),
    )
    .map_err(|e| format!("M0004: o servidor MCP não pôde ser ligado: {e}; nada foi exposto"))?;
    let pinned: Option<std::collections::BTreeMap<String, String>> = match opts.one("pins") {
        Some(p) => {
            let j = read_json(Path::new(p))?;
            let o = j.as_object().ok_or_else(|| format!("`{p}`: as fixações são um objeto ferramenta → BLAKE3"))?;
            Some(o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string())).collect())
        }
        None => None,
    };
    let pins = arx::gate::bind(&rules, &conn.tools, pinned.as_ref())?;
    if let Some(out) = opts.one("write-pins") {
        std::fs::write(out, format!("{}\n", json!(pins))).map_err(|e| format!("`{out}`: {e}"))?;
    }
    let run = opts.one("run-id").map(String::from).unwrap_or_else(fresh_run_id);
    let who = format!("{} · MCP {}", conn.server, conn.version);
    let hidden = conn.tools.len().saturating_sub(rules.len());
    let ledger = arx::quota::QuotaLedger::new(&state.join("quotas.jsonl"));
    // O que o operador entrega além do contrato. Tudo é lido e conferido antes de qualquer
    // ferramenta ser exposta; um arquivo que não bate com o contrato recusa a partida (M0005).
    let digest = |p: &str| -> Result<(serde_json::Value, String), String> {
        let bytes = std::fs::read(p).map_err(|e| format!("M0005: `{p}`: {e}; nada foi exposto"))?;
        let j = serde_json::from_slice(&bytes).map_err(|e| format!("M0005: `{p}`: {e}; nada foi exposto"))?;
        Ok((j, blake3::hash(&bytes).to_hex().to_string()))
    };
    let mut policy = arx::gate::Policy::default();
    if let Some(p) = opts.one("trusted") {
        let (j, d) = digest(p)?;
        // o avaliador de `requires` é o do ARX e empresta o módulo pelo processo inteiro
        let module: &'static ath_syntax::ast::Module = Box::leak(Box::new(c.module.clone()));
        policy.requires = Some((arx::gate::requires_of(module, &j)?, d));
    }
    if let Some(p) = opts.one("mandate") {
        let m = arx::gate::Mandate::from_json(&digest(p)?.0, &rules)?;
        // um mandato fora da validade não abre sessão (durante a sessão, a validade é conferida
        // a cada chamada: `M0109`)
        m.valid_at(now_unix()).map_err(|why| format!("M0005: mandato: {why}; nada foi exposto"))?;
        policy.mandate = Some(m);
    }
    if let Some(p) = opts.one("describe") {
        let (j, d) = digest(p)?;
        policy.describe = Some((arx::gate::describes(&j, &rules)?, d));
    }
    let with_requires = rules.values().filter(|r| r.requires).count();
    let notes = format!(
        "{}{}",
        match (&policy.requires, with_requires) {
            (Some(_), n) => format!(" · {n} `requires` conferido(s) contra o estado confiável"),
            (None, 0) => String::new(),
            (None, n) => format!(" · {n} ferramenta(s) com `requires` e sem --trusted: serão recusadas (M0105)"),
        },
        match &policy.mandate {
            Some(m) => format!(" · mandato #{} ({} ferramenta(s) com efeito)", &m.id[..12], m.tools.len()),
            None => " · sem mandato de sessão".to_string(),
        }
    );
    let mut gate =
        arx::gate::Gate::new(rules, conn, &c.codex.root, &run, &pins, &who, Some(ledger), timeout, Box::new(now_unix))
            .with_policy(policy);
    let jpath = state.join("journal.jsonl");
    // o journal e o recibo de uma sessão anterior neste diretório são guardados, não truncados
    let kept = keep_previous(&state)?;
    gate.journal.stream_to(&jpath).map_err(|e| format!("falha ao abrir o journal `{}`: {e}", jpath.display()))?;
    // o arquivo novo e os renomeados só existem de fato depois de o diretório ir para o disco
    std::fs::File::open(&state)
        .and_then(|d| d.sync_all())
        .map_err(|e| format!("falha ao sincronizar `{}`: {e}; nada foi exposto", state.display()))?;
    eprintln!(
        "athc gate: contrato #{} · execução {run} · servidor {who} · {} ferramenta(s) expostas, {hidden} do servidor não expostas{}{}{notes}",
        &c.codex.root[..12],
        gate.rules.len(),
        if pinned.is_some() { " · definições conferidas contra as fixações" } else { " · sem arquivo de fixações" },
        if sandbox.is_some() { " · servidor na caixa" } else { "" },
    );
    if let Some(n) = kept {
        eprintln!("athc gate: o journal da sessão anterior ficou em journal.{n}.jsonl");
    }
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(msg) => gate.handle(&msg),
            Err(_) => {
                Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "parse error" } }))
            }
        };
        if let Some(r) = reply {
            if writeln!(out, "{r}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
    let refused = gate.up.refused.clone();
    if !refused.is_empty() {
        gate.journal.push(0.0, "server-asks", json!({ "refused": refused }));
    }
    if let Some(e) = gate.journal.failed() {
        // o que está em disco não é o journal inteiro: não há o que assinar
        return Err(format!(
            "M0108: o journal `{}` deixou de ser gravado ({e}); o gateway fechou e não há recibo desta sessão",
            jpath.display()
        ));
    }
    if let Some(key) = key {
        let body = arx::receipt::body(&c.codex.root, &run, &gate.journal, None, env!("CARGO_PKG_VERSION"));
        let r = arx::receipt::sign(&key, body, None);
        let rp = state.join("receipt.json");
        std::fs::write(&rp, format!("{r}\n")).map_err(|e| format!("falha ao gravar o recibo: {e}"))?;
        eprintln!(
            "athc gate: recibo em {} · assinado por {}",
            rp.display(),
            &r["by"].as_str().unwrap_or_default()[..16]
        );
    }
    eprintln!("athc gate: {} entradas no journal {}", gate.journal.entries.len(), jpath.display());
    Ok(true)
}

/// `athc verify-receipt`: confere, sem rede, que o journal é o da execução que o recibo assina.
fn cmd_verify_receipt(opts: &Opts, st: Style) -> Result<bool, String> {
    let path = opts.file.clone().ok_or("informe o recibo")?;
    let read = |p: &str| std::fs::read_to_string(p).map_err(|e| format!("não foi possível ler `{p}`: {e}"));
    let receipt: serde_json::Value = serde_json::from_str(&read(&path)?).map_err(|e| format!("`{path}`: {e}"))?;
    let jp = opts.one("journal").ok_or("informe --journal (o journal da execução)")?;
    let mut entries = Vec::new();
    for (i, line) in read(jp)?.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        entries.push(serde_json::from_str(line).map_err(|e| format!("`{jp}`, linha {}: {e}", i + 1))?);
    }
    let key = arx::sign::parse_public(opts.one("key").ok_or("informe --key ed25519:… (a chave pública do executor)")?)?;
    let anchor = match opts.one("anchor-key") {
        Some(k) => Some(arx::sign::parse_public(k).map_err(|e| format!("--anchor-key: {e}"))?),
        None => None,
    };
    match arx::receipt::verify(&receipt, &entries, &key, anchor.as_ref()) {
        Ok(v) => {
            println!(
                "{} o journal é o da execução `{}` do programa #{}",
                st.green("✓"),
                v.run,
                &v.program[..12.min(v.program.len())]
            );
            println!("  {} entradas, {} efeito(s), assinatura do executor confere", v.entries, v.effects);
            match v.anchored {
                Some(Some(n)) => println!("  a âncora atestou a marca {n} do registro de consumo para este recibo"),
                Some(None) => println!("  o recibo tem a testemunha da âncora; não conferida (informe --anchor-key)"),
                None => println!("  sem testemunha da âncora"),
            }
            Ok(true)
        }
        Err(why) => {
            println!("{} recibo recusado: {why}", st.red("✗"));
            Ok(false)
        }
    }
}

fn cmd_verify(opts: &Opts, st: Style) -> Result<bool, String> {
    let path = opts.file.clone().ok_or("informe o journal")?;
    let s = std::fs::read_to_string(&path).map_err(|e| format!("não foi possível ler `{path}`: {e}"))?;
    let mut entries = Vec::new();
    for (i, line) in s.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        entries.push(serde_json::from_str(line).map_err(|e| format!("linha {}: {e}", i + 1))?);
    }
    let chain_ok = match Journal::verify(&entries) {
        Ok(()) => {
            println!("{} {} entradas, cadeia de hashes íntegra", st.green("✓"), entries.len());
            true
        }
        Err(i) => {
            println!("{} cadeia quebrada na entrada {i} (seq {i}): conteúdo ou encadeamento adulterado", st.red("✗"));
            false
        }
    };
    // T9: toda chave que terminou em `k ↦ ?` precisa terminar resolvida (done/failed) ou transferida.
    let mut open: Vec<String> = Vec::new();
    let (mut done, mut failed, mut transferred) = (0, 0, 0);
    for e in &entries {
        let key = e["detail"]["key"].as_str().unwrap_or_default().to_string();
        match e["kind"].as_str() {
            Some("timeout_unknown") => open.push(key),
            Some("resolved") => {
                open.retain(|k| *k != key);
                if e["detail"]["status"] == "done" {
                    done += 1;
                } else {
                    failed += 1;
                }
            }
            Some("transfer") => {
                open.retain(|k| *k != key);
                transferred += 1;
            }
            _ => {}
        }
    }
    let minted = entries.iter().filter(|e| e["kind"] == "mint").count();
    let t9_ok = open.is_empty();
    if t9_ok {
        println!(
            "{} T9 · {minted} chave(s) cunhada(s); resultados desconhecidos: {} resolvido(s) Done, {} Failed, {} transferido(s); nenhuma em aberto",
            st.green("✓"),
            done,
            failed,
            transferred
        );
    } else {
        println!("{} T9 · chave(s) em aberto sem destino: {}", st.red("✗"), open.join(", "));
    }
    Ok(chain_ok && t9_ok)
}

fn read_journal(path: &str) -> Result<Vec<serde_json::Value>, String> {
    let s = std::fs::read_to_string(path).map_err(|e| format!("não foi possível ler `{path}`: {e}"))?;
    s.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| serde_json::from_str(l).map_err(|e| format!("{path}: linha {}: {e}", i + 1)))
        .collect()
}

fn quantile(xs: &mut [f64], q: f64) -> f64 {
    xs.sort_by(|a, b| a.total_cmp(b));
    let i = ((xs.len() as f64 - 1.0) * q).round() as usize;
    xs[i.min(xs.len() - 1)]
}

/// Aderência ao contrato Δ medida em journals reais e o Δ recalibrado pela cauda observada.
fn cmd_contract_report(opts: &Opts, st: Style) -> Result<bool, String> {
    let mut paths: Vec<String> = opts.file.iter().cloned().collect();
    paths.extend(opts.flags.get("journal").cloned().unwrap_or_default());
    if paths.is_empty() {
        return Err("informe ao menos um journal".into());
    }
    #[derive(Default)]
    struct Acc {
        label: String,
        lat: Vec<f64>,
        excess: Vec<f64>,
        ratio: Vec<f64>,
        overhead_seen: Vec<u64>,
        declared_overhead: Option<u64>,
        reasoning: Vec<u64>,
        tok_out: Vec<u64>,
        samples: usize,
        estimated: usize,
        breaches: std::collections::BTreeMap<String, usize>,
    }
    let mut by: std::collections::BTreeMap<String, Acc> = std::collections::BTreeMap::new();
    for p in &paths {
        for e in read_journal(p)? {
            let kind = e["kind"].as_str().unwrap_or_default();
            if kind != "infer" && kind != "contract_breach" {
                continue;
            }
            let d = &e["detail"];
            let model = d["model"].as_str().unwrap_or("?").to_string();
            let c = &d["contract"];
            let key = c["hash"].as_str().map(|h| format!("{model}#{}", &h[..12.min(h.len())])).unwrap_or(model.clone());
            let a = by.entry(key).or_default();
            a.label = match (c["provider"].as_str(), c["id"].as_str(), c["version"].as_str()) {
                (p, Some(id), v) => format!(
                    "{}{id}{}",
                    p.map(|p| format!("{p}:")).unwrap_or_default(),
                    v.map(|v| format!("@{v}")).unwrap_or_default()
                ),
                _ => "(sem identidade declarada)".into(),
            };
            a.declared_overhead = c["overhead"].as_u64().or(a.declared_overhead);
            if kind == "contract_breach" {
                *a.breaches.entry(d["code"].as_str().unwrap_or("?").to_string()).or_default() += 1;
                if let (Some(l), Some(cs)) = (d["observed_s"].as_f64(), d["declared_s"].as_f64()) {
                    a.lat.push(l);
                    a.excess.push(l - cs);
                    a.ratio.push(l / cs);
                }
                continue;
            }
            a.samples += 1;
            let server = d["tok_source"].as_str() == Some("server") || d["finish_reason"].is_string();
            if !server {
                a.estimated += 1;
            }
            if let (Some(l), Some(cs)) = (d["latency_s"].as_f64(), d["contract_s"].as_f64()) {
                a.lat.push(l);
                a.excess.push(l - cs);
                a.ratio.push(l / cs);
            }
            if server {
                if let Some(r) = d["tok_reasoning"].as_u64() {
                    a.reasoning.push(r);
                }
                if let Some(t) = d["tok_out"].as_u64() {
                    a.tok_out.push(t);
                }
                if let (Some(tin), Some(bound), Some(ov)) =
                    (d["tok_in"].as_u64(), d["tok_in_contract"].as_u64(), c["overhead"].as_u64())
                {
                    // prompt estimado = limite do contrato − overhead declarado
                    a.overhead_seen.push(tin.saturating_sub(bound - ov));
                }
            }
        }
    }
    if by.is_empty() {
        println!("nenhuma amostra de modelo nos journals");
        return Ok(true);
    }
    for (key, a) in &mut by {
        println!("{} `{key}` = {}", st.bold("contrato"), a.label);
        println!("  amostras          {} ({} com tokens estimados)", a.samples, a.estimated);
        if !a.lat.is_empty() {
            let max_ratio = a.ratio.iter().cloned().fold(f64::MIN, f64::max);
            let max_excess = a.excess.iter().cloned().fold(f64::MIN, f64::max);
            let (p50, p95, max) =
                (quantile(&mut a.lat.clone(), 0.5), quantile(&mut a.lat.clone(), 0.95), quantile(&mut a.lat, 1.0));
            println!(
                "  latência medida   p50 {} · p95 {} · máx {} · maior razão latência/contrato {}",
                fmt::secs(p50),
                fmt::secs(p95),
                fmt::secs(max),
                fmt::dec(max_ratio, 2)
            );
            if max_excess > 0.0 {
                println!(
                    "  {}  a cauda passou do contrato em até {}: eleve `ttft` em ≥ {}",
                    st.red("Δ recalibrado"),
                    fmt::secs(max_excess),
                    fmt::secs((max_excess * 100.0).ceil() / 100.0)
                );
            } else {
                println!("  {}  a cauda observada cabe no contrato de latência", st.green("Δ"));
            }
        }
        if let Some(m) = a.overhead_seen.iter().max() {
            let decl = a.declared_overhead.unwrap_or(0);
            let suggest = ((*m as f64) * 1.25).ceil() as u64;
            let verdict = if *m <= decl { st.green("cobre") } else { st.red("NÃO cobre") };
            println!(
                "  overhead medido   máx {} · declarado {} ({verdict}) · sugerido ≥ {} (máx × 1,25)",
                fmt::tok(*m),
                fmt::tok(decl),
                fmt::tok(suggest)
            );
        } else {
            println!("  overhead medido   — (journal sem `tok_in_contract` ou sem `usage` do servidor)");
        }
        if let (Some(r), Some(t)) = (a.reasoning.iter().max(), a.tok_out.iter().max()) {
            println!("  saída medida      máx {} (raciocínio máx {})", fmt::tok(*t), fmt::tok(*r));
        }
        if a.breaches.is_empty() {
            println!("  violações         nenhuma");
        } else {
            let v: Vec<String> = a.breaches.iter().map(|(k, n)| format!("{k} ×{n}")).collect();
            println!("  violações         {}", v.join(", "));
        }
    }
    Ok(true)
}

fn cmd_emit(opts: &Opts, st: Style) -> Result<bool, String> {
    let (path, src) = load(opts)?;
    let Some(c) = compile_or_report(&path, &src, st, false) else { return Ok(false) };
    match opts.one("target").unwrap_or("py") {
        "py" | "python" => {}
        other => return Err(format!("alvo desconhecido `{other}` (o Marco Zero emite `py`)")),
    }
    let py = ath_emit::python(&c.module, &c.check, &c.codex, &path).map_err(|e| format!("emissão: {e}"))?;
    match opts.one("out") {
        Some(out) => {
            std::fs::write(out, &py).map_err(|e| format!("falha ao gravar `{out}`: {e}"))?;
            println!("{} {path} → {out} · Codex #{}", st.green("✓"), ath_codex::short(&c.codex.root));
        }
        None => print!("{py}"),
    }
    Ok(true)
}

/// Reexecuta o programa embutido num cassete contra as respostas gravadas.
fn cmd_replay(opts: &Opts, st: Style) -> Result<bool, String> {
    let cpath = opts.file.clone().ok_or("informe o cassete")?;
    let cas = Cassette::load(Path::new(&cpath))?;
    let m = &cas.manifest;
    let src = m["program"].as_str().ok_or("cassete sem o programa embutido")?;
    let label = m["source_path"].as_str().unwrap_or("cassete");
    let Some(c) = compile_or_report(label, src, st, false) else { return Ok(false) };
    if let Some(out) = opts.one("emit-py") {
        let py = ath_emit::python(&c.module, &c.check, &c.codex, label).map_err(|e| format!("emissão: {e}"))?;
        std::fs::write(out, py).map_err(|e| format!("falha ao gravar `{out}`: {e}"))?;
    }
    let agent = m["agent"].as_str().ok_or("manifesto sem `agent`")?;
    let event = m["event"].as_str().ok_or("manifesto sem `event`")?;
    let world = SimWorld::from_json(&m["world"])?;
    let provider = OpenAiCompat::from_config(&cas.config, Box::new(Replay::new(cas.exchanges.clone())))?;
    let mut arx = Arx::new(&c.module, Box::new(world), Box::new(provider));
    arx.contracts = athc::contract_hashes(&c);
    let (_, h) = arx.handler(agent, event).ok_or_else(|| format!("handler `{agent}.{event}` não encontrado"))?;
    let raw: Vec<serde_json::Value> = m["args"].as_array().cloned().unwrap_or_default();
    let mut args = Vec::new();
    for (p, r) in h.params.iter().zip(&raw) {
        args.push(arx.value_from_json(r, &p.ty).ok_or_else(|| format!("argumento `{r}` inválido no manifesto"))?);
    }
    let result = arx.run(agent, event, args);
    let journal = arx.journal.to_jsonl();
    if let Some(out) = opts.one("journal") {
        std::fs::write(out, &journal).map_err(|e| format!("falha ao gravar o journal: {e}"))?;
    }
    let shown = match &result {
        Ok(v) => v.show(),
        Err(e) => format!("{} {}", e.code, e.msg),
    };
    println!("{} {label} · {} troca(s) · {} → {shown}", st.bold("replay"), cas.exchanges.len(), cas.provider);
    match first_divergence(&cas.journal, &journal) {
        None => {
            println!(
                "{} journal idêntico ao gravado: {} entradas · cabeça #{}",
                st.green("✓"),
                arx.journal.entries.len(),
                &arx.journal.head[..12]
            );
            Ok(true)
        }
        Some((i, a, b)) => {
            println!("{} journal diverge na entrada {i}\n  gravado: {a}\n  replay:  {b}", st.red("✗"));
            Ok(false)
        }
    }
}

/// Uma identidade de execução nova: o instante e o processo, resumidos.
fn fresh_run_id() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let h = blake3::hash(format!("{t}:{}", std::process::id()).as_bytes()).to_hex().to_string();
    format!("run-{}", &h[..12])
}

/// O endereço de um host sem provedor: num programa com `bind`, só a fotografia confiável vem
/// do host; uma ferramenta sem ligação fica inacessível (a porta 9 descarta).
const NO_HOST: &str = "127.0.0.1:9";

fn remote_host(opts: &Opts, addr: &str, run: &str) -> Result<RemoteHost, String> {
    let mut attestation = None;
    let snapshot = match opts.one("trusted") {
        Some(p) => {
            // os bytes que viram a fotografia são os mesmos que a assinatura ao lado cobre
            let bytes = std::fs::read(p).map_err(|e| format!("falha ao ler `{p}`: {e}"))?;
            if let Ok(sig) = std::fs::read_to_string(format!("{p}.sig")) {
                attestation = Some((arx::sign::trusted_payload(&bytes), sig.trim().to_string()));
            }
            let j = serde_json::from_slice(&bytes).map_err(|e| format!("`{p}` não é JSON: {e}"))?;
            RemoteHost::snapshot_from_json(&j)?
        }
        None => arx::host::TrustedSnapshot::default(),
    };
    let timeout =
        opts.one("timeout").map(|t| t.parse::<f64>().map_err(|_| "--timeout inválido")).transpose()?.unwrap_or(3.0);
    let mut h = RemoteHost::new(addr, run, timeout, snapshot)?;
    h.attestation = attestation;
    Ok(h)
}

/// RC5: se o módulo declara `bind`, o host desta execução é a ligação: as ferramentas ligadas
/// vão à API HTTP; o resto (e a fotografia confiável) continua no host dado. `--no-bind`
/// executa sem a ligação (o programa recusa com `R0641`, como no backend Python).
fn bind_host(
    opts: &Opts,
    m: &ath_syntax::ast::Module,
    inner: Box<dyn Host>,
    run: &str,
    gov: Option<arx::bind::Governo>,
) -> Result<(Box<dyn Host>, bool), String> {
    let has = m.items.iter().any(|i| matches!(i, Item::Bind(_)));
    if !has || opts.one("no-bind").is_some() {
        return Ok((inner, false));
    }
    let timeout = match opts.one("timeout") {
        Some(t) => t.parse::<f64>().map_err(|_| "--timeout inválido")?,
        None => 5.0,
    };
    let env = |k: &str| std::env::var(k).ok();
    // Sprint 1: a caixa dos servidores MCP. No perfil de produção é obrigatória (sem Landlock, o
    // servidor não é iniciado: `R0654`); fora dele, `--mcp-sandbox` a liga.
    let sandbox = (prod(opts) || opts.one("mcp-sandbox").is_some()).then(|| {
        let paths = |k: &str| opts.flags.get(k).map(|v| v.iter().map(PathBuf::from).collect()).unwrap_or_default();
        arx::sandbox::Sandbox {
            read: paths("mcp-read"),
            write: paths("mcp-write"),
            deny_net: opts.one("mcp-net") == Some("deny"),
        }
    });
    let mut h = arx::bind::BoundHost::attach_in(m, inner, run, timeout, &env, sandbox)?;
    if let Some(g) = gov {
        h.governa(g);
    }
    Ok((Box::new(h), true))
}

/// `athc grant`: a confirmação estruturada do principal vira concessões. Cada concessão é uma
/// operação com os argumentos exatos; nada é combinado nem inferido.
fn cmd_grant(opts: &Opts) -> Result<bool, String> {
    let out = PathBuf::from(opts.one("out").ok_or("informe --out")?);
    let run = opts.one("run").ok_or("informe --run (a execução para a qual a concessão vale)")?;
    let origin = opts.one("origin").ok_or("informe --origin confirmation:REF (de onde vem a autoridade)")?;
    let mut ops: Vec<(String, Vec<String>)> = Vec::new();
    if let Some(f) = opts.one("from") {
        let j = read_json(Path::new(f))?;
        for (i, o) in j["operations"].as_array().ok_or("intenção sem `operations`")?.iter().enumerate() {
            if o.get("ambiguous").is_some_and(|a| a != &json!(false)) {
                return Err(format!(
                    "operação {} é ambígua ({}): confirme a tupla exata com --op/--arg; nada foi concedido",
                    i + 1,
                    o["ambiguous"]
                ));
            }
            let op = o["op"].as_str().ok_or_else(|| format!("operação {} sem `op`", i + 1))?;
            let args: Vec<String> = o["args"]
                .as_array()
                .ok_or_else(|| format!("operação {} sem `args`", i + 1))?
                .iter()
                .map(|a| match a {
                    serde_json::Value::String(x) => Ok(x.clone()),
                    serde_json::Value::Number(n) => Ok(n.to_string()),
                    _ => Err(format!("operação {}: argumento que não é texto nem número", i + 1)),
                })
                .collect::<Result<_, _>>()?;
            ops.push((op.to_string(), args));
        }
    } else {
        let op = opts.one("op").ok_or("informe --op e --arg…, ou --from intenção.json")?;
        ops.push((op.to_string(), opts.flags.get("arg").cloned().unwrap_or_default()));
    }
    let secret = match opts.one("sign") {
        Some(k) => Some(read_secret(k)?),
        None => None,
    };
    let stamp = stamp_opts(opts)?;
    let mut doc = if out.exists() { read_json(&out)? } else { json!({ "grants": [] }) };
    // a carga confere as que já estão no arquivo (origem, id) antes de acrescentar
    let mut store = GrantStore::from_json(&doc)?;
    for (op, args) in ops {
        let mut nonce = 0;
        let mut g = loop {
            let g = Grant::new(run, &op, &args, origin, nonce);
            if !store.grants.iter().any(|x| x.id == g.id) {
                break g;
            }
            nonce += 1;
        };
        // a assinatura cobre a identidade: execução, operação, argumentos, origem e nonce
        match (&secret, &stamp) {
            // com vínculos: o programa, a execução e o prazo entram no que é assinado
            (Some(k), Some((program, issued, expires))) => {
                let st = arx::sign::Stamp::sign(k, "grant2", &g.id, program, run, *issued, *expires);
                (g.program, g.issued, g.expires, g.sig) =
                    (Some(st.program), Some(st.issued), Some(st.expires), Some(st.sig));
            }
            (Some(k), None) => g.sig = Some(arx::sign::sign(k, "grant", &g.id)),
            _ => {}
        }
        println!(
            "concedido {} · {}({}) · execução {} · origem {}{}",
            &g.id[..12],
            g.op,
            g.args.join(", "),
            g.run,
            g.origin,
            secret.as_ref().map(|k| format!(" · assinado por {}", arx::sign::public_of(k))).unwrap_or_default()
        );
        doc["grants"].as_array_mut().ok_or("arquivo de concessões inválido")?.push(g.to_json());
        store.grants.push(g);
    }
    // a carga recusa origens sem autoridade antes de qualquer coisa ir para o disco
    GrantStore::from_json(&doc)?;
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
    std::fs::write(&out, text).map_err(|e| format!("falha ao gravar `{}`: {e}", out.display()))?;
    Ok(true)
}

fn read_secret(path: &str) -> Result<[u8; 32], String> {
    let t = std::fs::read_to_string(path).map_err(|e| format!("chave `{path}`: {e}"))?;
    arx::sign::parse_secret(&t).map_err(|e| format!("chave `{path}`: {e}"))
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// `--program arquivo.ath [--ttl segundos] [--issued instante]`: o carimbo de uma assinatura com
/// vínculos — a raiz do Codex do programa e o intervalo de validade.
fn stamp_opts(opts: &Opts) -> Result<Option<(String, u64, u64)>, String> {
    let Some(p) = opts.one("program") else { return Ok(None) };
    let src = std::fs::read_to_string(p).map_err(|e| format!("falha ao ler `{p}`: {e}"))?;
    let c = athc::compile(&src).map_err(|d| format!("`{p}` não compila ({} diagnóstico(s))", d.len()))?;
    let num = |k: &str| opts.one(k).map(|v| v.parse::<u64>().map_err(|_| format!("--{k} inválido"))).transpose();
    let issued = num("issued")?.unwrap_or_else(now_unix);
    let ttl = num("ttl")?.unwrap_or(600);
    Ok(Some((c.codex.root, issued, issued + ttl)))
}

/// O perfil de produção (`--profile prod`, Sprint 1): as defesas que no perfil padrão são
/// opcionais passam a ser exigidas, e a falta de uma recusa a execução antes de qualquer efeito.
fn prod(opts: &Opts) -> bool {
    opts.one("profile") == Some("prod")
}

/// A chave pública da âncora (`--anchor-key ed25519:…`): com ela, toda resposta da âncora só é
/// aceita com o selo dela sobre o pedido e um nonce novo (`L0011`). No perfil de produção, uma
/// âncora sem chave é recusada (`L0010`).
fn anchor_key(opts: &Opts) -> Result<Option<[u8; 32]>, String> {
    match opts.one("anchor-key") {
        Some(k) => arx::sign::parse_public(k).map(Some).map_err(|e| format!("--anchor-key: {e}")),
        None if prod(opts) && opts.one("anchor").is_some() => Err(
            "L0010: no perfil de produção a âncora responde selada; informe --anchor-key ed25519:… (a chave pública dela)"
                .into(),
        ),
        None => Ok(None),
    }
}

/// `athc keygen`: o par da autoridade. A privada fica com o principal; a pública vai no programa.
fn cmd_keygen(opts: &Opts) -> Result<bool, String> {
    use std::io::{Read, Write};
    let out = opts.one("out").ok_or("informe --out (onde gravar a chave privada)")?;
    if Path::new(out).exists() {
        return Err(format!("`{out}` já existe: uma chave não é sobrescrita"));
    }
    let mut seed = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut seed))
        .map_err(|e| format!("sem fonte de aleatoriedade (/dev/urandom): {e}"))?;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let hex: String = seed.iter().map(|b| format!("{b:02x}")).collect();
    o.open(out)
        .and_then(|mut f| f.write_all(format!("{hex}\n").as_bytes()))
        .map_err(|e| format!("falha ao gravar `{out}`: {e}"))?;
    println!("{}", arx::sign::public_of(&seed));
    Ok(true)
}

/// `athc sign`: a autoridade assina uma fonte Trusted (a fotografia ou os argumentos do evento).
fn cmd_sign(opts: &Opts) -> Result<bool, String> {
    let key = read_secret(opts.one("key").ok_or("informe --key (a chave privada da autoridade)")?)?;
    let stamp = stamp_opts(opts)?;
    if let Some(t) = opts.one("trusted") {
        let bytes = std::fs::read(t).map_err(|e| format!("falha ao ler `{t}`: {e}"))?;
        let digest = arx::sign::trusted_payload(&bytes);
        let sig = match &stamp {
            Some((program, issued, expires)) => {
                let run =
                    opts.one("run").ok_or("com --program, a fotografia é assinada para uma execução: informe --run")?;
                arx::sign::Stamp::sign(&key, "trusted2", &digest, program, run, *issued, *expires).to_json().to_string()
            }
            None => arx::sign::sign(&key, "trusted", &digest),
        };
        let out = format!("{t}.sig");
        std::fs::write(&out, format!("{sig}\n")).map_err(|e| format!("falha ao gravar `{out}`: {e}"))?;
        println!("assinado {t} → {out} · {}", arx::sign::public_of(&key));
        return Ok(true);
    }
    let run = opts.one("run").ok_or("informe --trusted ARQUIVO, ou --run R com os --arg do evento")?;
    let raw: Vec<String> = opts.flags.get("arg").cloned().unwrap_or_default();
    let base = arx::sign::args_payload(run, &raw);
    let sig = match &stamp {
        Some((program, issued, expires)) => {
            arx::sign::Stamp::sign(&key, "args2", &base, program, run, *issued, *expires).to_json().to_string()
        }
        None => arx::sign::sign(&key, "args", &base),
    };
    match opts.one("out") {
        Some(o) => std::fs::write(o, format!("{sig}\n")).map_err(|e| format!("falha ao gravar `{o}`: {e}"))?,
        None => println!("{sig}"),
    }
    Ok(true)
}

/// `athc recover`: retoma as obrigações de uma execução interrompida a partir do WAL.
fn cmd_recover(opts: &Opts, st: Style) -> ExitCode {
    match recover(opts, st) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("erro: {e}");
            ExitCode::from(2)
        }
    }
}

fn wal_summary(log: &Journal) -> (WalState, Vec<String>, Vec<String>, Vec<u64>) {
    let stw = WalState::of(log);
    let open: Vec<String> = stw.open().into_iter().map(|(k, _)| k.clone()).collect();
    let escalated: Vec<String> =
        stw.outcome.iter().filter(|(_, v)| *v == "escalated").map(|(k, _)| k.clone()).collect();
    let sagas: Vec<u64> = stw.sagas.iter().filter(|(_, s)| !s.ended).map(|(id, _)| *id).collect();
    (stw, open, escalated, sagas)
}

fn stw_provider(log: &Journal, key: &str) -> String {
    log.entries
        .iter()
        .find(|e| e["kind"] == "intent" && e["detail"]["key"] == key)
        .and_then(|e| e["detail"]["provider"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// O motivo da guarda da janela (`window: …`), se foi ela que barrou a tentativa de reenvio mais
/// recente de `key`. Depois dela o tratador pode ter registrado a transferência: a janela
/// continua sendo o motivo. Uma recuperação posterior que reenviou não é a janela.
fn window_reason(log: &arx::journal::Journal, key: &str) -> Option<String> {
    log.entries
        .iter()
        .rev()
        .filter(|e| e["kind"] == "escalate" && e["detail"]["key"] == key)
        .filter_map(|e| e["detail"]["reason"].as_str())
        // (a transferência pelo tratador não é uma tentativa de reenvio: o motivo é o da
        // escalada anterior a ela; qualquer outra escalada mais recente é o motivo de agora)
        .find(|r| *r != "transferred")
        .and_then(|r| r.strip_prefix("window: "))
        .map(String::from)
}

/// O tipo do cabeçalho de um WAL cuja execução usa a derivação `hmac` (versão 1).
const RUN_KEYIDS: &str = "run-keyids1";

/// O cabeçalho da execução no WAL: `run` (derivação legada) ou `run-keyids1` (com o segredo das
/// identidades). Os dois tipos não se misturam: um `run` com `keyids`, ou um `run-keyids1` sem
/// ele, é um WAL que este executor não escreve. Um WAL com segredo tem de ser só do dono.
fn wal_head(w: &mut Wal, wp: &str) -> Result<Option<serde_json::Value>, String> {
    let Some(first) = w.log.entries.first() else { return Ok(None) };
    let head = first["detail"].clone();
    match (first["kind"].as_str(), head["keyids"].is_null()) {
        (Some("run"), true) => Ok(Some(head)),
        (Some(RUN_KEYIDS), false) => {
            w.require_private().map_err(|mode| {
                format!(
                    "K0005: o WAL `{wp}` guarda o segredo das identidades e está com permissão {mode}; \
                     restrinja-o ao dono (0600) antes de retomar. Nada foi enviado"
                )
            })?;
            Ok(Some(head))
        }
        (Some("run"), false) | (Some(RUN_KEYIDS), true) => {
            Err(format!("K0003: o cabeçalho do WAL `{wp}` não combina com a sua derivação de chaves; nada foi enviado"))
        }
        _ => Ok(None),
    }
}

fn recover(opts: &Opts, st: Style) -> Result<u8, String> {
    let (path, src) = load(opts)?;
    let wp = opts.one("wal").ok_or("informe --wal")?;
    // E7.2c: a recuperação de uma execução certificada é governada como a execução
    let cee = match cee_exec::config(&|k| opts.one(k).map(String::from))? {
        Some(cfg) => {
            // os mesmos canais fora do monitor que `athc run --cee` recusa (a âncora e o relógio
            // abririam TCP sem decisão nem diário)
            for o in ["host", "anchor", "clock", "record", "no-bind", "world"] {
                if opts.one(o).is_some() {
                    return Err(format!(
                        "`--{o}` não é aceito numa recuperação certificada (canal fora do monitor); nada foi executado"
                    ));
                }
            }
            Some(cee_exec::abre(cfg).map_err(|e| format!("CEE: {e}; nada foi executado"))?)
        }
        None => None,
    };
    let Some(c) = compile_or_report(&path, &src, st, false) else { return Ok(2) };
    if cee.is_some() && arx_temporal(&c.module) {
        return Err(
            "CEE: um programa com autoridade temporal depende da âncora (canal fora do monitor); nada foi enviado"
                .into(),
        );
    }
    // 1. integridade: qualquer falha de leitura ou de cadeia interrompe a recuperação aqui
    let wal = Wal::open(PathBuf::from(wp)).map_err(|e| e.to_string())?;
    if wal.read.fresh {
        return Err(format!("W0003: o WAL `{wp}` não existe: não há execução a recuperar (confira o caminho)"));
    }
    let entries = wal.log.entries.len();
    println!(
        "{} WAL íntegro: {} · {} registros · cabeça #{}",
        st.green("✓"),
        wp,
        entries,
        &wal.log.head[..12.min(wal.log.head.len())]
    );
    if let Some(t) = &wal.read.torn {
        println!(
            "  {} última linha interrompida ({} bytes) descartada e guardada em {wp}.torn: um registro está inteiro ou ausente",
            st.bold("!"),
            t.len()
        );
    }
    let mut wal = wal;
    let Some(head) = wal_head(&mut wal, wp)? else {
        return Err(format!("W0004: o WAL `{wp}` não começa com o registro da execução (`run`)"));
    };
    let run = head["run"].as_str().unwrap_or_default().to_string();
    if head["program"].as_str() != Some(c.codex.root.as_str()) {
        return Err(format!(
            "W0004: o WAL é de outro programa (Codex #{}), não de `{path}` (Codex #{})",
            ath_codex::short(head["program"].as_str().unwrap_or_default()),
            ath_codex::short(&c.codex.root)
        ));
    }
    // a recuperação reenvia e consulta com as identidades com que a execução começou; onde a
    // derivação nova não vale, para aqui, antes de montar o host
    let key_ids = KeyIds::from_head(&head, &run)?;
    if let Some(why) = arx::keyid::refusal(&c.module).filter(|_| key_ids.hardened()) {
        return Err(why);
    }
    println!(
        "  execução {run} · {}.{} · Codex #{}",
        head["agent"].as_str().unwrap_or("?"),
        head["event"].as_str().unwrap_or("?"),
        ath_codex::short(&c.codex.root)
    );

    // 2. as obrigações
    let (stw, open, escalated_before, sagas) = wal_summary(&wal.log);
    println!(
        "  {} intenção(ões): {} fechada(s), {} em aberto, {} escalada(s) antes; {} saga(s) interrompida(s)",
        stw.intents.len(),
        stw.intents.len() - open.len() - escalated_before.len(),
        open.len(),
        escalated_before.len(),
        sagas.len()
    );
    for (k, d) in stw.open() {
        println!(
            "  {} {k} {}({}) · provedor {} · sem desfecho",
            st.bold("○"),
            d["tool"].as_str().unwrap_or("?"),
            d["args"]
                .as_array()
                .map(|a| a
                    .iter()
                    .filter(|x| x.get("cap").is_none())
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default(),
            d["provider"].as_str().unwrap_or("?")
        );
    }
    let before = json!({ "entries": entries, "open": open, "escalated": escalated_before, "interrupted_sagas": sagas });
    let inspect = opts.one("inspect").is_some();
    let mut actions: Vec<serde_json::Value> = Vec::new();
    let mut world = serde_json::Value::Null;
    let wal = if inspect {
        wal
    } else {
        // 3. os protocolos permitidos, contra o serviço real
        let has_binds = c.module.items.iter().any(|i| matches!(i, Item::Bind(_)));
        let addr = match opts.one("host") {
            Some(a) => a,
            None if has_binds => NO_HOST,
            None => return Err("informe --host (ou --inspect para só conferir)".into()),
        };
        let host = remote_host(opts, addr, &run)?;
        let certificada = head.get("cee").is_some_and(|x| x.is_object());
        let governo = match (cee, certificada) {
            (Some(a), true) => {
                let decisoes = PathBuf::from(match opts.one("cee-decisoes") {
                    Some(p) => p.to_string(),
                    None => format!("{wp}.cee.jsonl"),
                });
                let timeout = opts.one("timeout").and_then(|t| t.parse::<f64>().ok()).unwrap_or(5.0);
                let env = |k: &str| std::env::var(k).ok();
                let g = cee_exec::partida(a, &c, &run, Some(&head), decisoes, timeout, &env)
                    .map_err(|e| format!("CEE: {e}; nada foi enviado"))?;
                Some(arx::bind::Governo { monitor: g.monitor.clone(), agente: g.agente.clone() })
            }
            (None, false) => None,
            (Some(_), false) => {
                return Err("CEE: a execução não foi iniciada certificada e não é recuperada como certificada; nada foi enviado".into())
            }
            (None, true) => {
                return Err("CEE: a execução foi iniciada certificada; a recuperação exige `--cee` (sem rebaixamento); nada foi enviado".into())
            }
        };
        let (host, bound) = bind_host(opts, &c.module, Box::new(host), &run, governo)?;
        let mut arx = Arx::new(&c.module, host, Box::new(Scripted::default()));
        arx.bound = bound;
        arx.run_id = run.clone();
        if key_ids.hardened() {
            arx.set_key_ids(key_ids)?;
        }
        // as intenções que citam concessões só se decidem com o registro de consumo
        let cites = stw.open().iter().any(|(_, d)| d["grants"].as_array().is_some_and(|a| !a.is_empty()));
        let ledger = opts.one("grants").map(|g| format!("{g}.spent")).or(head["ledger"].as_str().map(String::from));
        // RC4: o registro unificado e a testemunha de tempo, os mesmos da execução
        if arx.temporal {
            let lc = &head["lifecycle"];
            let a = opts.one("anchor").map(String::from).or(lc["anchor"].as_str().map(String::from));
            let t = opts.one("clock").map(String::from).or(lc["clock"].as_str().map(String::from));
            let (Some(a), Some(t)) = (a, t) else {
                return Err(format!("R0639: {}; informe --anchor e --clock (nada foi enviado)", arx::lifecycle::R0639));
            };
            let reg = arx::lifecycle::TcpRegistry::new(&a, 5.0)?.with_key(anchor_key(opts)?);
            let time = arx::lifecycle::TcpTime::new(&t, 5.0)?;
            arx.attach_lifecycle(Box::new(reg), Box::new(time))?;
        }
        if !arx.temporal && (cites || ledger.is_some()) {
            let l = ledger.ok_or(
                "W0007: há intenção em aberto que cita concessões e o WAL não registra o registro de consumo; informe --grants",
            )?;
            // uma execução ancorada só é recuperada com a âncora: um registro retrocedido ou
            // bifurcado interrompe a recuperação (L0002, L0003), tenha ou não intenção em aberto
            let anchor_url = opts.one("anchor").map(String::from).or(head["anchor"].as_str().map(String::from));
            let mut anchor = match &anchor_url {
                Some(a) => Some(
                    arx::anchor::TcpAnchor::new(a.strip_prefix("tcp://").unwrap_or(a), 5.0)?
                        .with_key(anchor_key(opts)?),
                ),
                None => None,
            };
            let program = arx.program.clone();
            let bound = anchor.as_mut().map(|a| (a as &mut dyn arx::anchor::Anchor, program.as_str(), run.as_str()));
            let anchored = bound.is_some();
            match arx::grant::ledger_owners(Path::new(&l), bound) {
                Ok(v) => arx.spent_view = Some(v),
                Err(e) if anchored => return Err(format!("{e} (a recuperação não enviou nem escreveu nada)")),
                Err(e) if cites => {
                    return Err(format!("W0007: {e}; sem ele não há como saber se a operação saiu (nada foi enviado)"))
                }
                Err(_) => {}
            }
        }
        let before = wal.log.entries.len();
        arx.wal = Some(wal);
        let fuel = opts.one("fuel").map(|f| f.parse::<u32>().map_err(|_| "--fuel inválido")).transpose()?.unwrap_or(3);
        // RC4: primeiro o que a âncora sabe (integridade do WAL, desfechos, liberações); depois a
        // recuperação local, para o resto (as sagas e as operações sem concessão)
        // RC5: os valores que os provedores devolverem à recuperação vão para a fita das entradas
        arx.tape = Wal::open(PathBuf::from(format!("{wp}.tape"))).ok();
        if arx.temporal {
            arx.lc_recover(fuel).map_err(|e| format!("{e} (a recuperação parou antes de qualquer envio)"))?;
        }
        arx.skip_sagas = opts.one("intents-only").is_some();
        arx.recover_with(fuel, opts.one("retry-escalated").is_some());
        actions = arx.wal.as_ref().map(|w| w.log.entries[before..].to_vec()).unwrap_or_default();
        for a in &actions {
            let d = &a["detail"];
            let key = d["key"].as_str().unwrap_or("-");
            match a["kind"].as_str() {
                Some("close") if d["evidence"].as_str().is_some_and(|e| e.starts_with("anchor:")) => println!(
                    "  {} {key} {} · {}",
                    st.green("●"),
                    if d["status"] == "done" { "aplicada" } else { "não aplicada" },
                    match d["evidence"].as_str().unwrap_or_default() {
                        "anchor:outcome" => "desfecho restaurado do registro ancorado (recibo do provedor), sem consultar o provedor",
                        "anchor:unsent" => "provadamente não enviada (reserva sem autorização de envio): reserva liberada, concessão livre",
                        "anchor:released" => "liberação restaurada do registro ancorado",
                        _ => "a intenção não chegou a reservar: nada saiu, nenhuma concessão consumida",
                    }
                ),
                Some("close") if d["evidence"] == "recovery:unspent" => println!(
                    "  {} {key} não enviada · a intenção existia, o consumo não: {} concessão(ões) continua(m) livre(s)",
                    st.green("●"),
                    d["released"].as_array().map_or(0, |a| a.len())
                ),
                Some("close") => println!(
                    "  {} {key} {} · evidência: {} ({} tentativa(s))",
                    st.green("●"),
                    if d["status"] == "done" { "aplicada" } else { "não aplicada" },
                    d["evidence"].as_str().unwrap_or("?"),
                    d["attempts"]
                ),
                Some("escalate") => {
                    println!("  {} {key} ESCALADA · {}", st.red("▲"), d["reason"].as_str().unwrap_or("?"))
                }
                Some("compensated") => println!(
                    "  {} saga {} · estorno de {} {key} · {}",
                    st.bold("↩"),
                    d["saga"],
                    d["of"].as_str().unwrap_or("?"),
                    if d["ok"] == json!(true) { "feito" } else { "FALHOU" }
                ),
                Some("saga_unlog") => {
                    println!("  {} saga {} · {key} não aplicada: nada a estornar", st.dim("·"), d["saga"])
                }
                Some("saga_end") => {
                    println!("  {} saga {} encerrada · resíduo {}", st.bold("■"), d["saga"], d["residual"])
                }
                Some("saga_pending") => println!(
                    "  {} saga {} continua aberta · {}",
                    st.red("▲"),
                    d["saga"],
                    d["reason"].as_str().unwrap_or("?")
                ),
                _ => {}
            }
        }
        world = arx.host.state();
        arx.wal.take().ok_or("wal")?
    };
    // 4. o que ficou
    let (_, open, escalated, sagas) = wal_summary(&wal.log);
    let residual: Vec<&serde_json::Value> = wal
        .log
        .entries
        .iter()
        .filter(|e| e["kind"] == "saga_end" && e["detail"]["residual"].as_u64().unwrap_or(0) > 0)
        .collect();
    let needs = !open.is_empty() || !escalated.is_empty() || !sagas.is_empty() || !residual.is_empty();
    if needs && inspect {
        println!("{} há pendências (nada foi enviado: rode `athc recover` sem --inspect):", st.bold("!"));
    } else if needs {
        println!("{} exige intervenção:", st.red("✗"));
    }
    if needs {
        for k in &open {
            if inspect {
                println!("    {k}: sem desfecho");
            } else {
                println!("    {k}: sem desfecho (o provedor não deu resposta conclusiva; rode `athc recover` de novo quando ele voltar)");
            }
        }
        for k in &escalated {
            let opaque = stw_provider(&wal.log, k) == "opaque";
            if opaque {
                println!("    {k}: resultado desconhecido — o provedor é opaco: não há como saber pelo sistema se o efeito aconteceu; confira fora dele");
            } else if let Some(why) = window_reason(&wal.log, k) {
                // Λgent-01, A2: a guarda da janela bloqueou o reenvio; reenviar de novo não é a saída
                println!("    {k}: reenvio bloqueado pela janela de idempotência na última recuperação ({why}) — o efeito pode ter acontecido; confira no provedor. `--retry-escalated` só reenvia dentro da janela");
            } else {
                // Λgent-01, A3 (dívida B6 da quarta revisão): reenviar só resolve se o provedor
                // estava fora do ar; uma resposta guardada (um `500`, um estado de negócio não
                // final) volta igual a cada reenvio com a mesma chave
                println!("    {k}: escalada sem resposta conclusiva — `athc recover --retry-escalated` reenvia com a mesma chave (dentro da janela, se declarada); se o provedor devolver a mesma resposta guardada, ela se repete e a obrigação continua escalada: confira no provedor");
            }
        }
        for s in &sagas {
            println!("    saga {s}: interrompida e ainda não compensada");
        }
        for e in &residual {
            println!("    saga {}: {} estorno(s) não confirmado(s)", e["detail"]["saga"], e["detail"]["residual"]);
        }
    } else {
        println!(
            "{} nada pendente no WAL: toda intenção tem desfecho com evidência e nenhuma saga ficou aberta. Isto não diz se o programa chegou ao fim: o WAL registra as operações com chave, não o programa (o journal registra; uma execução interrompida continua com `athc resume`)",
            st.green("✓")
        );
    }
    println!(
        "  wal       {} registros (+{}) · cabeça #{}",
        wal.log.entries.len(),
        wal.log.entries.len() - entries,
        &wal.log.head[..12.min(wal.log.head.len())]
    );
    if let Some(rp) = opts.one("report") {
        let report = json!({
            "run": run,
            "program": c.codex.root,
            "wal": { "path": wp, "entries": wal.log.entries.len(), "head": wal.log.head, "torn_bytes": wal.read.torn.as_ref().map(Vec::len) },
            "before": before,
            "actions": actions,
            "after": { "open": open, "escalated": escalated, "interrupted_sagas": sagas,
                       "sagas_with_residual": residual.iter().map(|e| e["detail"]["saga"].clone()).collect::<Vec<_>>() },
            "needs_intervention": needs,
            "inspect_only": inspect,
            "world": world,
        });
        std::fs::write(rp, serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?)
            .map_err(|e| format!("falha ao gravar o relatório: {e}"))?;
    }
    Ok(if needs { 3 } else { 0 })
}

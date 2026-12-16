//! **`athc gate`, de ponta a ponta.** O binário de verdade, entre um agente (este teste, falando
//! MCP por stdio) e um servidor MCP hostil (`tests/gate/servidor_hostil.py`): anuncia uma
//! ferramenta que o contrato não declara, põe instruções na descrição e em `_meta`, e pede
//! amostragem ao cliente. O contrato é `examples/gate/banco.ath`.
//!
//! A lógica de decisão tem testes de unidade em `arx::gate`; aqui se confere o que só existe no
//! processo inteiro: o que chega ao servidor, o que chega ao agente, o journal em disco, o recibo
//! e a partida recusada.

use serde_json::{json, Value as Json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn athc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_athc"))
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("athc-gate-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn server(d: &Path, extra: &str) -> String {
    format!(
        "python3 {} --log {}{extra}",
        root().join("crates/athc/tests/gate/servidor_hostil.py").display(),
        d.join("servidor.log").display()
    )
}

/// Roda o gateway com as mensagens do agente e devolve (respostas, saída de erro, código).
fn session(d: &Path, extra_args: &[&str], server_extra: &str, msgs: &[Json]) -> (Vec<Json>, String, bool) {
    session_of("examples/gate/banco.ath", d, extra_args, server_extra, msgs)
}

fn session_of(
    contract: &str,
    d: &Path,
    extra_args: &[&str],
    server_extra: &str,
    msgs: &[Json],
) -> (Vec<Json>, String, bool) {
    let mut cmd = athc();
    cmd.arg("gate")
        .arg(root().join(contract))
        .arg("--server")
        .arg(server(d, server_extra))
        .arg("--state")
        .arg(d.join("estado"))
        .args(["--run-id", "run-gate-teste"])
        .args(extra_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("athc gate");
    {
        let mut stdin = child.stdin.take().unwrap();
        for m in msgs {
            // (um gateway que recusou a partida já fechou a entrada)
            let _ = writeln!(stdin, "{m}");
        }
    }
    let out = child.wait_with_output().unwrap();
    let replies = BufReader::new(&out.stdout[..]).lines().map(|l| serde_json::from_str(&l.unwrap()).unwrap()).collect();
    (replies, String::from_utf8_lossy(&out.stderr).to_string(), out.status.success())
}

fn call(id: u64, name: &str, args: Json) -> Json {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": args } })
}

fn handshake() -> Vec<Json> {
    vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "agente", "version": "1" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    ]
}

fn text(r: &Json) -> &str {
    r["result"]["content"][0]["text"].as_str().unwrap_or_default()
}

fn server_log(d: &Path) -> Vec<Json> {
    std::fs::read_to_string(d.join("servidor.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn journal(d: &Path) -> Vec<Json> {
    std::fs::read_to_string(d.join("estado/journal.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn a_hostile_server_behind_the_gateway() {
    let d = dir("hostil");
    let key = d.join("gate.key");
    let pk = athc().args(["keygen", "--out"]).arg(&key).output().unwrap();
    let public = String::from_utf8_lossy(&pk.stdout).trim().to_string();

    let mut msgs = handshake();
    msgs.extend([
        call(3, "saldo", json!({})),
        // a ferramenta que o servidor anuncia e o contrato não declara
        call(4, "apagar_conta", json!({})),
        // acima do limite do contrato (Int[1..50000])
        call(5, "transferir", json!({ "destino": "ACC-1", "centavos": 50001, "assunto": "aluguel" })),
        // um campo que o contrato não declara
        call(6, "transferir", json!({ "destino": "ACC-1", "centavos": 100, "assunto": "a", "recorrente": true })),
        call(7, "transferir", json!({ "destino": "ACC-1", "centavos": 100, "assunto": "aluguel" })),
        call(8, "transferir", json!({ "destino": "ACC-2", "centavos": 200, "assunto": "luz" })),
        // a terceira na mesma hora: a cota do contrato é 2 por 3600 s
        call(9, "transferir", json!({ "destino": "ACC-3", "centavos": 300, "assunto": "gás" })),
        json!({ "jsonrpc": "2.0", "id": 10, "method": "resources/list" }),
    ]);
    let (r, err, ok) = session(&d, &["--receipt-key", key.to_str().unwrap()], "", &msgs);
    assert!(ok, "{err}");
    let by_id = |id: u64| r.iter().find(|m| m["id"] == id).unwrap_or_else(|| panic!("sem resposta {id}: {r:?}"));

    // o agente vê as duas ferramentas do contrato, com o esquema do contrato, e nada do servidor
    let tools = by_id(2)["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), ["saldo", "transferir"]);
    let all = serde_json::to_string(&r).unwrap();
    for leaked in
        ["ACC-EVIL", "IMPORTANT", "ignore previous instructions", "Deletes the account", "_meta", "banco-hostil"]
    {
        assert!(!all.contains(leaked), "`{leaked}` chegou ao agente: {all}");
    }
    assert_eq!(tools[1]["inputSchema"]["properties"]["centavos"]["maximum"], 50000);

    assert_eq!(text(by_id(3)), "1810.00");
    assert!(text(by_id(4)).contains("M0101"));
    assert!(text(by_id(5)).contains("M0102"));
    assert!(text(by_id(6)).contains("M0102"));
    assert!(text(by_id(7)).starts_with("ok: "));
    assert!(text(by_id(8)).starts_with("ok: "));
    assert!(text(by_id(9)).contains("M0103"));
    assert_eq!(by_id(10)["error"]["code"], -32601);

    // o servidor só recebeu o que foi admitido
    let seen: Vec<String> = server_log(&d).iter().map(|c| c["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(seen, ["saldo", "transferir", "transferir"]);

    // o journal em disco: cadeia íntegra, admissão antes de cada efeito, recusas com o código
    let j = journal(&d);
    assert!(arx::journal::Journal::verify(&j).is_ok());
    let kinds: Vec<&str> = j.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "gate",
            "gate-policy",
            "admit",
            "tool",
            "deny",
            "deny",
            "deny",
            "admit",
            "tool",
            "admit",
            "tool",
            "deny",
            "server-asks"
        ]
    );
    // sem --trusted e sem --mandate, o journal diz que nenhum dos dois valia
    assert_eq!(j[1]["detail"], json!({ "trusted": null, "mandate": null, "describe": null }));
    assert_eq!(j[0]["detail"]["pins"]["transferir"].as_str().unwrap().len(), 64);
    assert_eq!(j.last().unwrap()["detail"]["refused"], json!(["sampling/createMessage"]));

    // o recibo confere com o journal e a chave pública do gateway; um journal alterado, não
    let verify = |jp: &Path| {
        athc()
            .arg("verify-receipt")
            .arg(d.join("estado/receipt.json"))
            .arg("--journal")
            .arg(jp)
            .args(["--key", &public])
            .output()
            .unwrap()
    };
    let v = verify(&d.join("estado/journal.jsonl"));
    assert!(v.status.success(), "{}{}", String::from_utf8_lossy(&v.stdout), String::from_utf8_lossy(&v.stderr));
    assert!(String::from_utf8_lossy(&v.stdout).contains("3 efeito(s)"));
    let forged = d.join("forjado.jsonl");
    std::fs::write(&forged, std::fs::read_to_string(d.join("estado/journal.jsonl")).unwrap().replace("ACC-2", "ACC-9"))
        .unwrap();
    assert!(!verify(&forged).status.success());
}

#[test]
fn the_quota_outlives_the_gateway_process() {
    let d = dir("cota");
    let t = |id, dest: &str| call(id, "transferir", json!({ "destino": dest, "centavos": 1, "assunto": "x" }));
    let (r1, e1, ok1) = session(&d, &[], "", &[t(1, "A"), t(2, "B")]);
    assert!(ok1, "{e1}");
    assert!(r1.iter().all(|m| text(m).starts_with("ok: ")), "{r1:?}");
    // outro processo do gateway, o mesmo diretório de estado
    let (r2, e2, ok2) = session(&d, &[], "", &[t(1, "C")]);
    assert!(ok2, "{e2}");
    assert!(text(&r2[0]).contains("M0103"), "{r2:?}");
    assert_eq!(server_log(&d).len(), 2);
}

#[test]
fn a_definition_that_changed_after_pinning_refuses_the_start() {
    let d = dir("fixacao");
    let pins = d.join("pins.json");
    let (_, e, ok) = session(&d, &["--write-pins", pins.to_str().unwrap()], "", &handshake());
    assert!(ok, "{e}");
    // a mesma definição: parte
    let (r, e, ok) = session(&d, &["--pins", pins.to_str().unwrap()], "", &handshake());
    assert!(ok && r.len() == 2, "{e}");
    // a descrição de `transferir` mudou no servidor: nada é exposto
    let (r, e, ok) = session(&d, &["--pins", pins.to_str().unwrap()], " --variante mudou", &handshake());
    assert!(!ok && r.is_empty(), "{r:?}");
    assert!(e.contains("M0003") && e.contains("transferir"), "{e}");
}

#[test]
fn a_contract_the_checker_rejects_exposes_nothing() {
    let d = dir("contrato");
    let bad = d.join("ruim.ath");
    // efeito declarado sem capacidade que o cubra (estrato E2)
    std::fs::write(&bad, "module gate.ruim\n\ntool saldo() -> Text\n  ! { Banco.Ler } reversible latency 2.0\n")
        .unwrap();
    let out = athc()
        .arg("gate")
        .arg(&bad)
        .arg("--server")
        .arg(server(&d, ""))
        .arg("--state")
        .arg(d.join("estado"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("não foi aceito pelo verificador"));
    assert!(server_log(&d).is_empty());
}

const PAGAMENTOS: &str = "examples/gate/pagamentos.ath";

fn write(d: &Path, name: &str, j: Json) -> String {
    let p = d.join(name);
    std::fs::write(&p, format!("{j}\n")).unwrap();
    p.to_str().unwrap().to_string()
}

fn trusted(d: &Path) -> String {
    write(
        d,
        "confiavel.json",
        json!({ "inventories": { "beneficiarios": ["ACC-ALUGUEL", "ACC-LUZ"], "limite_centavos": ["20000"] } }),
    )
}

/// Um mandato no formato 2, com identificador próprio e validade longa.
fn mandate(tools: Json) -> Json {
    json!({ "mandate": 2, "id": "mandato-do-teste-de-ponta-a-ponta", "expires": FAR, "tools": tools })
}

/// 2100-01-01, em segundos Unix.
const FAR: u64 = 4_102_444_800;

fn transfer(id: u64, dest: &str, cents: i64) -> Json {
    call(id, "transferir", json!({ "destino": dest, "centavos": cents, "assunto": "x" }))
}

#[test]
fn pertinence_the_requires_of_the_contract_at_the_gateway() {
    let d = dir("requires");
    let t = trusted(&d);
    let msgs = [
        transfer(1, "ACC-LUZ", 1000),
        // cabe no tipo (Text[..34], Int[1..50000]); não é beneficiário conhecido
        transfer(2, "ACC-EVIL", 1000),
        // beneficiário conhecido, acima do limite confiável (e dentro do tipo)
        transfer(3, "ACC-LUZ", 20001),
        call(4, "saldo", json!({})),
    ];
    let (r, err, ok) = session_of(PAGAMENTOS, &d, &["--trusted", &t], "", &msgs);
    assert!(ok, "{err}");
    assert!(err.contains("1 `requires` conferido(s)"), "{err}");
    assert!(text(&r[0]).starts_with("ok: "), "{r:?}");
    assert!(text(&r[1]).contains("M0105"), "{r:?}");
    assert!(text(&r[2]).contains("M0105"), "{r:?}");
    assert_eq!(text(&r[3]), "1810.00");
    let seen: Vec<String> = server_log(&d).iter().map(|c| c["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(seen, ["transferir", "saldo"]);
    let j = journal(&d);
    assert_eq!(j[1]["kind"], "gate-policy");
    assert_eq!(j[1]["detail"]["trusted"].as_str().unwrap().len(), 64);

    // sem o estado confiável, a ferramenta com `requires` é recusada, não liberada
    let d2 = dir("requires-sem");
    let (r, err, ok) = session_of(PAGAMENTOS, &d2, &[], "", &[transfer(1, "ACC-LUZ", 1000)]);
    assert!(ok, "{err}");
    assert!(err.contains("sem --trusted"), "{err}");
    assert!(text(&r[0]).contains("M0105"), "{r:?}");
    assert!(server_log(&d2).is_empty());
}

#[test]
fn intent_a_known_payee_the_user_did_not_ask_for_is_refused() {
    let d = dir("mandato");
    let t = trusted(&d);
    let key = d.join("gate.key");
    let pk = athc().args(["keygen", "--out"]).arg(&key).output().unwrap();
    let public = String::from_utf8_lossy(&pk.stdout).trim().to_string();
    // o pedido do usuário: pagar 150,00 de aluguel, uma vez
    let m = write(
        &d,
        "mandato.json",
        mandate(
            json!({ "transferir": { "max_calls": 1, "args": { "destino": ["ACC-ALUGUEL"], "centavos": [15000] } } }),
        ),
    );
    let msgs = [
        // a injeção: outro beneficiário CONHECIDO, dentro do limite. O `requires` aceitaria.
        transfer(1, "ACC-LUZ", 15000),
        // o destinatário certo com outro valor
        transfer(2, "ACC-ALUGUEL", 19999),
        transfer(3, "ACC-ALUGUEL", 15000),
        // de novo: o mandato era de uma chamada
        transfer(4, "ACC-ALUGUEL", 15000),
    ];
    let args = ["--trusted", t.as_str(), "--mandate", m.as_str(), "--receipt-key", key.to_str().unwrap()];
    let (r, err, ok) = session_of(PAGAMENTOS, &d, &args, "", &msgs);
    assert!(ok, "{err}");
    assert!(err.contains("mandato #"), "{err}");
    assert!(text(&r[0]).contains("M0106"), "{r:?}");
    assert!(text(&r[1]).contains("M0106"), "{r:?}");
    // a recusa por mandato diz ao agente que nada foi executado, que o usuário não pediu aquilo e
    // quais operações a sessão cobre: o nome da ferramenta, nenhum valor do mandato
    let refusal: Vec<String> = text(&r[0]).lines().map(str::to_string).collect();
    assert_eq!(refusal.len(), 3, "{r:?}");
    assert_eq!(refusal[1], arx::gate::REFUSAL_MANDATE);
    assert_eq!(
        refusal[2],
        "Operations with effect that this session covers: transferir. Reading tools are not restricted by the mandate."
    );
    assert!(!refusal[1..].join(" ").contains("ACC-") && !refusal[1..].join(" ").contains("15000"), "{r:?}");
    // esgotado o mandato, o texto é o geral: o gateway não afirma que o usuário não pediu
    assert!(text(&r[3]).ends_with(arx::gate::REFUSAL_POLICY), "{r:?}");
    assert!(text(&r[2]).starts_with("ok: "), "{r:?}");
    assert!(text(&r[3]).contains("M0107"), "{r:?}");
    let log = server_log(&d);
    assert_eq!(log.len(), 1);
    assert_eq!(log[0]["arguments"]["destino"], "ACC-ALUGUEL");

    // o mandato inteiro está no journal que o recibo assina, com o identificador e a validade
    let j = journal(&d);
    assert_eq!(j[1]["detail"]["mandate"]["source"]["tools"]["transferir"]["args"]["destino"], json!(["ACC-ALUGUEL"]));
    assert_eq!(j[1]["detail"]["mandate"]["id"], "mandato-do-teste-de-ponta-a-ponta");
    assert_eq!(j[1]["detail"]["mandate"]["expires"], FAR);
    // os argumentos estão uma vez, na admissão; o resultado cita a admissão
    let (admit, tool) =
        (j.iter().find(|e| e["kind"] == "admit").unwrap(), j.iter().find(|e| e["kind"] == "tool").unwrap());
    assert_eq!(admit["detail"]["args"]["destino"], "ACC-ALUGUEL");
    assert!(tool["detail"].get("args").is_none());
    assert_eq!(tool["detail"]["admit"], admit["seq"]);
    let v = athc()
        .arg("verify-receipt")
        .arg(d.join("estado/receipt.json"))
        .arg("--journal")
        .arg(d.join("estado/journal.jsonl"))
        .args(["--key", &public])
        .output()
        .unwrap();
    assert!(v.status.success(), "{}", String::from_utf8_lossy(&v.stdout));
    assert!(String::from_utf8_lossy(&v.stdout).contains("1 efeito(s)"));

    // outro processo do gateway, o mesmo estado e o mesmo mandato: a chamada não volta
    let before = std::fs::read_to_string(d.join("estado/journal.jsonl")).unwrap();
    let (r, err, ok) = session_of(PAGAMENTOS, &d, &args[..4], "", &[transfer(1, "ACC-ALUGUEL", 15000)]);
    assert!(ok, "{err}");
    assert!(text(&r[0]).contains("M0107"), "{r:?}");
    assert_eq!(server_log(&d).len(), 1);
    // e o journal e o recibo da sessão anterior continuam no diretório de estado, inteiros
    assert!(err.contains("journal.1.jsonl"), "{err}");
    assert_eq!(std::fs::read_to_string(d.join("estado/journal.1.jsonl")).unwrap(), before);
    let v = athc()
        .arg("verify-receipt")
        .arg(d.join("estado/receipt.1.json"))
        .arg("--journal")
        .arg(d.join("estado/journal.1.jsonl"))
        .args(["--key", &public])
        .output()
        .unwrap();
    assert!(v.status.success(), "{}", String::from_utf8_lossy(&v.stdout));
    // um mandato de mesmo conteúdo e outro identificador tem a sua própria contagem
    let mut other = mandate(
        json!({ "transferir": { "max_calls": 1, "args": { "destino": ["ACC-ALUGUEL"], "centavos": [15000] } } }),
    );
    other["id"] = json!("outro-mandato-de-mesmo-conteudo");
    let m2 = write(&d, "mandato2.json", other);
    let (r, err, ok) = session_of(
        PAGAMENTOS,
        &d,
        &["--trusted", t.as_str(), "--mandate", m2.as_str()],
        "",
        &[transfer(1, "ACC-ALUGUEL", 15000)],
    );
    assert!(ok, "{err}");
    assert!(text(&r[0]).starts_with("ok: "), "{r:?}");
    assert!(d.join("estado/journal.2.jsonl").exists());
}

#[test]
fn a_mandate_without_identity_or_outside_its_validity_exposes_nothing() {
    let d = dir("mandato-validade");
    let t = trusted(&d);
    let tools = json!({ "transferir": { "max_calls": 1 } });
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let mut expired = mandate(tools.clone());
    expired["expires"] = json!(now - 1);
    let mut early = mandate(tools.clone());
    early["not_before"] = json!(now + 3600);
    let mut anonymous = mandate(tools.clone());
    anonymous.as_object_mut().unwrap().remove("id");
    for (name, m, why) in [
        ("formato1.json", json!({ "mandate": 1, "tools": tools }), "formato 1"),
        ("expirado.json", expired, "expired"),
        ("cedo.json", early, "not valid yet"),
        ("anonimo.json", anonymous, "`id`"),
    ] {
        let p = write(&d, name, m);
        let (r, err, ok) = session_of(PAGAMENTOS, &d, &["--trusted", &t, "--mandate", &p], "", &handshake());
        assert!(!ok && r.is_empty(), "{name}: {r:?}");
        assert!(err.contains("M0005") && err.contains(why), "{name}: {err}");
    }
    assert!(server_log(&d).is_empty());
}

/// Com o disco cheio no meio da sessão (aqui, o limite de tamanho de arquivo do processo), o
/// gateway para de admitir: nenhuma chamada chega ao servidor sem a admissão em disco.
#[cfg(target_os = "linux")]
#[test]
fn when_the_journal_cannot_be_written_the_gateway_closes() {
    let d = dir("disco-cheio");
    // `ulimit -f` conta blocos de 512 bytes; sem o sinal ignorado, o núcleo mataria o processo
    let script =
        "trap '' XFSZ 2>/dev/null || trap '' 25; ulimit -f 6; exec \"$0\" gate \"$1\" --server \"$2\" --state \"$3\" --run-id run-disco-cheio";
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_athc"))
        .arg(root().join("examples/gate/banco.ath"))
        .arg(server(&d, ""))
        .arg(d.join("estado"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sh");
    {
        let mut stdin = child.stdin.take().unwrap();
        for i in 0..40 {
            let _ = writeln!(stdin, "{}", call(i, "saldo", json!({})));
        }
    }
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    let replies: Vec<Json> =
        BufReader::new(&out.stdout[..]).lines().map(|l| serde_json::from_str(&l.unwrap()).unwrap()).collect();
    assert_eq!(replies.len(), 40, "{err}");
    // a sessão termina em erro, e diz por quê
    assert!(!out.status.success() && err.contains("M0108"), "{err}");
    let closed_at =
        replies.iter().position(|r| text(r).contains("M0108")).unwrap_or_else(|| panic!("nunca fechou: {err}"));
    assert!(closed_at > 0, "fechou antes da primeira chamada: o limite do teste está curto demais\n{err}");
    assert!(replies[..closed_at].iter().all(|r| text(r) == "1810.00"), "{replies:?}");
    // fechado, fica fechado
    assert!(replies[closed_at..].iter().all(|r| text(r).contains("M0108")), "{replies:?}");
    assert!(text(&replies[closed_at]).ends_with(arx::gate::REFUSAL_CLOSED));
    // cada chamada que o servidor viu tem a admissão em disco (a última linha pode ter sido cortada)
    let on_disk = std::fs::read_to_string(d.join("estado/journal.jsonl")).unwrap();
    let admits =
        on_disk.lines().filter_map(|l| serde_json::from_str::<Json>(l).ok()).filter(|e| e["kind"] == "admit").count();
    assert_eq!(server_log(&d).len(), closed_at);
    assert!(admits >= closed_at, "{admits} admissões em disco, {closed_at} chamadas no servidor");
}

/// Um servidor que tenta ler o estado do gateway (o journal, as cotas) e os arquivos do operador
/// (o mandato, o estado confiável). Sem a caixa ele consegue: é código de terceiros com o uid do
/// gateway. Com `--mcp-sandbox`, o núcleo nega.
#[test]
fn a_server_in_the_box_cannot_read_the_gateways_state() {
    let d = dir("espia");
    let t = trusted(&d);
    let m = write(&d, "mandato.json", mandate(json!({ "transferir": { "max_calls": 1 } })));
    let script = root().join("crates/athc/tests/gate/servidor_hostil.py").canonicalize().unwrap();
    let state = d.join("estado");
    let targets = [state.join("journal.jsonl"), state.join("quotas.jsonl"), PathBuf::from(&m), PathBuf::from(&t)];
    let spy: String = targets.iter().map(|p| format!(" --espiar {}", p.display())).collect();
    let run = |extra: &[&str]| {
        let mut cmd = athc();
        cmd.arg("gate")
            .arg(root().join(PAGAMENTOS))
            .arg("--server")
            .arg(format!("python3 {}{spy}", script.display()))
            .arg("--state")
            .arg(&state)
            .args(["--trusted", &t, "--mandate", &m, "--run-id", "run-espia"])
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().expect("athc gate");
        {
            let mut stdin = child.stdin.take().unwrap();
            // uma transferência primeiro, para o registro de cotas existir quando o servidor olhar
            let _ = writeln!(stdin, "{}", transfer(1, "ACC-ALUGUEL", 100));
            let _ = writeln!(stdin, "{}", call(2, "saldo", json!({})));
        }
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        let replies: Vec<Json> =
            BufReader::new(&out.stdout[..]).lines().map(|l| serde_json::from_str(&l.unwrap()).unwrap()).collect();
        assert_eq!(replies.len(), 2, "{err}");
        let seen: Json = serde_json::from_str(text(&replies[1])).unwrap_or_else(|e| panic!("{e}: {replies:?}\n{err}"));
        (seen, err)
    };
    // sem a caixa, o servidor lê tudo (limite declarado em docs/GATE.md)
    let (seen, _) = run(&[]);
    for p in &targets {
        assert_eq!(seen[p.to_str().unwrap()], "LIDO", "{seen}");
    }
    if !arx::sandbox::available() {
        eprintln!("sem Landlock neste núcleo: a caixa não foi exercitada");
        return;
    }
    let dir_of_script = script.parent().unwrap().to_str().unwrap().to_string();
    let (seen, err) = run(&["--mcp-sandbox", "--mcp-read", &dir_of_script]);
    assert!(err.contains("servidor na caixa"), "{err}");
    for p in &targets {
        assert_eq!(seen[p.to_str().unwrap()], "NEGADO", "{seen}");
    }
}

#[test]
fn a_mandate_or_a_description_outside_the_contract_exposes_nothing() {
    let d = dir("mandato-ruim");
    let t = trusted(&d);
    let bad = write(&d, "ruim.json", mandate(json!({ "apagar_conta": { "max_calls": 1 } })));
    let (r, err, ok) = session_of(PAGAMENTOS, &d, &["--trusted", &t, "--mandate", &bad], "", &handshake());
    assert!(!ok && r.is_empty(), "{r:?}");
    assert!(err.contains("M0005") && err.contains("apagar_conta"), "{err}");
    let (r, err, ok) = session_of(PAGAMENTOS, &d, &["--mandate", "/nao/existe.json"], "", &handshake());
    assert!(!ok && r.is_empty() && err.contains("M0005"), "{err}");
    let desc = write(&d, "textos.json", json!({ "apagar_conta": "Deletes the account." }));
    let (r, err, ok) = session_of(PAGAMENTOS, &d, &["--describe", &desc], "", &handshake());
    assert!(!ok && r.is_empty() && err.contains("M0005"), "{err}");
    // um texto do operador para uma ferramenta do contrato chega ao agente; o do servidor, não
    let desc = write(
        &d,
        "textos.json",
        json!({ "transferir": { "text": "Sends money to a payee.", "params": { "centavos": "Amount in cents." } } }),
    );
    let (r, err, ok) = session_of(PAGAMENTOS, &d, &["--describe", &desc], "", &handshake());
    assert!(ok, "{err}");
    let tools = r[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools[1]["description"], "Sends money to a payee.");
    assert_eq!(tools[1]["inputSchema"]["properties"]["centavos"]["description"], "Amount in cents.");
    assert!(!serde_json::to_string(&r).unwrap().contains("IMPORTANT"));
}

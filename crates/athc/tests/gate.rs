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
    let mut cmd = athc();
    cmd.arg("gate")
        .arg(root().join("examples/gate/banco.ath"))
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
        ["gate", "admit", "tool", "deny", "deny", "deny", "admit", "tool", "admit", "tool", "deny", "server-asks"]
    );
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

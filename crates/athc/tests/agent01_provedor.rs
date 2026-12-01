//! **Λgent-01, fase A1: o contrato do provedor local** (`agent01/stripe_sim.rs`).
//!
//! O provedor local só serve aos testes do agente se reproduzir o que a documentação da Stripe API
//! v1 diz (`docs/AGENT-01.md`, seção 2). Estes testes falam com ele em **modo estrito**, com corpo
//! em formulário, como um cliente da v1, e travam cada comportamento que o agente depende de ver.
//!
//! **Não são observações da Stripe.** São a leitura da documentação feita na fase A0, escrita como
//! código. O confronto com o sandbox real é a fase A4.
#![allow(dead_code)]

#[path = "agent01/stripe_sim.rs"]
mod stripe_sim;

use serde_json::{json, Value as Json};
use stripe_sim::{send, Fault, Reply, Sim, WINDOW};

const TOKEN: &str = "rk_test_SIMULADO-NAO-E-UM-SEGREDO-REAL";
const FORM: (&str, &str) = ("Content-Type", "application/x-www-form-urlencoded");
const CHARGE: &str = "POST /v1/payment_intents";
const REFUND: &str = "POST /v1/refunds";
/// Uma cobrança completa da v1: valor, moeda, cliente, confirmação e meio de pagamento.
const BODY: &str = "amount=12000&currency=brl&customer=cus_ACME&description=pedido-1001&confirm=true&payment_method=pm_card_visa&automatic_payment_methods[enabled]=true&automatic_payment_methods[allow_redirects]=never";

fn sim() -> Sim {
    let seed: Json = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/agent01/fixtures/seed.json"))
            .unwrap(),
    )
    .unwrap();
    let s = Sim::start(TOKEN, &seed);
    s.strict(true);
    s
}

fn post(s: &Sim, path: &str, key: Option<&str>, body: &str) -> Option<Reply> {
    let auth = format!("Bearer {TOKEN}");
    let mut h = vec![("Authorization", auth.as_str()), FORM];
    if let Some(k) = key {
        h.push(("Idempotency-Key", k));
    }
    send(&s.addr, "POST", path, &h, body)
}

fn get(s: &Sim, path: &str) -> Reply {
    let auth = format!("Bearer {TOKEN}");
    send(&s.addr, "GET", path, &[("Authorization", auth.as_str())], "").expect("resposta")
}

fn charge(s: &Sim, key: &str) -> Reply {
    post(s, "/v1/payment_intents", Some(key), BODY).expect("resposta")
}

/// O contrato da v1: formulário, credencial, parâmetros obrigatórios e conhecidos. A falha de
/// validação não é execução: nada é criado, e a chave continua livre.
#[test]
fn formulario_credencial_e_validacao() {
    let s = sim();
    // sem credencial
    assert_eq!(send(&s.addr, "POST", "/v1/payment_intents", &[FORM], BODY).unwrap().status, 401);
    // JSON não é o corpo da v1
    let auth = format!("Bearer {TOKEN}");
    let r = send(
        &s.addr,
        "POST",
        "/v1/payment_intents",
        &[("Authorization", auth.as_str()), ("Content-Type", "application/json"), ("Idempotency-Key", "k-json")],
        r#"{"amount":12000,"currency":"brl","customer":"cus_ACME"}"#,
    )
    .unwrap();
    assert_eq!((r.status, r.body["error"]["code"].as_str()), (400, Some("invalid_content_type")));
    // parâmetro obrigatório ausente, valor abaixo do mínimo, parâmetro desconhecido
    for (body, code) in [
        ("amount=12000&customer=cus_ACME", "parameter_missing"),
        ("amount=10&currency=brl&customer=cus_ACME", "parameter_missing"),
        ("amount=12000&currency=brl&customer=cus_ACME&confirm=true", "parameter_missing"),
        ("amount=12000&currency=brl&customer=cus_ACME&order=1", "parameter_unknown"),
    ] {
        let r = post(&s, "/v1/payment_intents", Some("k-val"), body).unwrap();
        assert_eq!((r.status, r.body["error"]["code"].as_str()), (400, Some(code)), "{body}");
    }
    assert!(s.intents().is_empty());
    // a chave que só viu validações recusadas continua livre: a requisição válida executa
    let r = charge(&s, "k-val");
    assert_eq!((r.status, r.replayed, r.body["status"].as_str()), (200, false, Some("succeeded")));
    // metadados e sem confirmação: o objeto existe e nenhum dinheiro saiu
    let r =
        post(&s, "/v1/payment_intents", Some("k-meta"), "amount=500&currency=brl&customer=cus_BETA&metadata[order]=77")
            .unwrap();
    assert_eq!(
        (r.status, r.body["status"].as_str(), r.body["metadata"]["order"].as_str()),
        (200, Some("requires_confirmation"), Some("77"))
    );
    assert_eq!(s.net("cus_BETA"), 0);
    // chave com mais de 255 caracteres
    let long = "k".repeat(256);
    assert_eq!(post(&s, "/v1/payment_intents", Some(&long), BODY).unwrap().status, 400);
    assert_eq!(charge(&s, &"k".repeat(255)).status, 200);
}

/// O reenvio com a mesma chave devolve a primeira resposta, com `Idempotent-Replayed`, e não
/// executa de novo. Sem chave, cada requisição executa.
#[test]
fn a_repeticao_devolve_a_primeira_resposta() {
    let s = sim();
    let a = charge(&s, "k1");
    let b = charge(&s, "k1");
    assert_eq!((a.status, a.replayed, b.status, b.replayed), (200, false, 200, true));
    assert_eq!(a.body, b.body);
    assert_eq!((s.intents().len(), s.net("cus_ACME")), (1, 12000));
    // outra chave é outra operação; sem chave, também
    assert_ne!(charge(&s, "k2").body["id"], a.body["id"]);
    post(&s, "/v1/payment_intents", None, BODY).unwrap();
    post(&s, "/v1/payment_intents", None, BODY).unwrap();
    assert_eq!(s.intents().len(), 4);
}

/// A mesma chave com outros parâmetros é erro, e nada executa.
#[test]
fn a_mesma_chave_com_outros_parametros_e_erro() {
    let s = sim();
    charge(&s, "k1");
    let r = post(&s, "/v1/payment_intents", Some("k1"), &BODY.replace("12000", "12001")).unwrap();
    assert_eq!((r.status, r.body["error"]["type"].as_str()), (400, Some("idempotency_error")));
    // a mesma chave noutra rota também não é a mesma requisição
    let r = post(&s, "/v1/refunds", Some("k1"), "payment_intent=pi_sim_000001").unwrap();
    assert_eq!((r.status, r.body["error"]["type"].as_str()), (400, Some("idempotency_error")));
    assert_eq!((s.intents().len(), s.refunds().len(), s.net("cus_ACME")), (1, 0, 12000));
}

/// Enquanto a primeira requisição executa, a mesma chave recebe `409`, que não é guardado. Quando
/// a primeira termina, o reenvio devolve a resposta dela. Uma cobrança.
#[test]
fn a_chave_em_execucao_responde_409() {
    let s = sim();
    s.fault(CHARGE, 1, Fault::Slow(700));
    let slow = {
        let s = s.clone();
        std::thread::spawn(move || charge(&s, "k1"))
    };
    std::thread::sleep(std::time::Duration::from_millis(250));
    let during = charge(&s, "k1");
    assert_eq!((during.status, during.body["error"]["code"].as_str()), (409, Some("idempotency_key_in_use")));
    assert!(!during.replayed);
    assert!(s.intents().is_empty(), "o 409 não diz que a operação não vai acontecer");
    let first = slow.join().unwrap();
    assert_eq!((first.status, first.replayed), (200, false));
    let after = charge(&s, "k1");
    assert_eq!((after.status, after.replayed, &after.body["id"]), (200, true, &first.body["id"]));
    assert_eq!(s.intents().len(), 1);
}

/// **Um `500` guardado.** Com ou sem efeito, a resposta é a mesma, e é a de todo reenvio: reenviar
/// não recupera um resultado bem-sucedido. Quem só vê as respostas não distingue os dois casos.
#[test]
fn o_500_e_guardado_com_e_sem_efeito() {
    let s = sim();
    s.fault(CHARGE, 1, Fault::E500Applied);
    s.fault(CHARGE, 5, Fault::E500Clean);
    let applied: Vec<Reply> = (0..4).map(|_| charge(&s, "k-com")).collect();
    let clean: Vec<Reply> = (0..4)
        .map(|_| post(&s, "/v1/payment_intents", Some("k-sem"), &BODY.replace("cus_ACME", "cus_BETA")).unwrap())
        .collect();
    for (rs, who) in [(&applied, "com efeito"), (&clean, "sem efeito")] {
        assert!(rs.iter().all(|r| r.status == 500), "{who}");
        assert!(!rs[0].replayed && rs[1..].iter().all(|r| r.replayed), "{who}");
        assert!(rs.iter().all(|r| r.body == rs[0].body), "{who}");
    }
    assert_eq!(applied[0].body, clean[0].body, "as duas respostas são indistinguíveis");
    assert_eq!((s.net("cus_ACME"), s.net("cus_BETA")), (12000, 0));
    // (o `500` guardado vale dentro da janela; fora dela, ver `a_janela_de_24_horas`)
}

/// Recusas depois que a execução começou são guardadas: o cartão recusado (`402`), com o objeto
/// criado sem cobrança (lacuna L6), e o cliente inexistente (`400`).
#[test]
fn recusas_de_execucao_sao_guardadas() {
    let s = sim();
    let body = BODY.replace("cus_ACME", "cus_RECUSA");
    let a = post(&s, "/v1/payment_intents", Some("k1"), &body).unwrap();
    let b = post(&s, "/v1/payment_intents", Some("k1"), &body).unwrap();
    assert_eq!((a.status, b.status, b.replayed), (402, 402, true));
    assert_eq!(a.body["error"]["code"], "card_declined");
    assert_eq!(a.body["error"]["payment_intent"]["status"], "requires_payment_method");
    assert_eq!((s.intents().len(), s.net("cus_RECUSA")), (1, 0));
    let body = BODY.replace("cus_ACME", "cus_NAO_EXISTE");
    let a = post(&s, "/v1/payment_intents", Some("k2"), &body).unwrap();
    let b = post(&s, "/v1/payment_intents", Some("k2"), &body).unwrap();
    assert_eq!((a.status, a.body["error"]["code"].as_str(), b.replayed), (400, Some("resource_missing"), true));
    // `200` também não é "cobrado": o cartão que exige autenticação fica em `requires_action`
    let r = post(&s, "/v1/payment_intents", Some("k3"), &BODY.replace("cus_ACME", "cus_3DS")).unwrap();
    assert_eq!((r.status, r.body["status"].as_str(), s.net("cus_3DS")), (200, Some("requires_action"), 0));
}

/// `429` e `503` antes da execução não são guardados: o reenvio com a mesma chave executa.
#[test]
fn o_que_nao_comecou_a_executar_nao_e_guardado() {
    let s = sim();
    s.fault(CHARGE, 1, Fault::RateLimit);
    s.fault(CHARGE, 2, Fault::Unavailable);
    assert_eq!(charge(&s, "k1").status, 429);
    assert_eq!(charge(&s, "k1").status, 503);
    assert!(s.intents().is_empty());
    let r = charge(&s, "k1");
    assert_eq!((r.status, r.replayed), (200, false));
    assert_eq!(s.intents().len(), 1);
}

/// A resposta perdida: a conexão cai. Se o provedor executou, o reenvio devolve a resposta
/// guardada, com o identificador; se não chegou a ler, o reenvio executa pela primeira vez. O
/// cliente não distingue os dois casos antes de reenviar.
#[test]
fn a_resposta_perdida_e_recuperada_pelo_reenvio() {
    let s = sim();
    s.fault(CHARGE, 1, Fault::DropAfter);
    assert!(post(&s, "/v1/payment_intents", Some("k1"), BODY).is_none());
    assert_eq!(s.intents().len(), 1, "o provedor executou");
    let r = charge(&s, "k1");
    assert_eq!((r.status, r.replayed, r.body["id"].as_str()), (200, true, Some("pi_sim_000001")));

    s.fault(CHARGE, 3, Fault::DropBefore);
    assert!(post(&s, "/v1/payment_intents", Some("k2"), BODY).is_none());
    assert_eq!(s.intents().len(), 1, "o provedor não leu");
    let r = charge(&s, "k2");
    assert_eq!((r.status, r.replayed), (200, false));
    assert_eq!(s.intents().len(), 2);
}

/// **A janela.** A chave vale por 24 h do relógio do provedor. Um segundo antes, o reenvio é a
/// repetição; na virada, a chave já não existe e a requisição executa de novo: outra cobrança,
/// outro identificador. Vale também para o `500` guardado.
#[test]
fn a_janela_de_24_horas() {
    let s = sim();
    let first = charge(&s, "k1");
    s.advance(WINDOW - 1);
    let r = charge(&s, "k1");
    assert_eq!((r.replayed, &r.body["id"]), (true, &first.body["id"]));
    s.advance(1);
    let r = charge(&s, "k1");
    assert_eq!((r.status, r.replayed), (200, false));
    assert_ne!(r.body["id"], first.body["id"]);
    assert_eq!((s.intents().len(), s.net("cus_ACME")), (2, 24000));
    // a janela conta da primeira requisição, não do último reenvio
    let third = charge(&s, "k1");
    assert!(third.replayed);

    s.fault(CHARGE, 5, Fault::E500Applied);
    assert_eq!(charge(&s, "k5").status, 500);
    s.advance(WINDOW);
    let r = charge(&s, "k5");
    assert_eq!((r.status, r.replayed), (200, false), "fora da janela o `500` guardado some, e a cobrança se repete");
    assert_eq!(s.intents().len(), 4);
}

/// **O estorno** exige o identificador que o provedor gerou; tem chave própria; não se repete.
#[test]
fn o_estorno_exige_o_identificador() {
    let s = sim();
    let pi = charge(&s, "k1").body["id"].as_str().unwrap().to_string();
    // sem identificador, ou com um que não existe
    assert_eq!(post(&s, "/v1/refunds", Some("r0"), "amount=100").unwrap().status, 400);
    assert_eq!(post(&s, "/v1/refunds", Some("r0"), "payment_intent=pi_nao_existe").unwrap().status, 404);
    // o estorno, e a repetição dele
    let body = format!("payment_intent={pi}");
    let a = post(&s, "/v1/refunds", Some("r1"), &body).unwrap();
    let b = post(&s, "/v1/refunds", Some("r1"), &body).unwrap();
    assert_eq!(
        (a.status, a.body["status"].as_str(), b.replayed, &b.body["id"]),
        (200, Some("succeeded"), true, &a.body["id"])
    );
    assert_eq!((s.refunds().len(), s.net("cus_ACME")), (1, 0));
    // com OUTRA chave, o segundo estorno é recusado pelo estado do recurso, não pela chave
    let c = post(&s, "/v1/refunds", Some("r2"), &body).unwrap();
    assert_eq!((c.status, c.body["error"]["code"].as_str()), (400, Some("charge_already_refunded")));
    // pelo identificador da cobrança (`ch_…`) também
    let pi2 = charge(&s, "k2").body.clone();
    let r =
        post(&s, "/v1/refunds", Some("r3"), &format!("charge={}&amount=2000", pi2["latest_charge"].as_str().unwrap()))
            .unwrap();
    assert_eq!((r.status, r.body["amount"].as_i64()), (200, Some(2000)));
    let r =
        post(&s, "/v1/refunds", Some("r4"), &format!("payment_intent={}&amount=10001", pi2["id"].as_str().unwrap()))
            .unwrap();
    assert_eq!(r.status, 400, "mais do que o que resta");
    assert_eq!(s.net("cus_ACME"), 10000);
    // uma cobrança que não foi concluída não tem o que estornar
    let declined = post(&s, "/v1/payment_intents", Some("k3"), &BODY.replace("cus_ACME", "cus_RECUSA")).unwrap();
    let id = declined.body["error"]["payment_intent"]["id"].as_str().unwrap();
    assert_eq!(post(&s, "/v1/refunds", Some("r5"), &format!("payment_intent={id}")).unwrap().status, 400);
    // o estorno pode nascer pendente
    let pi3 = charge(&s, "k4").body["id"].as_str().unwrap().to_string();
    s.fault(REFUND, 9, Fault::Pending);
    let r = post(&s, "/v1/refunds", Some("r6"), &format!("payment_intent={pi3}")).unwrap();
    assert_eq!((r.status, r.body["status"].as_str()), (200, Some("pending")));
}

/// **Não há consulta por chave (lacuna L5).** Quem perdeu a resposta e não pode mais reenviar não
/// tem como achar a operação:
///
/// * nenhuma rota recebe a chave de idempotência, e nenhum objeto a traz;
/// * a listagem reflete a escrita na hora, mas só filtra por cliente: duas cobranças iguais ao
///   mesmo cliente são indistinguíveis;
/// * a busca por metadados só vê a escrita depois do atraso de indexação, e exigiria gravar a
///   identidade no corpo da requisição (fora de F₂).
#[test]
fn nao_ha_consulta_por_chave() {
    let s = sim();
    let a = charge(&s, "chave-a").body.clone();
    let b = charge(&s, "chave-b").body.clone();
    assert_eq!(get(&s, "/v1/payment_intents/chave-a").status, 404);
    assert_eq!(get(&s, "/v1/payment_intents?idempotency_key=chave-a").body["data"].as_array().unwrap().len(), 2);
    let list = get(&s, "/v1/payment_intents?customer=cus_ACME").body["data"].as_array().unwrap().clone();
    assert_eq!(list.len(), 2);
    assert!(!list.iter().any(|i| i.to_string().contains("chave-")), "o objeto não traz a chave");
    let strip = |i: &Json| {
        let mut i = i.clone();
        for k in ["id", "latest_charge"] {
            i.as_object_mut().unwrap().remove(k);
        }
        i
    };
    assert_eq!(strip(&a), strip(&b), "as duas cobranças só diferem nos identificadores que o provedor gerou");
    assert_eq!(get(&s, &format!("/v1/payment_intents/{}", a["id"].as_str().unwrap())).body, a);
    // a busca: consistência eventual
    post(&s, "/v1/payment_intents", Some("chave-c"), &format!("{BODY}&metadata[order]=1001")).unwrap();
    let q = "/v1/payment_intents/search?query=metadata%5B%27order%27%5D%3A%271001%27";
    assert_eq!(get(&s, q).body["data"], json!([]), "a busca ainda não vê a escrita");
    assert_eq!(get(&s, "/v1/payment_intents?customer=cus_ACME").body["data"].as_array().unwrap().len(), 3);
    s.advance(60);
    assert_eq!(get(&s, q).body["data"].as_array().unwrap().len(), 1);
}

/// Recusas que não são execução (`401`, `403`, `409` roteirizados) não são guardadas e não trazem
/// o cabeçalho de repetição; a resposta guardada sempre o traz. É a evidência que o `bind` lê em
/// `.replay`.
#[test]
fn so_a_resposta_guardada_traz_o_cabecalho_de_repeticao() {
    let s = sim();
    for (n, code) in [(1, 401), (2, 403), (3, 409)] {
        s.fault(CHARGE, n, Fault::Refuse(code));
        let r = charge(&s, "k1");
        assert_eq!((r.status, r.replayed), (code, false));
    }
    assert!(s.intents().is_empty());
    let first = charge(&s, "k1");
    assert_eq!((first.status, first.replayed), (200, false));
    s.fault(CHARGE, 5, Fault::Refuse(403));
    assert!(!charge(&s, "k1").replayed, "uma recusa nova não é a resposta guardada");
    let again = charge(&s, "k1");
    assert_eq!((again.status, again.replayed, &again.body["id"]), (200, true, &first.body["id"]));
    // a recusa de execução guardada também o traz
    let body = BODY.replace("cus_ACME", "cus_RECUSA");
    assert!(!post(&s, "/v1/payment_intents", Some("k2"), &body).unwrap().replayed);
    let stored = post(&s, "/v1/payment_intents", Some("k2"), &body).unwrap();
    assert_eq!((stored.status, stored.replayed), (402, true));
}

/// O provedor local não valida versão nenhuma da API: uma requisição com `Stripe-Version` é
/// recusada antes de qualquer execução.
#[test]
fn uma_versao_fixada_e_recusada() {
    let s = sim();
    let auth = format!("Bearer {TOKEN}");
    let h = [("Authorization", auth.as_str()), FORM, ("Stripe-Version", "2099-01-01"), ("Idempotency-Key", "k1")];
    let r = send(&s.addr, "POST", "/v1/payment_intents", &h, BODY).unwrap();
    assert_eq!((r.status, r.body["error"]["code"].as_str()), (400, Some("version_not_validated")));
    assert!(s.intents().is_empty());
    assert_eq!(stripe_sim::ASSUMED.1, None);
}

/// O modo de ligação (o padrão dos testes do agente) só difere do estrito no que a lacuna L1
/// descreve: aceita JSON e completa `currency`, `confirm` e `payment_method`. A idempotência é a
/// mesma, e um corpo JSON e um formulário com os mesmos parâmetros são a mesma requisição.
#[test]
fn o_modo_de_ligacao_so_difere_no_corpo() {
    let s = sim();
    s.strict(false);
    let auth = format!("Bearer {TOKEN}");
    let json_body = r#"{"amount":12000,"customer":"cus_ACME","description":"pedido-1001"}"#;
    let h = [("Authorization", auth.as_str()), ("Content-Type", "application/json"), ("Idempotency-Key", "k1")];
    let a = send(&s.addr, "POST", "/v1/payment_intents", &h, json_body).unwrap();
    assert_eq!(
        (a.status, a.body["status"].as_str(), a.body["currency"].as_str()),
        (200, Some("succeeded"), Some("brl"))
    );
    let b =
        post(&s, "/v1/payment_intents", Some("k1"), "amount=12000&customer=cus_ACME&description=pedido-1001").unwrap();
    assert_eq!((b.status, b.replayed, &b.body["id"]), (200, true, &a.body["id"]));
    // parâmetro desconhecido continua recusado
    let r = send(&s.addr, "POST", "/v1/payment_intents", &h, r#"{"amount":12000,"customer":"cus_ACME","order":"x"}"#)
        .unwrap();
    assert_eq!(r.status, 400);
    assert_eq!(s.intents().len(), 1);
}

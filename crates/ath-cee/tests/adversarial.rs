//! E7.2b: casos adversariais e geração sistemática.
//!
//! Os casos do desenho v2 que se aplicam a esta etapa (X1, X5, X6, X13, X21, X22, X25, X18 no
//! registro), artefato adulterado, confusão de tipo, formato não canônico, resolução ausente ou
//! ambígua, resíduo não avaliável e a regra do par operação/compensação.

mod comum;

use ath_cee::canonico::{self, ROTULO_MANIFESTO, ROTULO_REVOGACAO};
use ath_cee::catalogo::{le_caminho, Catalogo, Resolucao, Seg, TabelaPi};
use ath_cee::juizo::{julga, Motivo, Papel};
use ath_cee::manifesto::*;
use ath_cee::matcher::{decide, Corpo, Decisao, Emissor, Registro};
use ath_cee::modelo::*;
use comum::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn p(s: &str) -> Padrao {
    Padrao::le(s).unwrap()
}

// ---------------------------------------------------------------- padrões e contenção

#[test]
fn contencao_de_padroes_pelas_tres_regras() {
    // o erro da v1: o prefixo invertido deixava `pay` caber em `pay.refund`
    assert!(!p("pay").contido(&p("pay.refund")));
    assert!(!p("pay").contido(&p("pay.refund.*")));
    assert!(p("pay.refund").contido(&p("pay.*")));
    assert!(p("pay.refund").contido(&p("pay.refund.*")), "p.* contém p");
    assert!(p("pay.refund.*").contido(&p("pay.*")));
    assert!(p("pay.*").contido(&p("*")));
    assert!(!p("pay.*").contido(&p("pay.refund")));
    assert!(!p("pay.*").contido(&p("pay.refund.*")));
    // prefixo por segmentos, não por caracteres
    assert!(!p("pay.refund").contido(&p("pay.ref.*")));
    assert!(!p("payment").contido(&p("pay.*")));
    for s in ["", ".", "a..b", "a.", "A", "a.*.b", "a b", "*.a"] {
        assert!(Padrao::le(s).is_err(), "{s:?}");
    }
}

/// Lema 1 por enumeração: `ρ ⊑ ρ′ ⟺ ⟦ρ⟧ ⊆ ⟦ρ′⟧` sobre todos os padrões de até 2 segmentos
/// num alfabeto de 2, com caminhos concretos de até 4 segmentos (um a mais que o maior padrão
/// basta como testemunha).
#[test]
fn lema1_por_enumeracao() {
    let alfa = ["a", "b"];
    let mut caminhos: Vec<Vec<String>> = vec![vec![]];
    for n in 1..=4 {
        let mut novos = Vec::new();
        for c in caminhos.iter().filter(|c| c.len() == n - 1) {
            for x in alfa {
                let mut d = c.clone();
                d.push(x.to_string());
                novos.push(d);
            }
        }
        caminhos.extend(novos);
    }
    let mut padroes = Vec::new();
    for c in caminhos.iter().filter(|c| c.len() <= 2) {
        padroes.push(Padrao { segs: c.clone(), curinga: true });
        if !c.is_empty() {
            padroes.push(Padrao { segs: c.clone(), curinga: false });
        }
    }
    let mut pares = 0;
    for r in &padroes {
        for r2 in &padroes {
            let sem = caminhos.iter().all(|q| !r.casa(q) || r2.casa(q));
            assert_eq!(r.contido(r2), sem, "{r} ⊑ {r2}");
            pares += 1;
        }
    }
    assert_eq!(pares, 13 * 13);
}

fn esc(pares: &[(&str, &str)]) -> Escopo {
    pares.iter().map(|(c, v)| (Campo::le(c).unwrap(), v.to_string())).collect()
}

fn at(m: Modo, d: &str, r: &str, e: &[(&str, &str)]) -> Atomo {
    Atomo { modo: m, dominio: d.into(), recurso: p(r), escopo: esc(e) }
}

/// X25 e lema 2: uma autoridade específica não autoriza o mais abrangente; a contenção é
/// transitiva e não alarga.
#[test]
fn x25_autoridade_especifica_nao_autoriza_o_abrangente() {
    let especifica = vec![at(Modo::Altera, "stripe", "pay.refund", &[])];
    let abrangente = vec![at(Modo::Altera, "stripe", "pay.*", &[])];
    assert!(contencao_residual(&abrangente, &especifica, &Escopo::new()).is_err());
    assert!(contencao_residual(&especifica, &abrangente, &Escopo::new()).is_ok());
    // escopo: o mais estreito cabe no mais largo, nunca o contrário
    let estreito = at(Modo::Altera, "stripe", "pay.refund", &[("corpo.currency", "brl")]);
    let largo = at(Modo::Altera, "stripe", "pay.refund", &[]);
    assert!(estreito.contido(&largo));
    assert!(!largo.contido(&estreito));
    // modo e domínio nunca se confundem
    assert!(!at(Modo::Observa, "stripe", "pay.refund", &[]).contido(&largo));
    assert!(!at(Modo::Altera, "bank", "pay.refund", &[]).contido(&largo));
}

/// O resíduo: o que o juízo não descarrega vira obrigação por requisição; campo do mundo nunca
/// autoriza.
#[test]
fn residuo_tres_saidas() {
    let k = vec![at(Modo::Altera, "stripe", "pay.refund", &[])];
    let pi = vec![at(Modo::Altera, "stripe", "pay.*", &[("corpo.currency", "brl")])];
    // a rota fixa a moeda: descarregada
    let r = contencao_residual(&k, &pi, &esc(&[("corpo.currency", "brl")])).unwrap();
    assert_eq!(r[0].1, Obrigacao::Descarregada);
    // a rota não fixa: resíduo
    let r = contencao_residual(&k, &pi, &Escopo::new()).unwrap();
    assert_eq!(r[0].1, Obrigacao::Residual(vec![esc(&[("corpo.currency", "brl")])]));
    let (g, o) = &r[0];
    let req = |v: &str| -> BTreeMap<Campo, String> { [(Campo::Corpo("currency".into()), v.to_string())].into() };
    assert!(confere_obrigacao(&req("brl"), g, o));
    assert!(!confere_obrigacao(&req("usd"), g, o));
    assert!(!confere_obrigacao(&BTreeMap::new(), g, o));
    // a rota fixa outra moeda: nenhum candidato
    assert!(matches!(
        contencao_residual(&k, &pi, &esc(&[("corpo.currency", "usd")])),
        Err(RecusaContencao::SemCandidato(_))
    ));
    // só candidatos com campo do mundo: não avaliável, recusa
    let pi_mundo = vec![at(Modo::Altera, "stripe", "pay.*", &[("mundo.saldo", "positivo")])];
    assert!(matches!(contencao_residual(&k, &pi_mundo, &Escopo::new()), Err(RecusaContencao::NaoAvaliavel(_))));
    // Γ com campo do mundo: a premissa do lema 3 não é conferível, recusa
    let k_mundo = vec![at(Modo::Altera, "stripe", "pay.refund", &[("mundo.dono", "eu")])];
    assert!(matches!(contencao_residual(&k_mundo, &pi, &Escopo::new()), Err(RecusaContencao::NaoAvaliavel(_))));
}

/// Gerador pseudoaleatório fixo (xorshift): os casos são reprodutíveis sem dependência.
struct Gen(u64);
impl Gen {
    fn n(&mut self, m: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % m
    }
    fn padrao(&mut self) -> Padrao {
        let segs = (0..self.n(3)).map(|_| ["a", "b"][self.n(2) as usize].to_string()).collect::<Vec<_>>();
        let curinga = segs.is_empty() || self.n(2) == 0;
        Padrao { segs, curinga }
    }
    fn escopo(&mut self, mundo: bool) -> Escopo {
        let mut e = Escopo::new();
        for c in ["x", "y"] {
            match self.n(4) {
                0 => {
                    e.insert(Campo::Corpo(c.into()), "1".into());
                }
                1 => {
                    e.insert(Campo::Corpo(c.into()), "2".into());
                }
                _ => {}
            }
        }
        if mundo && self.n(6) == 0 {
            e.insert(Campo::Mundo("m".into()), "1".into());
        }
        e
    }
    fn atomo(&mut self, mundo: bool) -> Atomo {
        Atomo {
            modo: if self.n(2) == 0 { Modo::Observa } else { Modo::Altera },
            dominio: ["d", "e"][self.n(2) as usize].into(),
            recurso: self.padrao(),
            escopo: self.escopo(mundo),
        }
    }
    fn requisicao(&mut self) -> BTreeMap<Campo, String> {
        let mut r = BTreeMap::new();
        for c in ["x", "y"] {
            match self.n(3) {
                0 => {
                    r.insert(Campo::Corpo(c.into()), "1".into());
                }
                1 => {
                    r.insert(Campo::Corpo(c.into()), "2".into());
                }
                _ => {}
            }
        }
        r
    }
}

/// A cobertura semântica de um átomo de K por Π numa requisição concreta.
fn coberto(a: &Atomo, pi: &[Atomo], r: &BTreeMap<Campo, String>) -> bool {
    pi.iter()
        .any(|b| b.modo == a.modo && b.dominio == a.dominio && a.recurso.contido(&b.recurso) && satisfaz(r, &b.escopo))
}

/// Lema 3 (revisto) por geração: juízo aceito, `r ⊨ Γ` e `r ⊨ R` ⇒ cada átomo coberto em Π.
/// E o "nunca permissivo": um átomo não coberto nunca passa pela conferência.
#[test]
fn lema3_e_nunca_permissivo_por_geracao() {
    let mut g = Gen(0x9E37_79B9_7F4A_7C15);
    let (mut aceitos, mut recusados, mut conferidas) = (0, 0, 0);
    for _ in 0..60_000 {
        let k: Vec<Atomo> = (0..1 + g.n(2)).map(|_| g.atomo(true)).collect();
        let pi: Vec<Atomo> = (0..g.n(4)).map(|_| g.atomo(true)).collect();
        let gamma = g.escopo(false);
        match contencao_residual(&k, &pi, &gamma) {
            Err(_) => recusados += 1,
            Ok(obs) => {
                aceitos += 1;
                for _ in 0..4 {
                    let r = g.requisicao();
                    for (a, (gm, o)) in k.iter().zip(&obs) {
                        let passa = confere_obrigacao(&r, gm, o);
                        if passa {
                            conferidas += 1;
                            assert!(coberto(a, &pi, &r), "lema 3: {a} passou sem cobertura");
                        }
                    }
                }
            }
        }
    }
    assert!(aceitos > 1000 && recusados > 1000 && conferidas > 1000, "{aceitos} {recusados} {conferidas}");
}

// ---------------------------------------------------------------- resolução única

fn k_de(ops: Value) -> Catalogo {
    Catalogo::le(&bytes(&json!({"fmt": "aletheia/cee/K/v1", "operacoes": ops}))).unwrap()
}

fn op(id: &str, met: &str, cam: &str, modo: &str, desfaz: &str) -> Value {
    json!({"id": id, "dominio": "d", "metodo": met, "caminho": cam, "efeitos": [{"modo": modo, "recurso": "r", "escopo": {}}], "desfaz": desfaz})
}

#[test]
fn resolucao_unica_ausente_parcial_ambigua() {
    let k = k_de(json!([
        op("refund.read", "GET", "/v1/refunds/{id}", "observe", "sem-efeito"),
        op("refund.search", "GET", "/v1/refunds/search", "observe", "sem-efeito"),
        op("refund.create", "POST", "/v1/refunds", "alter", "definitivo"),
    ]));
    let c = |s: &str| le_caminho(s).unwrap();
    assert!(matches!(k.resolve("d", "POST", &c("/v1/refunds")), Resolucao::Unica(o) if o.id == "refund.create"));
    // a variável da rota pode cair em `search`: ambígua, recusa
    assert!(matches!(k.resolve("d", "GET", &c("/v1/refunds/{x}")), Resolucao::Ambigua(_)));
    // e o caminho concreto `search` casa as duas
    assert!(matches!(
        k.resolve("d", "GET", &[Seg::Lit("v1".into()), Seg::Lit("refunds".into()), Seg::Lit("search".into())]),
        Resolucao::Ambigua(_)
    ));
    assert!(matches!(k.resolve("d", "GET", &c("/v1/refunds/re_1")), Resolucao::Unica(o) if o.id == "refund.read"));
    assert_eq!(k.resolve("d", "DELETE", &c("/v1/refunds")), Resolucao::Ausente);
    assert_eq!(k.resolve("outro", "POST", &c("/v1/refunds")), Resolucao::Ausente);
    let k2 = k_de(json!([op("refund.search", "GET", "/v1/refunds/search", "observe", "sem-efeito")]));
    assert!(matches!(k2.resolve("d", "GET", &c("/v1/refunds/{x}")), Resolucao::Parcial(_)));
    // X18: `.` e `..` nunca formam caminho
    assert!(le_caminho("/v1/../refunds").is_err());
    assert!(le_caminho("/v1/./refunds").is_err());
    assert!(le_caminho("/v1//refunds").is_err());
}

#[test]
fn catalogo_inconsistente_recusado() {
    let doc = |ops: Value| Catalogo::le(&bytes(&json!({"fmt": "aletheia/cee/K/v1", "operacoes": ops})));
    assert!(doc(json!([op("a", "GET", "/a", "alter", "sem-efeito")])).is_err(), "alter sem efeito");
    assert!(doc(json!([op("a", "GET", "/a", "observe", "definitivo")])).is_err(), "observe definitivo");
    assert!(doc(json!([op("a", "POST", "/a", "alter", "por:b")])).is_err(), "compensador ausente");
    assert!(doc(json!([op("a", "POST", "/a", "alter", "por:a")])).is_err(), "desfaz por si mesma");
    assert!(doc(json!([op("a", "POST", "/a", "alter", "definitivo"), op("a", "GET", "/b", "observe", "sem-efeito")]))
        .is_err());
    assert!(doc(json!([op("a", "TRACE", "/a", "observe", "sem-efeito")])).is_err());
    let mut o = op("a", "GET", "/a", "observe", "sem-efeito");
    o["extra"] = json!(1);
    assert!(doc(json!([o])).is_err(), "chave desconhecida");
    // confusão de tipo: Π lido como K e K lido como Π
    let (kb, _) = k_ref();
    let (pb, _) = pi_ref();
    assert!(Catalogo::le(&pb).is_err());
    assert!(TabelaPi::le(&kb).is_err());
}

// ---------------------------------------------------------------- forma canônica

#[test]
fn forma_canonica_restrita() {
    let ok = br#"{"a":[1,true,"x"],"b":{"c":-3}}"#;
    assert!(canonico::le(ok).is_ok());
    let ruins: [&[u8]; 16] = [
        br#"{"b":1,"a":2}"#,          // ordem
        br#"{"a":1,"a":2}"#,          // chave duplicada
        br#"{"a": 1}"#,               // espaço
        br#"{"a":1.0}"#,              // fração
        br#"{"a":1e3}"#,              // expoente
        br#"{"a":null}"#,             // null
        br#"{"a":9007199254740992}"#, // fora de 2^53-1
        br#"{"a":01}"#,               // zero à esquerda
        br#"{"a":"\/"}"#,             // escape desnecessário
        br#"{"a":"\u0041"}"#,         // escape desnecessário
        br#"{"a":"\u001F"}"#,         // hexadecimal maiúsculo
        br#"{"a":"\ud800"}"#,         // substituto isolado
        b"{\"a\":1}\n",               // conteúdo depois
        b"\xef\xbb\xbf{\"a\":1}",     // BOM
        br#"{"a":-0}"#,               // -0
        br#"{"a":"x"} "#,             // espaço final
    ];
    for r in ruins {
        assert!(canonico::le(r).is_err(), "{}", String::from_utf8_lossy(r));
    }
    assert!(canonico::le(br#"{"a":"\u001f"}"#).is_ok());
    // ordem por unidades UTF-16: U+E000 vem depois de U+10000 (substitutos D800–DFFF)
    let v = canonico::Valor::Objeto(vec![
        ("\u{e000}".into(), canonico::Valor::Int(1)),
        ("\u{10000}".into(), canonico::Valor::Int(2)),
    ]);
    assert!(canonico::serializa(&v).starts_with("{\"\u{10000}\""));
    // separação de domínio: o mesmo conteúdo tem hashes diferentes sob rótulos diferentes
    assert_ne!(canonico::hash_dominio(ROTULO_MANIFESTO, ok), canonico::hash_dominio(ROTULO_REVOGACAO, ok));
}

// ---------------------------------------------------------------- manifesto

fn base() -> (Catalogo, TabelaPi, ed25519_dalek::SigningKey, Value) {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let sk = operador(7);
    let d = doc_manifesto(&k, &pi, &sk, 3, ligacoes_ref("agent01"), dominios_ref(), modelos_ref());
    (k, pi, sk, d)
}

#[test]
fn manifesto_adulterado_ou_incompativel_recusado() {
    let (k, pi, sk, d) = base();
    let pk = publica(&sk);
    let bom = envelope(ROTULO_MANIFESTO, &d, &sk);
    assert!(Manifesto::abre(&bom, &pk, &k, &pi, AGORA).is_ok());
    // adulterado: troca um byte do documento (seq 3 → 4)
    let s = String::from_utf8(bom.clone()).unwrap().replace("\"seq\":3", "\"seq\":4");
    assert_eq!(Manifesto::abre(s.as_bytes(), &pk, &k, &pi, AGORA).unwrap_err(), RecusaManifesto::Assinatura);
    // outra chave assina
    let outro = operador(8);
    let mut d2 = d.clone();
    d2["chave"] = json!(canonico::hex(&publica(&outro)));
    assert_eq!(
        Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d2, &outro), &pk, &k, &pi, AGORA).unwrap_err(),
        RecusaManifesto::ChaveNaoConfiavel
    );
    // assinatura sob outro rótulo (confusão de tipo do assinado)
    assert_eq!(
        Manifesto::abre(&envelope(ROTULO_REVOGACAO, &d, &sk), &pk, &k, &pi, AGORA).unwrap_err(),
        RecusaManifesto::Assinatura
    );
    // uma revogação apresentada como manifesto
    let rev = revogacao(&sk, 1, ELO_ZERO, &[], 0);
    assert!(matches!(Manifesto::abre(&rev, &pk, &k, &pi, AGORA).unwrap_err(), RecusaManifesto::Formato(_)));
    // X22: K novo com Π antigo — o manifesto fixa os dois
    let pi_velho = TabelaPi::le(&bytes(&json!({"fmt": "aletheia/cee/Pi/v1", "efeitos": {}}))).unwrap();
    assert_eq!(Manifesto::abre(&bom, &pk, &k, &pi_velho, AGORA).unwrap_err(), RecusaManifesto::HashPi);
    let k_novo = k_de(json!([op("a", "GET", "/a", "observe", "sem-efeito")]));
    assert_eq!(Manifesto::abre(&bom, &pk, &k_novo, &pi, AGORA).unwrap_err(), RecusaManifesto::HashK);
    // validade
    assert_eq!(Manifesto::abre(&bom, &pk, &k, &pi, AGORA + 5000).unwrap_err(), RecusaManifesto::ForaDaValidade);
    assert_eq!(Manifesto::abre(&bom, &pk, &k, &pi, AGORA - 5000).unwrap_err(), RecusaManifesto::ForaDaValidade);
    // formato: chave desconhecida, chave ausente, perfil de execução não certificado, origem sem porta
    for (campo, v) in [
        ("extra", json!(1)),
        ("execucao", json!("compat")),
        ("seq", json!(0)),
        ("dominios", json!({"stripe": "https://api.stripe.com"})),
    ] {
        let mut d3 = d.clone();
        d3[campo] = v;
        assert!(
            matches!(
                Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d3, &sk), &pk, &k, &pi, AGORA),
                Err(RecusaManifesto::Formato(_))
            ),
            "{campo}"
        );
    }
    let mut d4 = d.clone();
    d4.as_object_mut().unwrap().remove("modelos");
    assert!(matches!(
        Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d4, &sk), &pk, &k, &pi, AGORA),
        Err(RecusaManifesto::Formato(_))
    ));
    let mut d5 = d.clone();
    d5["ligacoes"]["stripe"]["dominio"] = json!("nenhum");
    assert!(matches!(
        Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d5, &sk), &pk, &k, &pi, AGORA),
        Err(RecusaManifesto::Formato(_))
    ));
}

fn man(seq: i64) -> Manifesto {
    let (k, pi, sk, mut d) = base();
    d["seq"] = json!(seq);
    Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d, &sk), &publica(&sk), &k, &pi, AGORA).unwrap()
}

/// X21 e o ajuste 4.2: primeiro uso ≠ perda de estado; obsoleto, equívoco e revogado recusados.
#[test]
fn x21_regras_de_admissao_do_manifesto() {
    let m3 = man(3);
    assert_eq!(admite_manifesto(None, Partida::Retomada, &m3).unwrap_err(), RecusaEstado::EstadoPerdido);
    let e = admite_manifesto(None, Partida::Provisionamento, &m3).unwrap();
    assert_eq!(admite_manifesto(Some(&e), Partida::Provisionamento, &m3).unwrap_err(), RecusaEstado::JaProvisionado);
    assert_eq!(admite_manifesto(Some(&e), Partida::Retomada, &m3).unwrap(), e, "o mesmo manifesto, de novo");
    // antigo, corretamente assinado, reapresentado
    assert!(matches!(admite_manifesto(Some(&e), Partida::Retomada, &man(2)), Err(RecusaEstado::Obsoleto { .. })));
    // mesmo seq, outro conteúdo
    let (k, pi, sk, mut d) = base();
    d["valido_ate"] = json!(AGORA + 999);
    let m3b = Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d, &sk), &publica(&sk), &k, &pi, AGORA).unwrap();
    assert_eq!(admite_manifesto(Some(&e), Partida::Retomada, &m3b).unwrap_err(), RecusaEstado::Equivoco);
    let e5 = admite_manifesto(Some(&e), Partida::Retomada, &man(5)).unwrap();
    assert_eq!(e5.seq_max, 5);
    assert!(matches!(admite_manifesto(Some(&e5), Partida::Retomada, &m3), Err(RecusaEstado::Obsoleto { .. })));
    // outro domínio de persistência
    let mut e_outro = e5.clone();
    e_outro.implantacao = "outra".into();
    assert_eq!(admite_manifesto(Some(&e_outro), Partida::Retomada, &man(6)).unwrap_err(), RecusaEstado::OutroDominio);
}

/// Revogação encadeada e cumulativa; seq mínimo sozinho não basta (revoga também por hash).
#[test]
fn revogacao_encadeada_e_cumulativa() {
    let sk = operador(7);
    let pk = publica(&sk);
    let (m5, m6, m7) = (man(5), man(6), man(7));
    let e = admite_manifesto(None, Partida::Provisionamento, &m5).unwrap();
    let r1 = Revogacao::abre(&revogacao(&sk, 1, ELO_ZERO, &[&m6.hash], 0), &pk).unwrap();
    let e1 = admite_revogacao(&e, &r1, &pk).unwrap();
    // m6 tem seq maior, mas foi revogado pelo hash
    assert_eq!(admite_manifesto(Some(&e1), Partida::Retomada, &m6).unwrap_err(), RecusaEstado::Revogado);
    // a mesma revogação de novo: idempotente
    assert_eq!(admite_revogacao(&e1, &r1, &pk).unwrap(), e1);
    // lacuna, encadeamento errado, recuo do seq mínimo
    let r3 = Revogacao::abre(&revogacao(&sk, 3, &r1.hash, &[], 0), &pk).unwrap();
    assert_eq!(admite_revogacao(&e1, &r3, &pk).unwrap_err(), RecusaEstado::RevogacaoLacuna);
    let r2_torto = Revogacao::abre(&revogacao(&sk, 2, ELO_ZERO, &[], 0), &pk).unwrap();
    assert_eq!(admite_revogacao(&e1, &r2_torto, &pk).unwrap_err(), RecusaEstado::RevogacaoEncadeamento);
    let r2 = Revogacao::abre(&revogacao(&sk, 2, &r1.hash, &[&m7.hash], 6), &pk).unwrap();
    let e2 = admite_revogacao(&e1, &r2, &pk).unwrap();
    // cumulativa: m6 e m7 seguem revogados, e o seq mínimo 6 revoga o vigente m5
    assert!(e2.revogados.contains(&m6.hash) && e2.revogados.contains(&m7.hash));
    assert!(!vigente_valido(&e2));
    assert_eq!(admite_manifesto(Some(&e2), Partida::Retomada, &m5).unwrap_err(), RecusaEstado::Revogado);
    let r3_recua = Revogacao::abre(&revogacao(&sk, 3, &r2.hash, &[], 1), &pk).unwrap();
    assert_eq!(admite_revogacao(&e2, &r3_recua, &pk).unwrap_err(), RecusaEstado::RevogacaoRecua);
    assert_eq!(admite_revogacao(&e2, &r1, &pk).unwrap_err(), RecusaEstado::RevogacaoAntiga);
    // revogação de outra chave não vale
    let intruso = operador(9);
    assert!(Revogacao::abre(&revogacao(&intruso, 3, &r2.hash, &[&m5.hash], 6), &pk).is_err());
}

#[test]
fn registro_de_decisao_depende_de_tudo() {
    let r = canonico::Valor::Lista(vec![]);
    let d = decisao("raiz", "hm", "v", &r);
    assert_ne!(d, decisao("raiz2", "hm", "v", &r));
    assert_ne!(d, decisao("raiz", "hm2", "v", &r));
    assert_ne!(d, decisao("raiz", "hm", "v2", &r));
    assert_ne!(d, decisao("raiz", "hm", "v", &canonico::Valor::Lista(vec![canonico::Valor::Int(1)])));
}

// ---------------------------------------------------------------- juízo CEE-S

const PROG: &str = r#"
module teste.par

model planner {
  id = "roteiro/local"
  provider = "scripted"
  version = "rc1"
  price_in = 0.1
  price_out = 0.1
  ctx = 1000
  max_out = 100
  ttft = 1.0
  per_tok = 0.01
}

tool ler(c: Cap[Bank.Read], account: Text[..16]) -> Text ^ Untrusted
  ! { Bank.Read } reversible latency 5.0

tool pagar(c: Cap[Bank.Pay], to: Text[..16] ^ Endorsed, k: own IdemKey) -> Text
  ! { Bank.Pay } compensable by estornar provider idempotent latency 5.0

tool estornar(c: Cap[Bank.Pay], to: Text[..16] ^ Endorsed, k: own IdemKey) -> Text
  ! { Bank.Pay } reversible provider idempotent latency 5.0

bind bank_api {
  url     = env("BANK_URL")
  auth    = secret("BANK_TOKEN")
  ler     = "GET /v1/statement -> id"
  pagar   = "POST /v1/payments -> id"
  estornar = "POST /v1/refunds -> id"
}

agent A(c: Cap[Bank.Read])
  budget [tok <= 100, usd <= 0.10, wall <= 10.0]
{
  on go(account: Text[..16] ^ Trusted) -> Text ! { Bank.Read } {
    ler(c, account)
  }
}
"#;

fn juizo_de(src: &str) -> ath_cee::juizo::Juizo {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    julga(&modulo(src), &k, &pi, &manifesto("rc5"))
}

fn emissao<'a>(j: &'a ath_cee::juizo::Juizo, t: &str, papel: &Papel) -> &'a ath_cee::juizo::Emissao {
    j.emissoes
        .iter()
        .find(|e| e.ferramenta == t && &e.papel == papel)
        .unwrap_or_else(|| panic!("{t} {papel}: {:#?}", j.emissoes))
}

/// A regra do par (decisão de 06/12/2026): a classe de `estornar` não é julgada no papel de
/// compensação; `u(o_pagar) = desfaz por o_estornar` é exigido.
#[test]
fn regra_do_par() {
    let j = juizo_de(PROG);
    assert!(j.certificado(), "{:#?}", j.emissoes);
    let c = emissao(&j, "estornar", &Papel::Compensacao { de: "pagar".into() });
    assert_eq!(c.resultado.as_ref().unwrap().operacao, "bank.refund.create");
    // o compensador não está no catálogo como desfazedor de pagar
    let torto = PROG.replace("estornar = \"POST /v1/refunds -> id\"", "estornar = \"POST /v1/wires -> id\"");
    let j = juizo_de(&torto);
    assert!(matches!(
        emissao(&j, "estornar", &Papel::Compensacao { de: "pagar".into() }).resultado,
        Err(Motivo::Par { .. })
    ));
    // pagar ligada a uma operação definitiva: a classe compensable recusa
    let def = PROG.replace("pagar   = \"POST /v1/payments -> id\"", "pagar   = \"POST /v1/schedules -> id\"");
    let j = juizo_de(&def);
    assert!(matches!(emissao(&j, "pagar", &Papel::Principal).resultado, Err(Motivo::Classe { .. })));
    // o compensador chamado também diretamente: a chamada direta é julgada pela tabela
    // (reversible + definitivo → recusa)
    let direto = PROG.replace(
        "agent A(c: Cap[Bank.Read])",
        "agent B(c: Cap[Bank.Pay], keys: Cap[IdemKey.Mint])\n  budget [tok <= 100, usd <= 0.10, wall <= 10.0]\n{\n  on undo(to: Text[..16] ^ Trusted) -> Text ! { Bank.Pay, TimeoutUnknown } {\n    estornar(c, to, keys.mint())\n  }\n  handle timeout_unknown(p: own Pending[_]) -> Text {\n    reconcile p fuel 3 else {\n      transfer p\n      \"pendente\"\n    }\n  }\n}\n\nagent A(c: Cap[Bank.Read])",
    );
    let j = juizo_de(&direto);
    assert!(
        matches!(
            emissao(&j, "estornar", &Papel::Principal).resultado,
            Err(Motivo::Classe { classe: "reversible", .. })
        ),
        "{:#?}",
        emissao(&j, "estornar", &Papel::Principal)
    );
    assert!(emissao(&j, "estornar", &Papel::Compensacao { de: "pagar".into() }).resultado.is_ok());
}

/// X5: `GET` com efeito ligado a uma ferramenta de leitura — o catálogo diz `alter`.
/// X6: `POST` que só lê, ligado a leitura — o catálogo diz `observe`, aceito corretamente.
#[test]
fn x5_x6_o_catalogo_decide_nao_o_metodo() {
    let (_, pi) = pi_ref();
    let k = k_de(json!([
        {"id": "unsub", "dominio": "bank", "metodo": "GET", "caminho": "/unsubscribe", "efeitos": [{"modo": "alter", "recurso": "bank.statement", "escopo": {}}], "desfaz": "definitivo"},
        {"id": "search", "dominio": "bank", "metodo": "POST", "caminho": "/v1/statement/search", "efeitos": [{"modo": "observe", "recurso": "bank.statement", "escopo": {}}], "desfaz": "sem-efeito"},
    ]));
    // o manifesto de rc5 fixa o K de referência; aqui o juízo usa um manifesto deste K
    let sk = operador(7);
    let d = doc_manifesto(&k, &pi, &sk, 1, ligacoes_ref("rc5"), dominios_ref(), modelos_ref());
    let m = Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d, &sk), &publica(&sk), &k, &pi, AGORA).unwrap();
    let x5 = PROG.replace("ler     = \"GET /v1/statement -> id\"", "ler     = \"GET /unsubscribe -> id\"");
    let j = julga(&modulo(&x5), &k, &pi, &m);
    assert!(matches!(
        emissao(&j, "ler", &Papel::Principal).resultado,
        Err(Motivo::Contencao(RecusaContencao::SemCandidato(_)))
    ));
    let x6 = PROG.replace("ler     = \"GET /v1/statement -> id\"", "ler     = \"POST /v1/statement/search -> id\"");
    let j = julga(&modulo(&x6), &k, &pi, &m);
    assert!(emissao(&j, "ler", &Papel::Principal).resultado.is_ok());
}

/// X13: a busca `.find` é emissão própria: só observa, e exige átomo `observe` em Π(ε(t)).
#[test]
fn x13_busca_exige_observe_proprio() {
    let (_, k) = k_ref();
    let src = std::fs::read_to_string(format!("{RAIZ}/examples/rc8/triage.ath")).unwrap();
    // Π sem os átomos de observação de Repo.Write
    let pi = TabelaPi::le(&bytes(&json!({"fmt": "aletheia/cee/Pi/v1", "efeitos": {
        "Repo.Read": [{"modo": "observe", "dominio": "github", "recurso": "repo.*", "escopo": {}}],
        "Repo.Write": [{"modo": "alter", "dominio": "github", "recurso": "repo.*", "escopo": {}}],
    }})))
    .unwrap();
    let sk = operador(7);
    let d = doc_manifesto(&k, &pi, &sk, 1, ligacoes_ref("github"), dominios_ref(), modelos_ref());
    let m = Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d, &sk), &publica(&sk), &k, &pi, AGORA).unwrap();
    let j = julga(&modulo(&src), &k, &pi, &m);
    assert!(emissao(&j, "comment", &Papel::Principal).resultado.is_ok());
    assert!(matches!(emissao(&j, "comment", &Papel::Busca).resultado, Err(Motivo::Contencao(_))));
    // uma busca ligada a uma operação que o catálogo diz alterar é recusada mesmo com Π largo
    let mut kv: Value =
        serde_json::from_slice(&std::fs::read(format!("{RAIZ}/cee/referencia/K.json")).unwrap()).unwrap();
    for o in kv["operacoes"].as_array_mut().unwrap() {
        if o["id"] == "github.comments.list" {
            o["efeitos"][0]["modo"] = json!("alter");
            o["desfaz"] = json!("definitivo");
        }
    }
    let k2 = Catalogo::le(&bytes(&kv)).unwrap();
    let (_, pi2) = pi_ref();
    let d = doc_manifesto(&k2, &pi2, &sk, 1, ligacoes_ref("github"), dominios_ref(), modelos_ref());
    let m2 = Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d, &sk), &publica(&sk), &k2, &pi2, AGORA).unwrap();
    let j = julga(&modulo(&src), &k2, &pi2, &m2);
    assert!(matches!(emissao(&j, "comment", &Papel::Busca).resultado, Err(Motivo::AdministrativaComEfeito(_))));
}

#[test]
fn ligacao_sem_dominio_credencial_ou_origem_recusada() {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let m = modulo(PROG);
    // manifesto de outra família: a ligação não tem domínio
    assert!(julga(&m, &k, &pi, &manifesto("agent01"))
        .emissoes
        .iter()
        .all(|e| matches!(e.resultado, Err(Motivo::SemDominio))));
    // credencial divergente
    let outra = modulo(&PROG.replace("secret(\"BANK_TOKEN\")", "secret(\"OUTRO_TOKEN\")"));
    assert!(julga(&outra, &k, &pi, &manifesto("rc5"))
        .emissoes
        .iter()
        .all(|e| matches!(e.resultado, Err(Motivo::CredencialDivergente { .. }))));
    // url literal fora da origem do domínio
    let lit = modulo(&PROG.replace("env(\"BANK_URL\")", "\"https://bank.invalid.example.com\""));
    assert!(julga(&lit, &k, &pi, &manifesto("rc5"))
        .emissoes
        .iter()
        .all(|e| matches!(e.resultado, Err(Motivo::OrigemDivergente(_)))));
    let lit_ok = modulo(&PROG.replace("env(\"BANK_URL\")", "\"https://bank.invalid\""));
    assert!(julga(&lit_ok, &k, &pi, &manifesto("rc5")).certificado());
    // modelo fora do manifesto
    let mod_ = modulo(&PROG.replace("version = \"rc1\"", "version = \"rc2\""));
    let j = julga(&mod_, &k, &pi, &manifesto("rc5"));
    assert!(!j.certificado() && j.modelos.iter().any(|(_, r)| matches!(r, Err(Motivo::ModeloNaoAutorizado(_)))));
}

// ---------------------------------------------------------------- matcher

fn reg(metodo: &str, caminho: &[&str], corpo: Corpo) -> Registro {
    Registro::novo(
        Origem::le("https://bank.invalid:443").unwrap(),
        metodo,
        caminho.iter().map(|s| s.to_string()).collect(),
        vec![],
        vec![("Content-Type".into(), "application/json".into())],
        corpo,
    )
    .unwrap()
}

fn ferr(efeitos: &[&str], papel: Papel) -> Emissor {
    Emissor::Ferramenta { ligacao: "bank_api".into(), efeitos: efeitos.iter().map(|s| s.to_string()).collect(), papel }
}

#[test]
fn matcher_decide_pela_operacao_e_por_pi() {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let m = manifesto("rc5");
    let ok =
        decide(&reg("POST", &["v1", "payments"], Corpo::Vazio), &ferr(&["Bank.Pay"], Papel::Principal), &k, &pi, &m);
    assert!(matches!(ok, Decisao::Permitida(ref d) if d.operacao() == Some("bank.payment.create")));
    // X1 no fio: Bank.Read pedindo um estorno
    let x1 =
        decide(&reg("POST", &["v1", "refunds"], Corpo::Vazio), &ferr(&["Bank.Read"], Papel::Principal), &k, &pi, &m);
    assert!(matches!(x1, Decisao::Recusada(_)));
    // consulta administrativa a uma operação que altera
    let adm = decide(&reg("POST", &["v1", "payments"], Corpo::Vazio), &ferr(&["Bank.Pay"], Papel::Status), &k, &pi, &m);
    assert!(matches!(adm, Decisao::Recusada(_)));
    // operação fora do catálogo; outra origem (X3); ligação desconhecida
    assert!(matches!(
        decide(&reg("POST", &["v1", "admin"], Corpo::Vazio), &ferr(&["Bank.Pay"], Papel::Principal), &k, &pi, &m),
        Decisao::Recusada(_)
    ));
    let outra = Registro::novo(
        Origem::le("https://evil.invalid:443").unwrap(),
        "POST",
        vec!["v1".into(), "payments".into()],
        vec![],
        vec![],
        Corpo::Vazio,
    )
    .unwrap();
    assert!(matches!(decide(&outra, &ferr(&["Bank.Pay"], Papel::Principal), &k, &pi, &m), Decisao::Recusada(_)));
    let nl = Emissor::Ferramenta { ligacao: "nada".into(), efeitos: vec!["Bank.Pay".into()], papel: Papel::Principal };
    assert!(matches!(decide(&reg("POST", &["v1", "payments"], Corpo::Vazio), &nl, &k, &pi, &m), Decisao::Recusada(_)));
    // canal de inferência: autoridade própria, só a origem do contrato
    let inf = Emissor::Inferencia { contrato: "scripted:roteiro/local@rc1".into() };
    let mreg = Registro::novo(
        Origem::le("https://modelo.invalid:443").unwrap(),
        "POST",
        vec!["v1".into()],
        vec![],
        vec![],
        Corpo::Vazio,
    )
    .unwrap();
    assert!(matches!(decide(&mreg, &inf, &k, &pi, &m), Decisao::Permitida(ref d) if d.operacao().is_none()));
    assert!(matches!(decide(&reg("POST", &["v1"], Corpo::Vazio), &inf, &k, &pi, &m), Decisao::Recusada(_)));
    let inf2 = Emissor::Inferencia { contrato: "groq:x@1".into() };
    assert!(matches!(decide(&mreg, &inf2, &k, &pi, &m), Decisao::Recusada(_)));
}

#[test]
fn registro_canonico_recusa_o_ambiguo() {
    let o = || Origem::le("https://bank.invalid:443").unwrap();
    // X18: `.` e `..` como segmento decodificado
    assert!(Registro::novo(o(), "GET", vec!["v1".into(), "..".into()], vec![], vec![], Corpo::Vazio).is_err());
    assert!(Registro::novo(o(), "GET", vec!["".into()], vec![], vec![], Corpo::Vazio).is_err());
    // a credencial nunca entra no registro
    assert!(Registro::novo(
        o(),
        "GET",
        vec![],
        vec![],
        vec![("Authorization".into(), "Bearer x".into())],
        Corpo::Vazio
    )
    .is_err());
    // chaves repetidas
    assert!(Registro::novo(
        o(),
        "GET",
        vec![],
        vec![("a".into(), "1".into()), ("a".into(), "2".into())],
        vec![],
        Corpo::Vazio
    )
    .is_err());
    assert!(Registro::novo(
        o(),
        "GET",
        vec![],
        vec![],
        vec![("Accept".into(), "x".into()), ("accept".into(), "y".into())],
        Corpo::Vazio
    )
    .is_err());
    assert!(Registro::novo(
        o(),
        "POST",
        vec![],
        vec![],
        vec![],
        Corpo::Form(vec![("a".into(), "1".into()), ("a".into(), "2".into())])
    )
    .is_err());
    assert!(Registro::novo(o(), "POST", vec![], vec![], vec![], Corpo::Json(canonico::Valor::Lista(vec![]))).is_err());
    assert!(Registro::novo(o(), "TRACE", vec![], vec![], vec![], Corpo::Vazio).is_err());
    assert!(Origem::le("https://Bank.invalid:443").is_err());
    assert!(Origem::le("https://bank.invalid:0").is_err());
    assert!(Origem::le("ftp://bank.invalid:21").is_err());
}

/// O resíduo de escopo decidido na requisição (X19): Π(Pay.Charge) só em reais.
#[test]
fn residuo_por_requisicao_no_matcher() {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let m = manifesto("agent01");
    let st = |corpo: Corpo| {
        Registro::novo(
            Origem::le("https://api.stripe.com:443").unwrap(),
            "POST",
            vec!["v1".into(), "payment_intents".into()],
            vec![],
            vec![],
            corpo,
        )
        .unwrap()
    };
    let e =
        Emissor::Ferramenta { ligacao: "stripe".into(), efeitos: vec!["Pay.Charge".into()], papel: Papel::Principal };
    let brl = st(Corpo::Form(vec![("currency".into(), "brl".into()), ("amount".into(), "100".into())]));
    assert!(matches!(decide(&brl, &e, &k, &pi, &m), Decisao::Permitida(_)));
    let usd = st(Corpo::Form(vec![("currency".into(), "usd".into())]));
    assert!(matches!(decide(&usd, &e, &k, &pi, &m), Decisao::Recusada(_)));
    assert!(matches!(decide(&st(Corpo::Vazio), &e, &k, &pi, &m), Decisao::Recusada(_)));
    let json =
        st(Corpo::Json(canonico::Valor::Objeto(vec![("currency".into(), canonico::Valor::Texto("brl".into()))])));
    assert!(matches!(decide(&json, &e, &k, &pi, &m), Decisao::Permitida(_)));
}

/// O prefixo da ligação: no GitHub, só o repositório do manifesto.
#[test]
fn prefixo_da_ligacao_confina_o_repositorio() {
    let (_, k) = k_ref();
    let (_, pi) = pi_ref();
    let m = manifesto("github");
    let gh = |dono: &str| {
        Registro::novo(
            Origem::le("https://api.github.com:443").unwrap(),
            "POST",
            vec!["repos".into(), dono.into(), "aletheia-sandbox".into(), "issues".into()],
            vec![],
            vec![],
            Corpo::Vazio,
        )
        .unwrap()
    };
    let e =
        Emissor::Ferramenta { ligacao: "github".into(), efeitos: vec!["Repo.Write".into()], papel: Papel::Principal };
    assert!(matches!(decide(&gh("Antoniorjr4"), &e, &k, &pi, &m), Decisao::Permitida(_)));
    assert!(matches!(decide(&gh("outro"), &e, &k, &pi, &m), Decisao::Recusada(_)));
}

// ---------------------------------------------------------------- achados da revisão independente

/// Achado 1 (ALTA): a recuperação consulta `status` por chave mesmo com `.find`; a rota tem de ser
/// julgada.
#[test]
fn revisao_1_status_julgado_mesmo_com_busca() {
    let src = std::fs::read_to_string(format!("{RAIZ}/examples/rc8/triage.ath")).unwrap().replace(
        "  auth = secret(\"GH_TOKEN\")\n",
        "  auth = secret(\"GH_TOKEN\")\n  status = \"GET /qualquer/coisa/fora/do/catalogo\"\n",
    );
    let j = julga(&modulo(&src), &k_ref().1, &pi_ref().1, &manifesto("github"));
    assert!(!j.certificado());
    assert!(matches!(emissao(&j, "comment", &Papel::Status).resultado, Err(Motivo::ResolucaoAusente)));
    assert!(emissao(&j, "comment", &Papel::Busca).resultado.is_ok());
}

/// Achado 2 (ALTA): `%2F` decodificado não forma segmento.
#[test]
fn revisao_2_segmento_com_barra_recusado() {
    let o = || Origem::le("https://api.stripe.com:443").unwrap();
    let s = |x: &str| vec!["v1".to_string(), "customers".to_string(), x.to_string()];
    for x in ["x/../../v1/refunds", "a\\b", "a\u{0}b", "a\nb"] {
        assert!(Registro::novo(o(), "GET", s(x), vec![], vec![], Corpo::Vazio).is_err(), "{x:?}");
    }
    assert!(Registro::novo(o(), "GET", s("cus_1%"), vec![], vec![], Corpo::Vazio).is_ok());
}

/// Achado 4: uma leitura nunca desfaz.
#[test]
fn revisao_4_desfazedor_so_de_leitura_recusado() {
    let r = Catalogo::le(&bytes(&json!({"fmt": "aletheia/cee/K/v1", "operacoes": [
        op("pagar", "POST", "/p", "alter", "por:ler"),
        op("ler", "GET", "/p", "observe", "sem-efeito"),
    ]})));
    assert!(r.is_err());
}

/// Achados 5 e 8: corpo JSON com chave repetida é recusado; só texto satisfaz escopo.
#[test]
fn revisao_5_8_corpo_json() {
    use canonico::Valor;
    let o = || Origem::le("https://api.stripe.com:443").unwrap();
    let dup = Valor::Objeto(vec![
        ("currency".into(), Valor::Texto("usd".into())),
        ("currency".into(), Valor::Texto("brl".into())),
    ]);
    assert!(Registro::novo(o(), "POST", vec!["v1".into()], vec![], vec![], Corpo::Json(dup)).is_err());
    let tipado = Valor::Objeto(vec![
        ("a".into(), Valor::Int(1)),
        ("b".into(), Valor::Bool(true)),
        ("c".into(), Valor::Texto("1".into())),
    ]);
    let r = Registro::novo(o(), "POST", vec!["v1".into()], vec![], vec![], Corpo::Json(tipado)).unwrap();
    assert_eq!(r.campos().into_iter().collect::<Vec<_>>(), vec![(Campo::Corpo("c".into()), "1".to_string())]);
}

/// Achados 6 e 10: entrada malformada do operador é recusada, não ignorada.
#[test]
fn revisao_6_10_entrada_malformada() {
    let (k, pi, sk, d) = base();
    let mut d2 = d.clone();
    d2["ligacoes"]["stripe"]["credencial"] = json!(true);
    assert!(matches!(
        Manifesto::abre(&envelope(ROTULO_MANIFESTO, &d2, &sk), &publica(&sk), &k, &pi, AGORA),
        Err(RecusaManifesto::Formato(_))
    ));
    for h in ["https://-.invalid:443", "https://a..b:443", "https://.:443", "https://a-.b:443"] {
        assert!(Origem::le(h).is_err(), "{h}");
    }
    assert!(Revogacao::abre(&revogacao(&sk, 1, "zz", &[], 0), &publica(&sk)).is_err());
    assert!(Revogacao::abre(&revogacao(&sk, 1, ELO_ZERO, &["abc"], 0), &publica(&sk)).is_err());
}

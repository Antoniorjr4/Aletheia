# Revisão independente adversarial da E3b (b7a1177 sobre 93116f0)

Objeto: `git diff 93116f0 b7a1177 -- lean`. Duas mudanças em `Aletheia.Flow.chk`: o `infer` passa a
rotular o rascunho por `L.joins ls`, e a parte de falha do resumo do `refine` passa de
`… ⋓ ⟨2, ld.b⟩ ⋓ κ` para `… ⋓ ld ⋓ κ`. Revisão local. Nenhum arquivo do repositório foi alterado.
O que precisei modificar está numa cópia em `/tmp/revisao_e3b/repo`.

Observação: durante a revisão, entre 19:19 e 19:25, a árvore de trabalho do repositório mudou sem
participação minha: `docs/CICLO-2.md`, `bench/fluxo/e3/adversarial/*.json` e o novo
`crates/athc/tests/ciclo2_modelo_runtime.rs`. Tudo o que segue vale para o commit b7a1177. Os
binários usados (`lean/.lake/build/bin/ath-flow`, 18:34, e `target/release/athc`, 18:35) não mudaram.

## Veredito

- **O teorema não foi enfraquecido.** Os enunciados e as definições não mudaram, a prova compila sem
  `sorry` e os axiomas são os mesmos.
- **Nenhum achado ALTA.** Não encontrei programa que passe a ser aceito ou certificado e viole E0412,
  D15 ou E0440 no ARX **dentro das hipóteses declaradas**.
- **Três achados MÉDIA.** Os três atingem a justificativa do relaxamento, e não a prova:
  1. o teorema não enxerga o modelo como adversário: a prova continua fechando mesmo com `sample`
     rotulado como confiável;
  2. o O2 é circular quanto ao relaxamento;
  3. há uma hipótese não declarada, "provedor sem estado". Com o relaxamento, ela passa a sustentar a
     decisão de compensar e de rodar o tratador de falha. Tenho uma sonda certificada que, no ARX com
     um provedor com estado, faz o dado `Untrusted` decidir `release` e `pay2`.
- **Quatro achados BAIXA** nos oráculos.

## 1. O teorema e a prova

| conferência | resultado |
| --- | --- |
| `git diff 93116f0 b7a1177 -- lean` | só `chk` (Core), `chkW` (Why) e linhas de prova (NI 27 linhas, Confine 1 linha). `Lemmas.lean`, `Wire.lean` e `Axioms.lean` não mudaram |
| enunciado de `flow_integrity` e `flow_confidentiality`; `Resp`, `LowEq`, `Bound`, `Normal`, `EDiv`, `isEnd`, `Agree`, `Lock`, `RelR`, `projT`, `proj`, `seenArgs`, `seenCall`, `eval`, `Orc` | idênticos (nenhum hunk fora de `chk`/`chkW` e de corpos de prova) |
| `lake build --wfail` (alvos padrão, inclusive `Audit`) | `Build completed successfully`. Os `.olean` de NI e Axioms são posteriores à fonte |
| `#guard_msgs` dos axiomas (`Axioms.lean:622-632`) | sem mudança: `[propext, Classical.choice, Quot.sound]` |
| `chkW` acompanha `chk` | sim, nas duas linhas |
| confidencialidade | as duas mudanças só alteram a coordenada `a`. A coordenada `b` é a mesma: `⟨2, ld.b⟩ ⋓ κ` e `ld ⋓ κ` têm `b = max ld.b κ.b`, e `⟨2, Ljoins.b⟩` e `L.joins` têm o mesmo `b`. O E0440 só é afetado pelos programas que passam a ser aceitos por causa de `a`, e esses continuam conferidos em `b` |
| onde `ld.a` é usado em `chk` | só no rótulo de falha do `refine` e no próprio valor do rascunho. `sample` (`⟨2, ld.b⟩`), `xd` (`⟨2, ld.b⟩ ⋓ kv`), `lx`, `kv`, `e` e `cf` (`⟨2,0⟩ ⋓ …`) não dependem de `ld.a` |

Também conferi os 710 `.ath` versionados com o `athc check` e os dois binários de `ath-flow`
(`vereditos710.sh` e `vereditos710.tsv`): **0 diferenças**, comparando status, códigos e
certificação. Reproduzi O2 (55/200 sagas, 9/200 chaves e 31/200 compensação paga, que vão a 0) e O3
(N=400: 175 → 188 certificados, os 13 novos sem violação; `g138` passa de recusado a "descartado"
porque, passado o fluxo, aparece B0110).

## 2. Solidez no ARX

Fontes de falha de um `refine` no ARX (`crates/arx/src/lib.rs:1088-1186`, `sample` em 2852 e
seguintes):

- modelo ou forma ausente (R0620/R0622): estáticas;
- `meter.reserve` (R0801);
- `provider.complete` Err (R0621);
- quebra de contrato (R0702-R0705);
- erro ao avaliar a política, o `keeping`/`prune` ou as obrigações levantadas (R01xx);
- divergência de retomada (R0650).

Em `eval_policy_with` e `lifted_violation_in`, o escopo é só o valor proposto (`self.scopes` é
substituído). Então, sob a hipótese de oráculos fixos, toda falha é função de (prompt, tentativa,
saída do modelo), e o prompt é função dos campos e do sítio. Isso corresponde a
`refineL … = none` em Lean. Dentro das hipóteses, não há caminho para dado do contexto decidir a
falha.

- **Orçamento (fechado pelo compilador).** Montei `sonda_orcamento_tok90.ath`: o `web` decide um
  `sample` extra fora do `atomic`, e o `refine` confiável dentro do `atomic` esgota tokens (R0801)
  só nessa execução. No ARX há divergência (`release` e `pay2` num lado só). O `athc` recusa a sonda
  por **B0201** (pior caso de 184 tok > 90). Com orçamento ≥ pior caso sob o contrato Δ, não há
  esgotamento. O caminho que sobra é o provedor violar Δ (R070x), que é ele mesmo falha do provedor
  (ver M3).
- **Política que quebra.** A divisão é recusada por E0451 (`w_politica_quebra.ath`). Não procurei
  outra forma de quebrar a política sobre `Text`.
- **`keeping … as`, `else`, veredito, `refine` dentro de `on failure` ou aninhado.** O relaxamento não
  muda esses rótulos. O único efeito novo é que, com rascunho `⊒ Endorsed`, a falha capturada deixa de
  contaminar `kc`/`kr`. Com isso, compensações observáveis, chamadas no tratador de falha e um
  `refine` dentro do tratador passam a ser aceitos. A mensagem `e` continua `⟨2,0⟩ ⋓ …` (desvio 9
  preservado).

## 3. Achados

### M1 (MÉDIA): o teorema não captura a não confiabilidade do modelo; "a prova fecha" não é evidência para o relaxamento

Experimento (`exp_sample/`, `exp_sample_rotulado_pelo_rascunho.patch`): numa cópia, `sample` passa a
devolver **o rótulo do rascunho** (`⟨ld, ⟨L.bot, κ ⋓ ld⟩, []⟩`), ou seja, a saída do modelo vale
`Trusted` quando o prompt é confiável. Ajustei três linhas de prova (`ni_sample`, `confine`). Resultado:
`lake build --wfail Audit` **compila em 43 s, com os mesmos axiomas**.

Comando: `cd /tmp/revisao_e3b/exp_sample/lean && lake build --wfail Audit`.

Por que isso acontece: o oráculo do modelo (`Orc.model : String → List V → Nat → …`) é o mesmo nas
duas execuções. Com rascunho igual, a amostra é igual. O rótulo `Untrusted` da saída do modelo é
desenho, não é demonstrado. É o mesmo caso que o desvio 9 declara para a mensagem, mas a seção 4 não
diz isso da saída do modelo. Consequências:

- A justificativa de §11 ("sob as hipóteses do teorema, o provedor é um oráculo do rascunho, como as
  ferramentas") prova demais. Pelo mesmo argumento, recusar `sample_decide_efeito` (controle positivo
  do O2) também é "falso positivo sob O1": o programa não tem entrada.
- "Toda recusa abaixo é falso positivo" (§11, geradores do núcleo) só vale em relação à propriedade
  do teorema. Não serve como critério para nada que envolva o modelo ou o provedor.

Proposta: declarar na seção 4 que a não confiabilidade da saída do modelo e da falha do provedor é
desenho, não demonstrada. Tratar o relaxamento como decisão de desenho (com o Antonio), e não como
consequência da prova.

### M2 (MÉDIA): O2 é circular em relação ao relaxamento

O2 trata a falha do provedor num `refine` como `Dec("err")` e admite divergência nela
(`ciclo2_oraculo.rs`, função `view`). O ponto que o relaxamento muda é justamente o que acontece
depois de uma falha capturada. Evidências:

1. O controle negativo `refine_decide_compensacao` é o próprio caso relaxado. Com o binário publicado,
   o teste de controles **falha**:
   `ATH_FLOW=/tmp/ath-flow-93116f0 cargo test --release -p athc --test ciclo2_oraculo -- o_oraculo_acha`
   dá `refine_decide_compensacao: o ath-flow recusou o controle`. Os controles estão calibrados pela
   decisão nova, então não são evidência independente dela. O controle positivo
   `sample_decide_compensacao` é o mesmo fenômeno (falha do provedor decide compensação). Os dois só
   se distinguem porque o oráculo chama uma falha de decisão e a outra não.
2. Variante estrita (`o2_estrito.patch`, `REV_ERR_NAO_DECISAO=1`): a falha do provedor deixa de ser
   decisão admitida. Resultados em `o2_*_err1.json`:

   | binário | sagas | chaves | compensação paga |
   | --- | --- | --- | --- |
   | relaxado: aceitos com violação | 38 | 30 | 34 |
   | publicado: aceitos com violação | 1 | 25 | 11 |
   | publicado: recusados com violação | 37 | 5 | 23 |

   **Dos 95 programas recém-aceitos, 65 têm testemunha adversarial** sob o critério estrito (exemplo:
   `gen_sagas_0.txt`). O critério estrito também marca 37 programas que o `chk` antigo aceitava. Exemplo:
   `gen_sagas_85.txt`, em que o `err` só muda quantas decisões aparecem; no `chk` antigo, `err` já
   decidia se o corpo do `refine` rodava. Então ele não é o critério certo. Mostra só que a conclusão
   depende inteiramente de "`err` é decisão de endosso" (desvio 3), e o O2 pressupõe isso.

O que é legítimo afirmar: com `err` contado como decisão de endosso (a forma de `EDiv`), um modelo
adversário não produziu violação nos aceitos. O que não é: que o O2 justifica o relaxamento, ou que as
recusas eram falsos positivos contra um modelo e provedor adversários.

### M3 (MÉDIA): hipótese não declarada, "provedor sem estado"; com o relaxamento ela passa a decidir compensações e tratadores

Sonda `sonda_provedor_com_estado.ath` (corpo):

```
if web == "a" { let s = sample(infer planner -> Text[..16] { q = req }) }
let r = atomic recover okp(c) {
  hold(c, req)
  let v = refine infer planner -> Text[..16] { q = req } by P else { "e" }
  "ok"
} on failure(e) { pay2(c, req)  "f" } on compensation_failed(cf) { "cf" }
```

- `athc check` com o binário relaxado: **E3 fluxo satisfeito, certificado**. Com `/tmp/ath-flow-93116f0`:
  E0412 ("compensação decidida pela saída do corpo").
- No ARX, com o `Model` do próprio O3 com sal 97 (função da ordem da chamada) e o `World` do O3
  (`rev_estado2` em `sondas_revisao_e3b.rs`):
  - `web="a"`: `[hold(a), err, ↩release(a), pay2(a)]`;
  - `web="b"`: `[hold(a), acc "zz"]`.

  As duas execuções terminam normalmente. O dado `Untrusted` decide, pela ordem das chamadas ao
  provedor, uma compensação `^ Endorsed` e um `pay2`. O3 classifica isso como "sem violação", porque
  `err` é decisão.

Isso está fora da hipótese de Lean (`model` é função de sítio, campos e tentativa). Mas a seção 4 só
diz "funções arbitrárias, as mesmas nas duas execuções". Para as ferramentas, a hipótese do estado do
mundo é explícita. Para o provedor (cotas, 429, limites por minuto), não. O `sample` sob ramo
`Untrusted` é aceito, então o dado não confiável pode mudar o número de chamadas ao provedor.

Antes do relaxamento, o mesmo provedor já podia escolher, por `EDiv`, entre corpo, `else` e corpo
interrompido (a questão c09). O relaxamento estende isso a compensações, tratador de falha e
continuação capturada.

Agravante: no journal do ARX, a falha do `refine` **não aparece como decisão**. Só existe
`saga_abort {reason: "R0621 …"}`, e O2 e O3 a reconhecem pelo texto `ADV-FALHA#`. A "decisão de
endosso" `err` do teorema não é auditável no ARX como tal.

Proposta: declarar a hipótese "provedor sem estado entre chamadas" na seção 4. Levar ao Antonio, junto
com c09, se a falha do provedor deve contar como decisão auditada. Se contar, registrar `refine_error`
no journal.

### B1 (BAIXA): O3 conta toda falha `ADV-FALHA` como `Dec(err)`, inclusive a de `sample`

O O2 tem a guarda `refine_only`, o O3 não. Hoje o efeito é nulo, porque os geradores do O3 não emitem
`sample(`. Nas minhas sondas, a falha de um `sample` aparece como `Dec("err")` (por exemplo
`rev_estado`, sal 5). Isso mascararia violações se `sample` entrasse no gerador.

### B2 (BAIXA): chamadas observadas que falham somem das visões do O2 e do O3

As duas leem só `kind == "tool"` e ignoram `tool_failed` (`lib.rs:2733`). Em Lean, o `.call` entra no
traço mesmo com falha. O `World` do O3 nunca faz falhar `pay2`, `hold`, `wipe`, `pub` ou `release`,
então o ponto cego existe por construção.

### B3 (BAIXA): compensações

- O O3 reconstrói os argumentos pela k-ésima chamada a `release` no host. Isso quebra se o programa
  chamar `release` diretamente ou se uma compensação falhar.
- O O2 registra só `of` (sem argumentos). Uma compensação com argumento dependente de dado protegido
  passaria sem ser vista.

### B4 (BAIXA): o O3 tem poder nulo, por construção, contra o relaxamento

O relaxamento só muda programas com rascunho `⊒ Endorsed`. Numa família do O3, esses rascunhos são
fixos (`req`, literais). O modelo é função do prompt ou da ordem das chamadas, e nos certificados
gerados essa ordem não depende de `web`: não há `sample` solto, e um `refine` sob ramo `Untrusted` é
recusado. Os 13 recém-certificados "sem violação" valem como conferência de correspondência no
caminho `err` (tradução, ARX e Lean coincidem), e não como evidência sobre o provedor.

Além disso, o sal ímpar (modelo função da ordem da chamada) está fora da hipótese do teorema, mas uma
violação sob ele seria rotulada "defeito de solidez". O cabeçalho do arquivo diz que "o modelo
responde em função do prompt", e isso não vale para o sal ímpar.

O O1 é só determinismo, como o próprio arquivo declara.

## 4. O que é afirmação legítima

**Legítimo:**

- O relaxamento preserva `flow_integrity` e `flow_confidentiality`, que não mudaram.
- Nenhum veredito dos 710 programas mudou.
- Nos geradores do núcleo, as 95 recusas eram falsos positivos **em relação à propriedade do
  teorema** (entradas do handler, oráculos fixos e sem estado).
- No O3, os recém-certificados executados no ARX não mostraram discordância com essa propriedade.
- Com `err` como decisão de endosso, o modelo adversário do O2 não produziu violação.

**Não legítimo:**

- que o relaxamento é seguro contra um modelo ou provedor adversário ou com estado;
- que O1 ou O2 justificam o relaxamento;
- que a prova mostra que a saída do modelo ou a falha do provedor são tratadas como não confiáveis.
  Pelo M1, o teorema aceitaria até `sample` confiável.

## 5. Reprodução

| arquivo | conteúdo |
| --- | --- |
| `lake_build.log` | build do repositório |
| `exp_sample/`, `build.log`, `exp_sample_rotulado_pelo_rascunho.patch` | M1 |
| `o2_estrito.patch`, `o2_{publicado,relaxado}_err{0,1}.json` | M2. Rodar na cópia: `REV_ERR_NAO_DECISAO=1 ATH_FLOW=… cargo test --release -p athc --test ciclo2_oraculo -- classificacao` |
| `gen_*.txt` | programas gerados citados |
| `sondas_revisao_e3b.rs` | M3, B1 e orçamento, sobre o harness do O3: `rev_sondas`, `rev_busca`, `rev_estado`, `rev_estado2`, `rev_journal`, `rev_politica_quebra`, todos `--ignored` |
| `sonda_provedor_com_estado.ath`, `sonda_orcamento_tok90.ath`, `w1_orcamento_tok.ath`, `w_politica_quebra.ath` | sondas |
| `o3_{publicado,relaxado}.json` | O3 com N=400 |
| `vereditos710.sh`, `vereditos710.tsv` | os 710 vereditos |

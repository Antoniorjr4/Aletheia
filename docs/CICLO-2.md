# Ciclo 2: verificador de fluxo provado (pré-registro, 28/11/2026)

Autorizado pelo Antonio em 28/11/2026, 14:23. Gasto adicional com API: **US$ 0,00**. Nenhum merge.
Este documento foi versionado **antes** de qualquer código do ciclo. Mudanças posteriores nele
são desvios e ficam registradas na seção 9, com data.

O Ciclo 1, a régua dele e os resultados (M3, M4, M10, M11, P3, P3b) não mudam.

## 1. Objeto

Fazer com que a decisão do compilador sobre E0412, D15 e E0440 seja tomada por uma função **provada
em Lean**, e não por uma reimplementação dela.

O Ciclo 1 deixou duas lacunas, apontadas pelo Antonio na autorização:

1. **zero violações encontradas não é ausência de violações.** Dez mil testes não estabelecem
   solidez universal;
2. **a prova precisa ser da semântica que o compilador aceita.** As provas atuais (T3,
   `no_toxic_flow`) são do núcleo λ_Ath ou de um modelo abstrato. O checker de superfície
   (`check.rs`), que decide se um programa compila, não tem prova nem teste de correspondência.

A arquitetura deste ciclo ataca as duas.

## 2. Arquitetura

```
programa .ath ──parser──▶ AST (Rust) ──serializador──▶ termo do fragmento F (JSON)
                                                             │
                                  ┌──────────────────────────┘
                                  ▼
          ath-flow (Lean compilado): chk : Prog → Veredito    ◀── a MESMA definição
                                  │                                  sobre a qual o
                                  ▼                                  teorema é provado
                     athc: E0412 / D15 / E0440 = veredito de chk
```

- **Em Lean** (`lean/Aletheia/Flow/`): a sintaxe do fragmento F da superfície; uma semântica
  operacional de F que espelha o ARX (ordem de avaliação, `return`, erro, `atomic` com
  compensações e sonda, `refine` com tentativas e `keeping`, tratador de timeout); a função de
  verificação `chk`; e os teoremas.
- **O executável `ath-flow`** é a função `chk` compilada pelo próprio Lean. O `athc` não
  reimplementa a regra: chama o executável e usa o veredito.
- **Fora de F**, o `athc` mantém o checker atual e marca o programa como **fluxo não
  certificado**. A garantia deste ciclo só vale para programas certificados.

## 3. O que será provado

Para todo programa `p` de F com `chk p = ok`, para todos os oráculos admissíveis (seção 4):

- **Integridade (E0412 e D15).** Duas execuções que terminam normalmente, a partir de entradas
  iguais em tudo o que é `⊒ Endorsed`, têm a mesma sequência de eventos observáveis, ou a mesma
  sequência até uma decisão de endosso e divergem nela. Observáveis: chamadas a ferramentas
  irrevogáveis, e chamadas a ferramentas com parâmetro `^ Endorsed`, com os argumentos desses
  parâmetros. Compensações de saga contam como chamadas.
- **Confidencialidade (E0440), para cada nível de observação `o ∈ {Public, Internal}`.** Duas
  execuções que terminam normalmente, a partir de entradas iguais em tudo o que é `⊑ o`, têm a
  mesma sequência de chamadas a ferramentas com parâmetro de nível `⊑ o`, com os argumentos desses
  parâmetros. Sem exceção para endosso: a política não desclassifica.

Sem `sorry` e sem axioma além de `propext`, `Quot.sound` e `Classical.choice`, fixados no alvo de
auditoria.

## 4. Hipóteses do teorema, escritas no enunciado

| hipótese | forma no teorema |
| --- | --- |
| terminação insensível | só se comparam execuções que terminam normalmente; uma falha não capturada é canal de terminação |
| estado do mundo | o oráculo de cada ferramenta é uma função dos argumentos; o que o programa escreveu no mundo não alimenta leituras posteriores |
| rótulos explícitos de retorno (`^ Trusted`, `^ Public`, `^ Internal`) | o oráculo respeita a declaração: o resultado só depende dos argumentos de nível compatível com ela. A decisão de `DECISAO-ROTULOS.md` continua pendente; com o teto, esta hipótese deixa de ser necessária |
| oráculos | ferramentas, modelo, provedor e políticas são funções arbitrárias, as mesmas nas duas execuções; a fotografia `s` é a mesma nas duas |
| falha de transporte | **escolha inicial: estrita**, a falha de uma chamada pode depender de todos os argumentos. Se a precisão no corpus ficar ruim, a hipótese mais fraca vai ao Antonio com a medição, como prevê a fase 2 |

## 5. O que continua sem prova, e como será conferido

A lacuna entre a prova e o comportamento real não desaparece. Ela diminui para três peças, e as
três ficam escritas no resultado:

| peça | por que não é provada | conferência |
| --- | --- | --- |
| serializador Rust → termo de F | escrito em Rust, fora do Lean | a semântica de F é executável (`ath-flow run`): o mesmo termo serializado roda no Lean, no ARX e no Python, e os três precisam produzir a mesma sequência observável, sobre o corpus e sobre programas gerados |
| semântica de F × ARX e Python | os runtimes não estão em Lean | o mesmo teste diferencial, com oráculos adversariais nos hosts de teste |
| leitor de JSON no `ath-flow` | código Lean executável, não verificado | pequeno; testes de ida e volta |

**Testes não estabelecem solidez.** Zero discordâncias nessas conferências não prova que a
correspondência vale para todo programa. O resultado vai dizer exatamente isto: o teorema vale
para o termo que o `ath-flow` recebe; a correspondência entre esse termo e o que os runtimes
executam é testada, não demonstrada.

## 6. Critérios de conclusão

Todos:

1. os teoremas da seção 3, sem `sorry`, com os axiomas auditados;
2. o `athc` decide E0412, D15 e E0440 pelo `ath-flow` em todo programa de F; nenhum caminho
   reimplementa `chk`;
3. as 21 violações abertas do Ciclo 1 (categorias 1 e 2 de `CLASSIFICACAO-FLUXO.md`) recusadas,
   ou fora de F e marcadas como não certificadas;
4. precisão publicada: o veredito de cada programa do corpus antes e depois, com justificativa
   para cada mudança, e a cobertura de F no corpus real;
5. correspondência testada: Lean × ARX × Python com a mesma sequência observável, sobre o corpus de
   F e sobre programas gerados com oráculos adversariais;
6. duas revisões independentes adversariais seguidas sem classe nova de violação **dentro de F**,
   ou sem discordância de correspondência;
7. histórico intacto: nenhum benchmark refeito, nenhum resultado anterior alterado.

O critério 1 é o que muda a natureza da garantia. Os critérios 5 e 6 continuam necessários, porque
cobrem o que fica fora da prova.

## 7. Etapas

| etapa | conteúdo | saída verificável |
| --- | --- | --- |
| E1 | F₁: `let`, sequência, `if`, `&&`/`\|\|`, `match`, primitivas puras, listas, `for`, `all`/`any`/`sum`, `return`, chamadas sem chave, `infer`/`sample`/`refine` (com `else` e `keeping`), `commit`, `atomic` (sonda, tratadores, compensações), `await`, divisão | semântica, `chk` e teoremas em Lean; `ath-flow`; cobertura medida |
| E2 | F₂: chamadas com chave, `mint`, tratador `timeout_unknown`, `reconcile`, `transfer` | idem |
| E3 | integração no `athc`; corpus antes e depois | critérios 2, 3, 4 |
| E4 | correspondência e gerador | critério 5 |
| E5 | revisões independentes | critério 6 |

Fora do escopo, em qualquer etapa: `s.authorizes` e concessões (estado entre chamadas),
`bind`/MCP como fonte de rótulo dinâmico, desclassificação, e qualquer coisa de autoria ou
manutenção.

## 8. Ponto de parada

Se a prova de E1 não fechar, o ciclo para e publica o que foi provado, o que não foi e por quê.
Não há troca da prova por mais testes.

## 9. Desvios

Registrados em 28/11/2026, durante a etapa E1. Nenhum enfraquece um critério da seção 6; os cinco
primeiros tornam o verificador **mais estrito** do que o desenho de `VERIFICADOR-FLUXO.md`, porque a
prova mostrou que o desenho deixava fugas.

1. **`requires` decide se a chamada acontece.** Um contrato que lê um argumento não confiável decide
   a ocorrência de uma ferramenta irrevogável. O verificador passa a conferir a ocorrência sob
   `κ ⊕ argumentos` quando a ferramenta tem `requires` (`occ` em `Core.lean`). Não estava na
   especificação nem no checker atual.
2. **Compensações.** A ocorrência de cada compensação depende de qual saída o corpo do `atomic`
   tomou, inclusive `return`. O compensador é conferido no sítio e sob `κ ⊕ dec(corpo)`; a decisão
   de recuperação inclui os argumentos e o contexto de todos os sítios compensáveis. A
   especificação não tratava compensações como chamadas observáveis.
3. **Desfecho do `refine`.** A falha do provedor e o rascunho que não é rascunho viram desfecho da
   decisão de endosso (`Dec.err`), ao lado de aceito e esgotado. Sem isso, a falha de um lado e o
   sucesso do outro quebram a não-interferência dentro de `atomic`.
4. **`return` × falha.** Quando uma execução sai por `return` e a outra falha, a prova exige que a
   dependência do `return` não seja visível. O invariante foi fortalecido e vale para todas as
   construções.
5. **Parâmetro de integridade declarado** só é observado com argumento `⊒ Endorsed`
   (`l.a ≤ 1` em `siteOk`), mesmo que a declaração permita mais.
6. **Hipótese de tempo (nova).** O número de sondagens de um `await` não depende de dado protegido
   (`Orc.polls`). No ARX ele depende do relógio e das latências; o canal de tempo fica fora, como o
   de terminação.
7. **Forma da hipótese dos rótulos explícitos (`Resp`).** Uma ferramenta que declara o rótulo de
   retorno numa dimensão devolve o mesmo valor para argumentos que coincidem nos parâmetros com
   rótulo declarado naquela dimensão. O resultado recebe a declaração junto com esses argumentos
   (`retLab`), o que é mais preciso que "vale como declarado".
8. **Rótulo do resultado do `refine`** inclui o contexto do veredito.

Registrados em 28/11/2026, durante a etapa E3:

9. **Mensagem de falha do provedor `Untrusted` no `chk`.** Na tradução, as sondas t22 e b04
   (`bench/ferramentas/DEFEITO.md`, corrigidas no Ciclo 1) voltavam a compilar: o `chk` dava a `e` e a
   `cf` o rótulo da decisão de falhar, e o checker de superfície dá `Untrusted`, porque a mensagem é
   texto do provedor. O `chk` passou a dar `⟨2, 0⟩ ⋓` o rótulo anterior (`Core.lean`, `atomic`).
   **Mais estrito**; a prova fechou sem mudar lemas. O teorema não protege a mensagem como entrada
   adversarial (pelo oráculo ela é função dos argumentos): a estrictez é de desenho, mantida, não
   demonstrada.
10. **`bind` entra em F.** O pré-registro exclui "`bind`/MCP como fonte de rótulo dinâmico". Na
    superfície, os rótulos de uma ferramenta ligada vêm da declaração `tool`, não do `bind`: o `bind`
    só implementa o oráculo. Um programa com `bind` é certificado se as ferramentas e o corpo estão em
    F; a hipótese do estado do mundo vale para a API como para qualquer ferramenta.
11. **Sem o `ath-flow`, nada é certificado.** O `athc` procura o binário (`ATH_FLOW`, ao lado do
    executável, ou `lean/.lake/build/bin`). Sem ele, decide o checker anterior e cada handler sai como
    "não certificado"; com `ATH_REQUIRE_FLOW=1`, a ausência é o erro E0491. No CI, os jobs `rust` e
    `tripod` exigem o binário. Os outros jobs constroem só o `athc` e decidem pelo checker anterior;
    os programas deles (corpus P2) não mudaram de veredito.
12. **`FlowMode::Legacy` nos testes diferenciais de runtime.** Eles conferem ARX × Python × Lean, não
    a decisão de fluxo. Um programa gerado recusado **só** pelo `ath-flow` é compilado com a decisão
    anterior para continuar exercitando os runtimes, como `compile_unbudgeted` já faz com o
    orçamento, e a recusa é registrada na saída (`E3/precisão`). O compilador nunca usa esse modo.
13. **Localização da recusa.** `chkW` (`Flow/Why.lean`) acompanha `chk` só para dizer onde e por quê.
    O `ath-flow` confere a cada execução que as duas concordam; se não, a mensagem sai sem
    localização e o veredito continua o de `chk`. A explicação (origem do dado, ramo) é copiada do
    checker anterior quando ele apontou o mesmo sítio com o mesmo código: só texto.

### Revisão independente da E1 (28/11, sobre 5d3aa5c)

| achado | gravidade | tratamento |
| --- | --- | --- |
| chamada compensável dentro da sonda `recover`: o ARX a registra no `atomic` externo e a compensa se ele falhar; o modelo a descartava. Contraexemplo de E0440 no runtime | ALTA | **corrigido**: o verificador recusa sonda com sítio compensável (fica fora de F). Com isso, o modelo e o ARX coincidem nesse ponto |
| `Resp` valia também para declarações que só rebaixam (`^ Untrusted`, `^ Secret`), o que obrigaria a ferramenta a ser constante | MÉDIA | **corrigido**: `Resp` só para declarações que sobem; as que rebaixam herdam todos os argumentos (`retLab`) |
| **orçamento**: no ARX, a reserva pode falhar conforme a latência acumulada das chamadas anteriores, e um tratador pode depender disso | MÉDIA | **aberto, hipótese nova**: o orçamento não se esgota em execução (o E6/B0201 garante o pior caso sob o contrato Δ, mas isso não está composto com o teorema). Declarada aqui |
| `awaitL 0` não avalia a condição; o ARX avalia ao menos uma vez | BAIXA | aberto; vai ao teste de correspondência (E4) |
| falha de monitor ou de latência (R0640, R0701) numa chamada compensável: o ARX registra a operação, o modelo não | BAIXA | aberto; E4. A garantia não muda: a decisão depende dos mesmos argumentos |
| a integridade tem dois níveis observáveis: `^ Trusted` contra `Endorsed` não está provado | BAIXA | declarado: o teorema protege `⊒ Endorsed`, como o pré-registro diz |
| o canal de terminação pode vazar mais de um bit (número de eventos antes de uma falha não capturada) | BAIXA | declarado: é o canal excluído pela hipótese de terminação |
| `sum` em `Int` no modelo, `i64` com volta no ARX; códigos de erro diferentes | BAIXA | E4 |
| precisão: `if` sobre dado não confiável dentro de `atomic`, mesmo com ramos que não falham, rebaixa o resto do corpo; credencial secreta numa chamada dentro de `atomic` rebaixa o resto (transporte estrito) | precisão | medir no corpus na E3 |

## 10. Estado em 28/11/2026

| etapa | estado |
| --- | --- |
| E1 | **provada** depois da revisão: `Aletheia.Flow.flow_integrity` e `flow_confidentiality` (`lean/Aletheia/Flow/NI.lean`), sem `sorry`, axiomas auditados. Refeita na E3 com o desvio 9. Uma revisão independente; o critério 6 pede duas seguidas sem classe nova |
| E2 | não iniciada: chamadas com chave, `mint`, `timeout_unknown`, `reconcile`, `transfer` e `s.authorizes` ficam fora de F |
| E3 | **feita** (seção 11): o `athc` decide E0412, D15 e E0440 pelo `ath-flow` em todo handler de F; corpus antes e depois versionado. Sem revisão independente ainda |
| E4 | não iniciada: a correspondência entre o modelo e o ARX não foi testada |
| E5 | não iniciada |

## 11. Resultado da E3 (28/11/2026)

**O que mudou.** `crates/ath-check/src/flow.rs` traduz cada handler para um termo de F, em forma
normal administrativa, e chama o `ath-flow` (`lean/FlowMain.lean`), que executa
`Aletheia.Flow.chk P false Γ L.bot e`, a definição dos teoremas. Nos handlers de F, os diagnósticos
E0412 (inclusive D15) e E0440 do checker anterior saem e entra o veredito do `ath-flow`. Nenhum
código em Rust decide fluxo. O `athc check` diz, por handler, `fluxo certificado`, `recusado` ou
`não certificado (motivo)`.

**Critério 2.** Cumprido para os handlers de F com o binário presente (desvio 11).

**Critério 3.** As 21 violações abertas do Ciclo 1: as 20 em F são recusadas pelo `ath-flow`, com o
código da garantia que violavam; tu01 usa chamada com chave, fica fora de F e sai como não
certificada (`crates/athc/tests/ciclo2_e3.rs`).

**Critério 4, corpus do repositório** (`bench/fluxo/e3/`, `mede.py`; todo `.ath` versionado, 703):

| conjunto | programas | compilam antes | compilam depois | handlers aceitos certificados |
| --- | --- | --- | --- | --- |
| P0, casos conhecidos | 519 | 313 | 294 | 293 de 294 |
| P2, corpus real | 184 | 74 | 74 | 59 de 73 |

- **P2 não mudou de veredito em nenhum programa.** Dos 74 que compilam, 59 têm todo handler
  certificado. Os 14 handlers não certificados usam chamada com chave (`pay`, `page`, `comment`:
  E2) ou concessões (`s.authorizes`).
- **P0:** 25 mudanças nas sondas registradas, todas justificadas em `bench/fluxo/e3/mudancas.json`
  (o teste `toda_mudanca_de_veredito_tem_justificativa` exige isso). 20 são as violações recusadas.
  5 passam a ser aceitas: `ctl_c09_in_else` e `c04b` (efeito no `else` de `refine`: o teorema admite
  divergência numa decisão de endosso; é a questão de desenho c09/R5, ainda com o Antonio) e
  `p04`, `p05`, `p06` (`infer` dentro de `atomic` não chama o provedor: recusa conservadora do
  checker anterior). Os registros antigos ficaram intactos; a E3 acrescentou a chave `ciclo2_e3`.
- Os casos de limitação continuam aceitos e agora saem **certificados**: w01, w02 (estado do mundo),
  a07 (terminação), c09 (desenho). "Certificado" vale sob as hipóteses do teorema; esses programas
  estão exatamente nos canais que as hipóteses excluem.

**Critério 4, precisão nos programas gerados** (`e3_precisao_do_ath_flow_nos_programas_gerados`,
200 por gerador, `bench/fluxo/e3/gerados.json`). Os geradores do núcleo não têm entrada não
confiável nem secreta: **toda recusa abaixo é falso positivo**.

| gerador | aceitos pelas duas decisões | recusados só pelo `ath-flow` | aceitos só pelo `ath-flow` |
| --- | --- | --- | --- |
| núcleo | 200 | 0 | 0 |
| sagas | 145 | **55** | 0 |
| chaves | 191 | 9 | 0 |
| compensação paga | 169 | 31 | 0 |

A causa é uma só: o `chk` rotula a falha do provedor num `refine` como `⟨2, ·⟩` (não confiável),
qualquer que seja o rascunho. Dentro de `atomic`, ela entra na decisão de compensar ("compensação
decidida pela saída do corpo") e no contexto do que vem depois de um `if` que contém um `refine`
("a decisão de endosso fica sob controle de dado não confiável"). Sob as hipóteses do teorema, o
provedor é um oráculo do rascunho, como as ferramentas; o rótulo preciso seria o do rascunho
junto com o contexto. Mudar isso é mudar a função provada no sentido menos estrito: vai como
proposta, com prova e revisão, e não foi feito na E3.

**O que continua sem prova**, como a seção 5 previu: a tradução (Rust), o leitor de JSON do
`ath-flow` e a correspondência do termo com o ARX e o Python. A correspondência **não foi testada**
ainda (E4). Testes não estabelecem solidez; zero discordância na E4 também não estabelecerá.

Até a E4, a afirmação correta é: num handler certificado, o teorema vale para o termo de F que o
`athc` entregou ao `ath-flow`.

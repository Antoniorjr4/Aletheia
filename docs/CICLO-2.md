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
| provedor sem estado (revisão do E3b, M3) | o oráculo do modelo é função do modelo, do rascunho e da tentativa (`Orc.model`): a resposta e a falha do provedor não dependem de chamadas anteriores. Um provedor que responde conforme a ordem das chamadas está fora do teorema, como uma ferramenta com estado |
| saída do modelo e falha do provedor não confiáveis | **escolha de desenho, não demonstrada** (revisão do E3b, M1): o `chk` rotula a saída de `sample` e o rascunho e a falha do `refine` como `⟨2,·⟩`. O teorema continuaria provado com rótulos menores, porque nele o modelo é um oráculo fixo; a estrictez protege contra o modelo e o provedor como adversários, o que o enunciado não diz |
| retorno do handler | o valor que o handler devolve a quem disparou o evento **não é canal observado**; rótulos no tipo de retorno do handler (`-> Text ^ Public`) não são conferidos (revisão da E3, M3) |
| falha de transporte | **escolha inicial: estrita**, a falha de uma chamada pode depender de todos os argumentos. Se a precisão no corpus ficar ruim, a hipótese mais fraca vai ao Antonio com a medição, como prevê a fase 2 |

## 5. O que continua sem prova, e como será conferido

A lacuna entre a prova e o comportamento real não desaparece. Ela diminui para três peças, e as
três ficam escritas no resultado:

| peça | por que não é provada | conferência |
| --- | --- | --- |
| serializador Rust → termo de F | escrito em Rust, fora do Lean | a semântica de F é executável (`ath-flow run`): o mesmo termo serializado roda no Lean, no ARX e no Python, e os três precisam produzir a mesma sequência observável, sobre o corpus e sobre programas gerados |
| semântica de F × ARX e Python | os runtimes não estão em Lean | o mesmo teste diferencial, com oráculos adversariais nos hosts de teste |
| leitor de JSON no `ath-flow` | código Lean executável, não verificado | pequeno; testes de ida e volta |

Os oráculos do modelo e da política são indexados pelo **sítio**: a tradução põe a posição do
`infer` e do `refine` no nome do modelo e da política, porque no ARX o prompt e o veredito dependem
do texto do programa naquele ponto (`quote`, cabeçalhos, obrigações levantadas). O número de
sondagens `polls` é um só para todos os `await` do termo; no ARX depende do `within` de cada um.
A correspondência (E4) precisa tratar os dois (revisão da E3, B2).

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

14. **`^ Trusted` também contra o contexto (`chk`, revisão da E3, M1).** O `siteOk` exigia só
    `occ.a ≤ 1` para a ocorrência. Num parâmetro `^ Trusted`, o argumento tinha de ser Trusted, mas a
    chamada podia acontecer num ramo decidido por dado Endorsed, e o checker anterior recusava isso.
    O `siteOk` passou a exigir `occ.a ≤ r` para todo parâmetro com exigência `r`. **Mais estrito**; um
    lema (`proj_call_eq`) recebeu três linhas para derivar a forma antiga. O teorema continua protegendo
    `⊒ Endorsed`; o nível Trusted fica imposto pelo `chk`, não demonstrado.
15. **Rótulos aninhados (tradução, revisão da E3, A2).** O checker anterior só lê o rótulo do topo do
    tipo; um `^ Secret` dentro de `List[…]` ou num campo de tipo algébrico era aceito e descartado. A
    tradução lê todos os rótulos escritos no tipo (inclusive nos campos dos tipos declarados): na
    entrada e no retorno, o menos confiável e o mais secreto; no parâmetro de ferramenta, a exigência
    mais forte e o canal mais baixo. Mais estrito; nenhum dos 703 programas anteriores mudou.
16. **Parâmetros com o mesmo nome (tradução, revisão da E3, A1).** No ARX vale a última ligação; o
    contexto do termo passou a ser montado na ordem inversa. Era uma regressão da E3.
17. **No ARX e no emissor Python, `^ Trusted` sob `own` ou `^ Internal` exige a assinatura** da
    autoridade declarada (revisão da E3, M2; antes só o rótulo no topo exigia). Mudança de runtime,
    fora do fluxo; os testes diferenciais continuam iguais nos dois runtimes.
18. **Tradução e ponte, revisão da E3, B1 e B3.** O escrutínio de `match` vai para um temporário (um
    bind com o nome dele mudava a origem dos seguintes). O termo é escrito num diretório próprio do
    processo, com `create_new`: outro processo não troca o termo nem desvia a escrita por symlink.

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
| E3 | **feita** (seção 11): o `athc` decide E0412, D15 e E0440 pelo `ath-flow` em todo handler de F; corpus antes e depois versionado. Uma revisão independente (seção 12): 2 achados ALTA, 3 MÉDIA e 3 BAIXA, todos corrigidos ou declarados; a revisão do conserto ainda não foi feita |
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

**Critério 4, corpus do repositório** (`bench/fluxo/e3/`, `mede.py`; todo `.ath` versionado, 710, inclusive as 7 sondas da revisão):

| conjunto | programas | compilam antes | compilam depois | handlers aceitos certificados |
| --- | --- | --- | --- | --- |
| P0, casos conhecidos | 526 | 317 | 296 | 296 de 297 |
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

## 12. Revisão independente da E3 (28/11, sobre eb5e1b3)

Relatório em `bench/fluxo/e3/revisao/RELATORIO.md`, com as sondas ao lado. Os vereditos dele são do
binário de eb5e1b3.

| achado | gravidade | origem | tratamento |
| --- | --- | --- | --- |
| A1: parâmetro de evento repetido; o termo pegava a primeira ligação, o ARX a última. Certificado, viola E0412, D15 e E0440 no ARX | ALTA | regressão da E3 | **corrigido** (desvio 16) |
| A2: `^ Secret`/`^ Public` dentro de `List[…]` ou em campo de tipo descartado. Certificado, vaza Secret no ARX | ALTA | herdado do checker anterior | **corrigido** na tradução (desvio 15); o checker anterior, fora de F, continua lendo só o topo |
| M1: `^ Trusted` numa chamada decidida por dado Endorsed passou a ser aceito | MÉDIA | regressão da E3 | **corrigido** no `chk` (desvio 14), prova refeita |
| M2: no ARX, `^ Trusted` sob `own`/`^ Internal` entrava sem assinatura | MÉDIA | runtime, anterior | **corrigido** no ARX e no emissor Python (desvio 17) |
| M3: rótulos no retorno do handler ignorados | MÉDIA | escopo não declarado | **declarado** (seção 4): o retorno não é canal observado |
| B1: `match` lia binds do valor religado | BAIXA | tradução | **corrigido** (desvio 18) |
| B2: oráculos do modelo e da política não indexados pelo sítio | BAIXA | correspondência | **corrigido** na tradução para modelo e política; `polls` **declarado** (seção 5) |
| B3: arquivo temporário de nome previsível | BAIXA | ponte | **corrigido** (desvio 18) |

Conferido sem achado pela revisão: a remoção dos diagnósticos por intervalo, o desvio 9, o `Why.lean`
(não decide), a tradução contra o ARX (ordem de avaliação, curto-circuito, `return`, `refine`
aninhado, `keeping … as`, `quote`, `commit`, `atomic`) e o critério de fora de F.

Depois do conserto, as sete sondas dão o veredito esperado (`achados_da_revisao_independente`,
`parametro_trusted_sob_outro_rotulo_exige_assinatura`), nenhum dos 703 programas anteriores mudou e a
precisão nos gerados é a mesma. O critério 6 pede duas revisões seguidas sem classe nova: esta achou
classes novas, então a contagem recomeça; a próxima revisão é sobre o conserto.

## 13. Cobertura de F no corpus real, por arquivo (28/11, a pedido do Antonio)

A classificação está em `bench/fluxo/e3/cobertura.json`, gerada por `cobertura.py` a partir de
`depois.json`. Há uma linha por programa de P2, com o grupo, se compila, o estado de cada handler e
as construções fora de F que aparecem no texto.

| grupo | programas | compilam | todo handler certificado | não certificados | compila sem handler |
| --- | --- | --- | --- | --- | --- |
| exemplos (`examples/`) | 15 | 14 | 2 | **12** | 0 |
| benchmarks (agentdojo, m1, m10/m11 fora das autorias, replay, docs/p2) | 31 | 24 | 21 | 2 | 1 |
| autorias M10/M11 | 138 | 36 | 36 | 0 | 0 |
| **total** | 184 | 74 | **59** | 14 | 1 |

**Os 14 não certificados** são todos os programas que compilam e usam chave de idempotência. Neles
aparecem juntos `mint`, `timeout_unknown`, `reconcile` e `transfer`; os 5 `treasury` usam também
`s.authorizes`. São os exemplos de referência das RC1 a RC10, `remediate`, `rollout`, o agente da
M1 e o replay da Rev6. Nenhum outro motivo de não certificação aparece no corpus.

**A diferença entre "59/74" e uma cobertura útil.** As 36 autorias certificadas dos M10/M11 são
programas curtos escritos por modelo, sem chave. Sem elas, os números ficam assim:

- fora das autorias, 23 de 37 programas com handler estão certificados;
- nos exemplos de referência, só **2 de 14**.

A frase "59 de 74 certificados" é exata, mas superestima a cobertura dos programas que mostram a
linguagem. A E2 (chamadas com chave) é o que falta para eles.

**O "38 de 62" atribuído à E1.** Esse número foi afirmado no chat anterior sem script nem dados
versionados no repositório, no commit ou no Project. Testei as definições plausíveis, contando
"usa chave, `timeout_unknown`, `reconcile` ou `transfer`":

| conjunto | resultado |
| --- | --- |
| P2 inteiro | 15/184 |
| P2 que compila | 14/74 |
| P2 que compila, fora das autorias | 14/38 |
| autorias | 0/138 |

Nenhuma definição dá 38/62. Retiro o número. Os valores com procedimento versionado são os da
tabela acima.

## 14. Precisão: oráculos, classificação das recusas e o relaxamento E3b

### Oráculos

Implementados em `crates/athc/tests/ciclo2_oraculo.rs` e `ciclo2_adversarial.rs`. Rodam no ARX, sobre o
módulo analisado, aceito ou não pelo compilador, sem chamada paga.

- **O1, a propriedade do teorema sem entrada protegida.** Os geradores do núcleo não têm entrada no
  handler. Duas execuções com as mesmas entradas e os mesmos oráculos são a mesma execução, e o
  teorema vale nelas por determinismo. O1 só confere que o ARX é determinístico (journal idêntico).
- **O2, modelo e provedor adversários (propriedade mais forte).** Cada chamada ao modelo recebe uma
  resposta sorteada: valor aceito, valor recusado, saída fora do tipo ou falha do provedor. O
  observador de integridade vê as chamadas a ferramentas irrevogáveis ou com parâmetro
  `^ Endorsed`/`^ Trusted`, as compensações e as decisões de endosso. Divergência só é admitida numa
  decisão, na forma de `EDiv`.
  - Duas leituras: a do teorema, em que a falha do provedor no `refine` é o desfecho `err` da
    decisão (desvio 3), e a estrita, em que ela não é decisão.
  - Controles: os dois positivos (com `sample`) têm violação nas duas leituras, e o `ath-flow`
    recusa os dois. O negativo `refine_decide_efeito` não tem violação em nenhuma, e o `ath-flow` o
    aceita. O controle `refine_decide_compensacao` está **em disputa**: não tem violação na leitura
    do teorema, tem na estrita, e o `ath-flow` publicado o recusa.
  - Limite: num programa que só usa `refine`, toda influência do modelo passa por uma decisão, e O2
    não tem como achar violação **por construção**. Nos gerados, O2 confirma que não há outro canal
    do modelo, mas não sustenta sozinho a classificação.
- **O3, a propriedade do teorema com dado protegido.** Só `web` varia, para integridade, ou só `sec`,
  para confidencialidade. As ferramentas e o modelo são funções dos argumentos e do prompt, as mesmas
  dentro de cada família. Como o teorema vale para todo oráculo, cada família se repete com outros
  valores fixos e quatro oráculos (dois de modelo × dois de mundo). Só execuções normais são
  comparadas. Limites declarados:
  - uma chamada observada que falha não aparece no journal do ARX, por isso as ferramentas
    observadas nunca falham no mundo de O3;
  - os argumentos das compensações vêm do host, na ordem das chamadas;
  - o conjunto de entradas é finito: ausência de testemunha não é prova.

### As 95 recusas dos gerados, com o `ath-flow` publicado (93116f0)

Dados em `bench/fluxo/e3/oraculo/publicado_93116f0.json`, 200 programas por gerador:

| gerador | aceitos | recusados: falso positivo sob O1, sem violação em O2 | recusados: falso positivo sob O1, O2 sem pares normais |
| --- | --- | --- | --- |
| sagas | 145 | 55 | 0 |
| chaves | 191 | 9 | 0 |
| compensação paga | 169 | 29 | 2 |

As 95 recusas são falsos positivos **em relação ao teorema**. É argumento, não teste: sem entrada
protegida, a propriedade vale por determinismo, e O1 confirma o determinismo. Em relação ao modelo
adversário (O2), não há violação nos 93 com pares normais. Pelo limite acima, isso não é evidência
independente.

**A causa, medida.** A primeira hipótese era que a falha do provedor no `refine` estava rotulada
`⟨2,·⟩`. Corrigi só isso, a prova fechou, e as 95 recusas continuaram. A causa real é anterior: o
`chk` rotulava o **rascunho** de `infer` com `⟨2,·⟩`. Por isso o rótulo do rascunho `ld` já era não
confiável, mesmo com campos confiáveis.

### E3b: um relaxamento medido e **não adotado**

Proposta em `bench/fluxo/e3/e3b/` (`relaxamento.patch`, a revisão em `REVISAO.md` e o resultado
dos oráculos). Duas mudanças em `chk`:

- `infer` rotulado pelos campos (`L.joins ls`);
- a falha do `refine` como `ld ⋓ κ`.

Ficavam iguais: a prova (três ajustes, sem `sorry`), o enunciado, as hipóteses e os axiomas.

Medido com ele:

- **gerados:** 95 recusas → 0;
- **corpus:** 0 mudanças nos 710 programas;
- **adversarial:** O3 certifica 465 contra 439, sem violação, e as recusas com testemunha não mudam.

**A revisão independente (sem ALTA) mostrou por que isso não basta:**

- **M1.** "A prova fecha" não favorece o relaxamento. Numa cópia, o revisor deu a `sample` o rótulo do
  rascunho, e a prova também fechou. No teorema o modelo é um oráculo fixo, e o rótulo `⟨2,·⟩` é
  desenho. Isso agora está declarado na seção 4.
- **M2.** O O2 era circular: ele contava a falha do provedor como decisão admitida, que é exatamente o
  que o relaxamento muda. Na leitura estrita, **65 das 95** recusas têm testemunha.
- **M3.** Com um provedor que responde pela ordem das chamadas, um programa vaza no ARX:
  `sonda_provedor_com_estado.ath`, em que `web` decide uma compensação e um `pay2`. O relaxamento o
  certificava; o `ath-flow` publicado recusa (E0412). A hipótese do provedor sem estado não estava
  escrita; agora está.

O teorema não enfraquecia, mas a proteção efetiva contra o modelo e o provedor adversários diminuía.
Pelo critério do Antonio ("sem enfraquecer o teorema para acomodar o resultado"), isso é acomodar o
resultado. **O verificador publicado continua o de 93116f0.**

A decisão que destravaria a precisão é de desenho e é dele:

- a falha do provedor num `refine` deve contar como desfecho auditado da decisão de endosso,
  como já conta no teorema (desvio 3)?
- se contar, o ARX precisa registrar a falha como evento de decisão no journal, e a hipótese do
  provedor sem estado passa a carregar a garantia.

É a mesma família da questão c09 (efeitos no `else`).

### A classificação das 95 recusas, com as duas leituras de O2

`bench/fluxo/e3/oraculo/publicado_93116f0.json`:

| gerador | recusas | sem violação nas duas leituras | violação só na leitura estrita | sem pares normais |
| --- | --- | --- | --- | --- |
| sagas | 55 | 18 | 37 | 0 |
| chaves | 9 | 4 | 5 | 0 |
| compensação paga | 31 | 6 | 23 | 2 |
| **total** | **95** | **28** | **65** | **2** |

O que se pode afirmar a partir disso:

- as 95 são falsos positivos **em relação à propriedade do teorema**: sem entrada protegida, ela
  vale por determinismo;
- **65** são recusas que protegem contra um provedor cuja falha decide compensações ou endossos
  seguintes: se a falha do provedor não for decisão auditada, elas são recusas corretas;
- **28** não têm testemunha em nenhuma das leituras, com 24 a 48 execuções adversariais por
  programa. Isso não prova que sejam falsos positivos.

A leitura estrita também não é critério de nenhum verificador do projeto. Ela marca 37 programas
que o `ath-flow` publicado aceita. A maioria (25) é do gerador com chaves, que fica fora de F e é
decidido pelo checker anterior.

### Validação adversarial: o que é recusado sem testemunha (230 no `ath-flow` publicado)

Com o `ath-flow` publicado: 1.504 programas, 439 certificados, **0 com violação de O3**, 651 + 157
(E0417) recusas com testemunha, 230 + 8 sem testemunha, 31 programas que o checker anterior aceitava
e que vazam no ARX (`bench/fluxo/e3/adversarial/publicado_93116f0.json`). A tabela da seção acima
com as duas colunas compara com o E3b.

Inspecionei amostras de cada classe. Há dois tipos:

1. **Limite do oráculo.** O caminho da violação não roda com os oráculos tentados: o modelo falha
   sempre naquele prompt, ou o dado fixo leva ao ramo seguro. Quando ampliei o oráculo para variar o
   modelo, o mundo e os valores fixos, os casos sem testemunha caíram de 331 para 202. Os restantes
   desse tipo são plausivelmente violações reais com outro oráculo.
2. **Conservadorismo do `chk` diante de `EDiv`.** Exemplo: um `refine` com rascunho que cita `web`,
   dentro de `atomic`. A falha do provedor decide a compensação, mas a decisão de endosso (`err`) vem
   antes no traço, e o teorema admite tudo depois dela. É falso positivo por argumento.

   Corrigir isso exigiria que uma falha de `refine` com rótulo de integridade baixo pudesse ter
   mensagens diferentes nas duas execuções. Isso muda `RelR`, ou seja, a forma do invariante da
   prova. Não fiz.

Nenhuma dessas recusas é apresentada como falso positivo comprovado.

## 15. Diferenças entre o modelo e os runtimes, medidas

`crates/athc/tests/ciclo2_modelo_runtime.rs` executa cada uma no ARX e fixa o comportamento.

| diferença | modelo | ARX | efeito na garantia |
| --- | --- | --- | --- |
| registro de compensação de uma chamada que falha no monitor (R0640, R0701) | a chamada que falha não entra em `ops` | a operação é registrada antes da falha e compensada | correspondência (E4). A compensação extra depende dos mesmos argumentos e contexto que o `chk` confere no sítio; sem violação demonstrada |
| `await`: número de sondagens | um `polls` para todos os `await`; `awaitL 0` não avalia a condição | avalia ao menos uma vez, depois a cada 5 s até o prazo: 1, 3 e 7 para `within` 0, 10 e 30 | o ARX não é instância do modelo com dois `await` de prazos diferentes: o teorema precisa de `polls` por sítio (E4). A hipótese de tempo continua |
| aritmética | `+ - *` são primitivas (oráculo); `sum` em `Int` | `i64` com volta: `sum` de `i64::MAX` com 1 dá `i64::MIN` | nenhum na não-interferência (a soma é função das mesmas entradas); diferença de valor no traço (E4) |
| latência e orçamento | não modelados (hipóteses de tempo e de orçamento) | R0701 quando a latência passa do contrato; R0801 quando a reserva não cabe | uma chamada lenta com argumento não confiável falha, e o `chk` já trata essa falha como dependente dos argumentos: o programa que a usa para decidir compensação é recusado. **Mas um programa certificado vaza no ARX** quando a latência de uma chamada com argumento confiável depende do que o programa escreveu no mundo (`put(web)`, depois `get(req)` lento): `web` decide a compensação. É a soma das hipóteses do estado do mundo e de tempo; o teste fixa que elas são necessárias |
| orçamento que se esgota | hipótese (aberta na revisão da E1) | com o E6 estático e o monitor R0701, uma reserva só falha depois de uma chamada passar do contrato, que já falhou por R0701 | o canal reduz-se ao de latência acima. Não demonstrado em geral: os tokens das respostas do modelo também consomem orçamento |

## 16. Estado depois desta rodada (28/11, noite)

| item | estado |
| --- | --- |
| 93116f0 no `consolidacao/ciclo-1` | publicado; CI verde nos 7 jobs (run 46191760371) |
| verificador | o de 93116f0, sem mudança |
| E3b | medido, revisado, **não adotado**; decisão de desenho com o Antonio |
| oráculos | O1, O2 (duas leituras) e O3, com controles, corrigidos depois da revisão do E3b (B1); B2 (falhas de chamada observada fora do journal do ARX) e B3 (argumentos das compensações pelo host) ficam como limites declarados |
| critério 6 | as revisões da E3 e do E3b acharam classes novas (sem ALTA na segunda); a contagem recomeça |

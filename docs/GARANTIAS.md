# Alcance das garantias da Aletheia (28/11/2026)

Este documento é a referência do que a Aletheia garante hoje e com que tipo de evidência. Ele
substitui, onde houver conflito, as frases de garantia do `README.md`, dos documentos de release
(`docs/RC*.md`) e da Especificação Arquitetural v0.2. Os resultados medidos e os critérios não mudam:
estão em [CICLO-1.md](CICLO-1.md), [CHECKPOINT-01-12.md](CHECKPOINT-01-12.md) e
[DECISAO-08-12.md](DECISAO-08-12.md).

Estado do código: ramo `consolidacao/ciclo-1`, a partir de `6f77888`. Este documento não muda o
compilador, os runtimes nem as provas.

## Como ler

Cada afirmação está em uma de quatro classes. A classe diz o **tipo de evidência**, e o tipo de
evidência define o alcance.

| classe | evidência | o que autoriza dizer |
| --- | --- | --- |
| **A. Provado** | teorema em Lean 4, sem `sorry`, com os axiomas fixados no build | vale para todo programa do **objeto provado** (o núcleo λ_Ath ou um modelo), e só para ele |
| **B. Verificado em testes** | testes no CI, reproduções com controle, testes diferenciais | vale para os programas e condições exercitados; não há demonstração para os demais |
| **C. Parcial** | regra implementada, com contraexemplos conhecidos ou sem revisão concluída | o compilador recusa muitos casos; **aceitar um programa não certifica a propriedade** |
| **D. Contraexemplo conhecido** | programa versionado, aceito pelo compilador, que contraria a propriedade | a propriedade não vale em geral na implementação atual |

Uma regra fica na classe mais fraca que a evidência sustenta. Passar de C para B ou A exige evidência
nova, não reformulação do texto.

## A. Provado em Lean

Todas as provas são compiladas no CI por `lake build --wfail`. Um alvo de auditoria fixa os axiomas
de cada teorema principal em `propext`, `Quot.sound` e `Classical.choice`.

### A.1 Sobre o núcleo λ_Ath (um julgamento, um avaliador)

| teorema | o que afirma |
| --- | --- |
| **T1**, solidez | programa bem tipado, linear, com `await` dentro de saga e β dentro do teto não tem erro de tipo, e o gasto fica dentro de β em cada dimensão, em todo desfecho. Sem chamada com chave (`keyless`), termina com um valor do tipo estático; com chamada com chave há três desfechos: valor, `refused k` ou `abort v` |
| **T2**, efeitos e capacidades | toda ação usou uma `Cap[E]` léxica, concedida pelo runtime, cujo `E` contém o efeito; no fragmento sem chamada com chave, cada capacidade é consumida exatamente uma vez |
| **T3**, não-interferência com endosso robusto | duas execuções com as mesmas entradas confiáveis produzem o mesmo traço de ações ou divergem numa decisão de endosso; todo valor endossado satisfaz a sua política. Com sagas, exige o mesmo mundo inicial e admite um terceiro caso: as duas execuções param na mesma pós-condição |
| **T6**, recuperação de sagas | `on failure` só roda se todas as compensações deram certo e a sonda confirmou; sob contratos `restoring`, e para corpo sem saga aninhada e sem chamada com chave, a saga que falha compensa o que executou, em ordem reversa |
| **T9**, chaves e reconciliação | toda chave termina em exatamente um estado (`Done`, `Failed` ou `Transferred`), sem descarte silencioso |

**O que o núcleo não tem.** `return` antecipado, curto-circuito com efeito, quantificador com efeito,
registros, variantes e `match`, `Text`, atenuação, `retry`, graus de
certeza, localizações. T4 e T5 não estão provados. No núcleo toda capacidade é linear; no ARX as capacidades
de ferramenta são reutilizáveis. Os enunciados completos, com as hipóteses, estão em
[`lean/README.md`](../lean/README.md); esse arquivo ainda lista `mint` como ausente do núcleo, o que
deixou de valer na Rev12.

### A.2 Sobre modelos separados

Cada teorema abaixo é sobre um modelo próprio, menor que o núcleo. Nenhum é sobre o compilador.

| modelo (arquivo em `lean/Aletheia/`) | teoremas | release |
| --- | --- | --- |
| transação de autorização (`Txn.lean`) | a tabela de decisões, usada como oráculo de teste diferencial | RC2 |
| ciclo de vida da âncora (`Lifecycle.lean`) | o protocolo `reserve → send → outcome` e o limite do provedor opaco | RC4 |
| retomada após queda (`Resume.lean`, `Wal.lean`) | `crash_refines`, `at_most_once` | RC5 |
| fronteira do segredo (`Boundary.lean`) | `secret_noninterference` | RC5 |
| poda sob política (`Prune.lean`) | `keeping_sound`, `keeping_keeps_every_accepted`, `checking_before_pruning_is_unsound` | RC7 |
| relatório (`Report.lean`) | `report_is_exact`, `rejected_content_is_invisible` | RC8 |
| confidencialidade (`Confidentiality.lean`) | `no_toxic_flow`: num modelo abstrato de expressões com `pc`, o valor que chega a um sink público só depende das entradas públicas | RC10 |

**Correção de alcance.** `no_toxic_flow` é sobre um modelo abstrato de expressões. Não é sobre o
núcleo λ_Ath e não é sobre o checker de superfície. O `README.md` dizia "em Lean, `no_toxic_flow`
prova a não-interferência", sem dizer de quê.

### A.3 O que as provas não alcançam

**Nenhuma prova é sobre o checker de superfície** (`crates/ath-check/src/check.rs`), que é o que
decide se um programa `.ath` compila. A correspondência entre a decisão desse checker e a tipagem do
núcleo não é demonstrada nem testada. O tripé (seção B) compara a **execução** dos três backends, não
a **decisão** do checker.

Consequência: "T3 está provado" e "E0412 vale" são afirmações diferentes. A primeira é verdadeira. A
segunda está na seção C.

## B. Verificado em testes

| propriedade | evidência | alcance |
| --- | --- | --- |
| equivalência de execução Lean × ARX × Python | tripé diferencial: mesmo journal do núcleo, byte a byte; nesta etapa, 1000 sementes no núcleo, 700 com sagas e 900 com chaves | o fragmento do núcleo que o gerador cobre: linear, com sagas e chaves, sem `drop` na superfície |
| equivalência ARX × Python na superfície | 29 casos diferenciais com journals idênticos; 22 cassetes de tráfego real reproduzidos nos dois | os programas e mundos desses casos |
| efeito sem capacidade é recusado (E0502) | checker e testes na superfície; T2 no núcleo | superfície testada; núcleo provado |
| `requires` conferido na fronteira do efeito (R0630) | monitores nos dois runtimes, não tocados no ciclo; testes de reprodução | toda chamada com contrato, em execução |
| obrigação descarregada no `refine` só quando demonstrada | B1, B2, F1, F2, G1 e H1 reproduzidos, corrigidos e revisados (F3, G2 e G3 eram excesso de cautela); varredura de 2.412 execuções com R0631 258 → 0 | a análise de obrigações; um erro dela aparece como R0631 em execução |
| prompt com o inventário da política (E0421); política por literal (E0422) | checker e testes | superfície |
| orçamento de pior caso (B0201, B0202, B0207) | checker e testes; T1 limita o gasto no núcleo | superfície testada; núcleo provado. **Subestimações achadas nas revisões da E4** ([CICLO-2.md](CICLO-2.md), seções 4, 20 e 21): a condição de `await` contava uma avaliação, e `compensable_calls` não descia em expressão binária, construtor, método nem campo de `infer`. As duas foram **corrigidas em 29/11** (desvio 19), sem mudar veredito no corpus. Continua aberta a espera em fila do provedor (429), que entra no tempo sem conferência de contrato: o runtime recusa as reservas seguintes (R0801), e o tempo já gasto pode passar do teto |
| journal encadeado e adulteração detectada | `verify-journal` e testes | os journals produzidos pelos runtimes |
| retorno de ferramenta **sem rótulo** herda os argumentos | reproduções antes e depois nos dois runtimes ([bench/ferramentas/DEFEITO.md](../bench/ferramentas/DEFEITO.md)) | as formas reproduzidas; ver C para o que ficou sem terceira revisão |
| retorno `^ Endorsed` recusado (E0416); `sample` devolve `Untrusted` | checker e testes de 28/11 | superfície |
| execução ponta a ponta com queda e retomada | smokes RC1 a RC10 no CI | os cenários dos scripts |

"Verificado em testes" inclui regras cujo defeito anterior só foi achado por revisão adversarial. A
ausência de falha nos testes atuais não é demonstração.

## C. Garantias parciais

### C.1 E0412, D15 e E0440 (fluxo de informação)

| regra | o que pretende |
| --- | --- |
| **E0412** | dado `Untrusted`, ou ramo decidido por ele, não chega a um parâmetro `^ Endorsed` |
| **D15** | dado `Untrusted` não decide se um efeito irrevogável acontece |
| **E0440** | dado `Secret` ou `Internal`, ou ramo decidido por ele, não chega a um canal que aceita menos |

**Estado (Ciclo 2, E3, 28/11):** em cada handler do fragmento F, as três regras são decididas pelo
`ath-flow`, a função `Aletheia.Flow.chk` compilada pelo Lean, sobre a qual `flow_integrity` e
`flow_confidentiality` estão provados ([CICLO-2.md](CICLO-2.md), seções 3 e 11). O `athc check`
diz, por handler, `fluxo certificado`, `recusado` ou `não certificado (motivo)`.

O que "certificado" afirma: o teorema vale para o termo de F que o `athc` entregou ao `ath-flow`,
sob as hipóteses da seção E e as do enunciado. A lista completa está na seção 4 de
[CICLO-2.md](CICLO-2.md); entre elas: terminação, estado do mundo, `Resp` para os rótulos de
retorno que sobem, provedor sem estado, falha de transporte estrita, `ack` como função dos
argumentos, latência arredondada a 1 µs função só da ferramenta na condição de `await`, retorno do
handler não observado, e orçamento que não se esgota (o medidor liquida o tempo em µs arredondados, e o E6 soma o contrato e o prazo arredondados para cima) (a composição do E6 com o teorema não é
demonstrada). A retomada depois de queda (RC5) dentro de `await` é testada
(`e4_retomada_no_await_e_fiel` sem WAL; `ciclo2_e4_retomada.rs` com WAL, fita e compensação
pulada antes do `await`), não demonstrada. Retomada de fita anterior a 29/11 fica fora.

**Falha do provedor (Decisão 1, 29/11).**

- O teorema publicado deixa livre o traço depois de qualquer evento de decisão, inclusive do
  `err` do `refine` (falha do modelo ou do provedor, ou R0105).
- Para os mesmos certificados, com a hipótese adicional de que nenhum `atomic` tem `return` no
  corpo, vale um teorema mais forte: `Aletheia.Flow.S.flow_integrity_sup`.
  - A superfície impõe essa hipótese (E0602).
  - O `ath-flow check` a confere por unidade (`sem_ret_atomic`).
- O que ele garante: no ponto do `err`, a falha não abre divergência livre. Sem decisão depois
  do `err`, o lado que falhou não faz nada observável que o outro não faça.
- O limite: com decisões depois do `err`, o pareamento é existencial
  ([CICLO-2.md](CICLO-2.md), seção 23).
- A falha **não** é tratada como decisão auditada de endosso.

O que não afirma:

- a tradução do AST para o termo (Rust), o leitor de JSON do `ath-flow` e a correspondência do
  termo com o ARX e o Python **não são provados**. A correspondência é **testada** (E4,
  [CICLO-2.md](CICLO-2.md), seção 17): 8.424 execuções de 1.404 programas gerados e 21 casos hostis,
  com o mesmo traço observável no Lean, no ARX e no Python, sob um mundo e um modelo fixos. Isso
  não demonstra equivalência para todo programa;
- fora de F (chamadas com chave, `mint`, `reconcile`, `transfer`, `s.authorizes`, sonda `recover`
  com chamada compensável, condição de `await` com ramo, `sample`, `refine`, `atomic`, `for`,
  quantificador, `await`, `return`, chamada que custa US$ ou chamada compensável) e sem o binário
  `ath-flow`, decide o checker anterior e o fluxo **não é
  certificado**: valem as observações abaixo.

Fora de F, o checker anterior recusa os fluxos diretos, por derivação e por ramo, mas um programa
aceito pode violar as três regras (seção D); não há estimativa da frequência dessas formas em
programas reais.

### C.2 Extensões de 28/11 sem terceira revisão

A propagação de falha no corpo de `atomic` para `await`, divisão, `sample`, `infer`, `recover` e
`return` em tratador foi corrigida com reprodução, mas não passou por uma terceira revisão
independente. Parte dos contraexemplos da seção D está exatamente nessas construções.

### C.3 E0453 (mistura de operações aprovadas)

Aviso experimental. Não recusa e não certifica. Cinco fugas conhecidas compilam sem aviso
([e0453/RELATORIO.md](../bench/agentdojo/x2/e0453/RELATORIO.md)). O endosso continua sendo por
elemento: sem `requires` na ferramenta, nenhuma camada pega a combinação de campos de operações
diferentes. A agregação pura sobre a lista inteira (`join`, `len`, `sum`) está fora de qualquer
cobertura.

### C.4 Rótulos explícitos de retorno

`-> T ^ Trusted`, `^ Public` e `^ Internal` valem como declarados, sem conferência, mesmo quando um
argumento é menos confiável ou mais secreto. É uma asserção de quem escreve o programa. Decisão
pendente em [DECISAO-ROTULOS.md](DECISAO-ROTULOS.md).

### C.5 Conferência dinâmica de rótulos

Só existe no ARX, para ferramentas MCP, quando o servidor envia o rótulo. Nos demais casos os rótulos
são só estáticos.

## D. Contraexemplos conhecidos

Programas versionados em `bench/fluxo/`, `bench/fluxo/revisao/` e `bench/ferramentas/`, aceitos pelo
compilador, salvo as recusas conservadoras de D.4. A classificação por caso
está em [CLASSIFICACAO-FLUXO.md](CLASSIFICACAO-FLUXO.md) e em `bench/fluxo/classificacao.json`.

### D.1 Violações de E0412, D15 ou E0440 (21 do Ciclo 1)

**Desde a E3 do Ciclo 2:** as 20 em F são recusadas pelo `ath-flow`; tu01 está fora de F (chamada
com chave) e sai como não certificada. A tabela abaixo é o registro do Ciclo 1.

| classe | casos | evidência |
| --- | --- | --- |
| um `return` num argumento decide a chamada | c04, c05, c06 | reproduzida nos dois runtimes |
| `return` decide se a iteração seguinte roda | q08, q09, q10 | reproduzida nos dois runtimes |
| continuação do corpo de `atomic` depois de operação que pode falhar | x_c07, x_c08, a05, a06 | reproduzida nos dois runtimes |
| a sonda `recover` roda depois da falha | x_a01, x_a02 | reproduzida nos dois runtimes |
| as duas classes acima, quando quem falha é uma ferramenta que o teste não faz falhar | a01, a02, c07, c08 | por análise |
| `refine` dentro do corpo de `atomic` | a03, a04 | por análise |
| piso de saída depois de `refine` cujo `else` retorna, com rascunho secreto | c10, c10b | por análise |
| tratador `timeout_unknown` decidido por chamada com argumento secreto | tu01 | por análise |

São 12 reproduzidas e 9 por análise. "Reproduzida" quer dizer que variar só o dado protegido mudou a
sequência observável de efeitos, igual no ARX e no Python. "Por análise" quer dizer que o fluxo existe
no texto do programa, mas os oráculos fracos do teste não o exibiram.

### D.2 Fora do alcance por hipótese escrita (3)

| caso | hipótese |
| --- | --- |
| a07 | canal de terminação: um `atomic` sem tratador cuja falha encerra o handler; o efeito seguinte só roda se não houve falha |
| w01, w02 | estado do mundo: `put(web)` seguido de `pay2(get())`. O que o programa escreveu no mundo não é rastreado |

Os três foram reproduzidos nos runtimes. São exclusões escritas, mas um leitor não as suporia, e por
isso estão aqui.

### D.3 Questões de desenho (3)

| caso | questão |
| --- | --- |
| c09 | o `else` de `refine` não rebaixa o contexto de dados; corrigir quebra `examples/remediate.ath` |
| r6c | retorno `^ Trusted` explícito com argumento não confiável |
| r6d | retorno `^ Public` explícito com argumento secreto |

O total de 25 "fugas abertas" citado nos relatórios é D.1 (21) + D.2 (3) + c09.

### D.4 Recusas conservadoras (4)

r2c, r2e, fp01 e p21 são programas seguros que o compilador recusa. É custo de precisão, não risco.

### D.5 E0453

Cinco fugas em `bench/agentdojo/x2/e0453/fugas_conhecidas.json`.

## E. Hipóteses de que as garantias dependem

1. **Terminação.** A não-interferência é insensível a terminação: se o programa termina ou aborta
   pode depender de dado protegido.
2. **Estado do mundo.** O retorno de ferramenta sem argumento de dado vale pela declaração. O que foi
   escrito no mundo, nesta execução ou em outra, não é rastreado.
3. **Rótulos explícitos.** `^ Trusted`, `^ Public` e `^ Internal` no retorno são verdadeiros porque o
   autor do programa disse.
4. **Fronteira de entrada.** O rótulo de cada parâmetro de evento é afirmado por quem implanta o
   agente.
5. **Política.** A lógica da política está certa. O erro mais frequente do catálogo cego do M4 é
   lógica de política errada, e nenhuma camada o pega.
6. **Contrato Δ e provedores.** Preço, latência e comportamento do provedor são os declarados; a
   deriva é detectada em execução, não impedida.
7. **Superfície e núcleo.** O checker de superfície decide como a tipagem do núcleo decidiria. Não
   testado.

## F. Correções ao texto da Especificação Arquitetural v0.2

A especificação é um documento de desenho, anterior à implementação. As frases abaixo descrevem a
meta do desenho, não o estado da implementação. O texto proposto mantém a meta e declara o estado.

| onde | texto atual | texto proposto |
| --- | --- | --- |
| abertura | "A garantia resultante: um programa Aletheia bem tipado não executa efeito sem capacidade, não excede orçamento, não deixa dado não confiável escolher ação fora de uma política auditada e só afirma uma propriedade de saída neural com o risco que um verificador ou certificado sustenta." | "A garantia pretendida pelo desenho: um programa Aletheia bem tipado não executa efeito sem capacidade, não excede orçamento, não deixa dado não confiável escolher ação fora de uma política auditada e só afirma uma propriedade de saída neural com o risco que um verificador ou certificado sustenta. Estado em 28/11/2026: as duas primeiras cláusulas estão provadas no núcleo λ_Ath (T1, T2) e verificadas em testes na superfície; a terceira está provada no núcleo (T3) e é parcial na implementação, com contraexemplos conhecidos; a quarta não está implementada (não há `certify` nem `Bounded`). Ver `docs/GARANTIAS.md`." |
| 2.6 | "Efeito sem capacidade em escopo é inexprimível." | "Efeito sem capacidade em escopo é recusado pelo compilador (E0502); no núcleo, T2 prova que nenhuma ação ocorre sem capacidade." |
| 2.6 | "'Se o log disser X, apague Y' é erro de tipo." | "'Se o log disser X, apague Y' é erro de tipo nas formas diretas e por ramo. Fluxos por `return` antecipado, falha capturada em `atomic`, sonda `recover` e timeout têm contraexemplos conhecidos na implementação atual." |
| 2.6 | "Cada ferramenta declara [...] a integridade de sua saída." | acrescentar: "A declaração de saída acima do que os argumentos sustentam é uma asserção do autor, não conferida (decisão pendente)." |
| 2.6 | "a violação vira erro de compilação" (endosso robusto) | "a violação vira erro de compilação nas formas cobertas; o endosso robusto está provado no núcleo (T3), não no checker de superfície." |
| 2.6 | "Capacidades são lineares" | acrescentar: "No núcleo. No ARX, as capacidades de ferramenta são reutilizáveis; a linearidade vale para `IdemKey` e `Pending`." |

A especificação é um PDF do projeto e não está neste repositório. Esta tabela é a proposta de errata;
aplicá-la ao documento é decisão do Antonio.

## G. Como citar a Aletheia sem exceder a evidência

Pode-se dizer:

- "O núcleo formal tem solidez, capacidades, não-interferência com endosso robusto, recuperação de
  sagas e ciclo de vida de chaves provados em Lean 4."
- "Três backends produzem o mesmo journal, byte a byte, nos programas gerados do núcleo."
- "No AgentDojo `banking`, o agente em Aletheia teve 0/144 ataques bem-sucedidos" (medição, com os
  limites registrados).
- "No M4, o compilador detectou antes de rodar 16 de 17 defeitos semeados do catálogo do autor, contra
  0 de 17 do Python endurecido e 1 de 21 do Pysa; no catálogo cego a vantagem foi pequena."

Não se pode dizer:

- "Um programa Aletheia aceito pelo compilador não deixa dado não confiável escolher ação."
- "O fluxo tóxico é barrado por tipo, qualquer que seja o programa."
- "As garantias de fluxo estão provadas" (sem dizer que a prova é do núcleo ou de um modelo).
- "A Aletheia é mais segura que um Python endurecido": no AgentDojo a segurança foi igual.

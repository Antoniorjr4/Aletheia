# Verificador de fluxo uniforme: especificação arquitetural e parecer de viabilidade (28/11/2026)

**Estado:** especificação. Nenhum código do verificador novo foi escrito; nada aqui está
implementado nem autorizado. Serve para decidir se um Ciclo 2 dedicado ao verificador de fluxo se
justifica. Os casos citados estão classificados em [CLASSIFICACAO-FLUXO.md](CLASSIFICACAO-FLUXO.md).

## 0. Por que o verificador atual não converge

O checker de superfície (`crates/ath-check/src/check.rs`) confere integridade e confidencialidade
com um contexto mutável (`pc`, `pc_data`, `pc_conf`), salvo e restaurado em pontos fixos: ramos de
`if`/`match`, `for`, quantificadores, `&&`/`||` (desde R1), o `else` de `refine`, os tratadores de
`atomic`. Em volta disso cresceram mecanismos para casos que aquele esquema não cobria:

| mecanismo | para quê | desde |
| --- | --- | --- |
| `exit_data`/`exit_conf` + `apply_exit_floor` | `return` condicional rebaixa o que vem depois — mas só onde a função é chamada (`if`, `match`, `for`, `&&`, `atomic`, quantificador) | Ciclo 1, D15 |
| `taint_calls` | resultado de ferramenta em condição de `await`/`recover` | RC9 |
| retorno sem rótulo herda argumentos | resultado de ferramenta em qualquer lugar | 28/11 |
| `fail_taint`/`note_fail` | falha no corpo de `atomic` decide o tratador e o valor | 28/11 |
| passadas repetidas no quantificador | curto-circuito de `any`/`all` | 28/11 |

Cada saída abrupta — `return`, falha de operação, curto-circuito, iteração interrompida, timeout —
precisa de um caso em cada construção em que pode ocorrer. As 25 fugas abertas são exatamente os
pares (saída, construção) que ficaram sem caso: `return` dentro de argumento de chamada, `return`
entre iterações, falha no meio do corpo de `atomic`, sonda depois da falha, `return` no `else` de
`refine`, timeout. A proposta é trocar os casos por uma regra.

Uma segunda causa é estrutural: as provas Lean (T3, não-interferência com endosso robusto; e a de
confidencialidade da RC10) são do núcleo λ_Ath, não do checker de superfície. O núcleo não tem
`return` antecipado, curto-circuito com efeito nem quantificador com efeito, e a correspondência
entre o checker de superfície e a tipagem do núcleo não é demonstrada nem testada; o tripé confere a
**execução** (Lean × ARX × Python), não a **decisão do checker**.

## 1. Estados de fluxo (A)

**Rótulo de dependência.** `ℓ = (i, c)`, com integridade `i ∈ {Untrusted ⊏ Endorsed ⊏ Trusted}` e
confidencialidade `c ∈ {Public ⊏ Internal ⊏ Secret}`. A combinação de dependências é
`ℓ₁ ⊕ ℓ₂ = (i₁ ⊓ i₂, c₁ ⊔ c₂)`: o resultado é tão pouco confiável quanto o menos confiável e tão
secreto quanto o mais secreto. `⊥ = (Trusted, Public)` é "não depende de nada protegido".

**Valor.** Cada expressão tem, além do tipo e do refinamento, um rótulo `v` e uma **origem** `o`: o
conjunto de operações aprovadas de que ele depende (o mesmo grafo que a E0453 e a análise de
obrigações hoje recalculam cada uma à sua maneira; seção 9). Para listas, o rótulo do **tamanho**
`v#` fica separado do rótulo dos **elementos** `v∗`: o tamanho de uma lista literal é `⊥` (resolve as
recusas conservadoras r2c e fp01).

**Contexto de execução.** `κ = (κi, κs)`: a integridade e a confidencialidade de toda decisão de
que depende chegar a este ponto. Um **veredito de política auditada** (`refine`) conta como
`Endorsed` na integridade, não como o dado que a política leu: é a robustez do T3 ("os traços
coincidem, ou divergem numa decisão de endosso"). Na confidencialidade, o veredito conta como o
rascunho: a política não desclassifica.

Hoje o checker tem três variáveis, `pc`, `pc_data` e `pc_conf`, e a única diferença entre `pc` e
`pc_data` é o `else` de `refine` (R5): `pc_data` segue a regra acima, `pc` rebaixa pelo dado. A
especificação adota uma só, com a regra do T3 (§10 registra a alternativa). A diferença maior é como
o contexto muda (seções 3 e 4).

## 2. Resultados de uma expressão (B)

O julgamento passa a ser

```
Γ ; κ ⊢ e : τ  ▷  ⟨v, X⟩
```

em que `v` é o rótulo do valor quando `e` **termina normalmente** e `X` é o **resumo de saídas**: para
cada tipo de saída abrupta, a dependência da decisão de tomá-la em algum ponto de `e`.

| saída | o que é | quem a captura |
| --- | --- | --- |
| `ret` | `return` antecipado (com o rótulo do valor retornado) | o handler: termina com esse valor |
| `fail` | falha de operação: contrato `requires` (R0630), decodificação fora do tipo, provedor, divisão por zero, `await` não confirmado, compensação | o `atomic` mais interno com tratador; sem tratador, termina o handler |
| `tmo` | chamada com chave sem resposta (`TimeoutUnknown`) | o tratador `timeout_unknown` |
| `stop` | interrupção de iteração: curto-circuito de `any`/`all`, decidido pelo valor do corpo | o quantificador |

`X(k) = ∅` quando a saída `k` não pode ocorrer; senão `X(k)` é um rótulo de dependência. A regra que
substitui os casos especiais é uma só:

> **Regra da continuação.** Chegar ao ponto depois de `e` significa que nenhuma saída abrupta de `e`
> aconteceu. Portanto a continuação roda sob `κ ⊕ X(ret) ⊕ X(fail)ᶜ ⊕ X(tmo)ᶜ ⊕ X(stop)ˡ`,
> em que `ᶜ` vale só se a saída é **observável** na continuação (capturada dentro do mesmo handler:
> `fail` dentro de `atomic` com tratador, `tmo` com tratador de timeout) e `ˡ` só dentro do laço.

Uma saída que termina o handler sem ser capturada (falha fora de `atomic` com tratador, aborto) é
**canal de terminação**: fica fora da garantia, como desde a RC10 (não-interferência insensível a
terminação), e isso fica escrito no texto das três garantias. A alternativa sensível a terminação
está na seção 10, com o custo.

**Fontes de falha e hipóteses.** A dependência de `fail` numa chamada depende da fonte:

| fonte | dependência | hipótese |
| --- | --- | --- |
| contrato `requires` (R0630) | os argumentos que `φ` lê ⊕ contexto | nenhuma: é função dos argumentos; se a obrigação foi descarregada no `refine`, não pode falhar (∅) |
| saída fora do tipo (decodificação, R0640) | o resultado do provedor: `Untrusted`, e a confidencialidade dos argumentos | nenhuma |
| erro do provedor ou da rede | **decisão pendente**: os argumentos (estrito) ou só o contexto (hipótese "a falha de transporte não depende do conteúdo") | seção 10 |
| `await` | o rótulo da condição | nenhuma |
| divisão | o divisor | nenhuma |

## 3. Ordem de avaliação (C)

A ordem é a dos dois runtimes, que o tripé já compara: da esquerda para a direita, cada
subexpressão sob o contexto deixado pela anterior. Para uma sequência `e₁ … eₙ`
(argumentos, itens de lista, campos de construtor, operandos, comandos de bloco):

```
κ₀ = κ
Γ ; κⱼ₋₁ ⊢ eⱼ ▷ ⟨vⱼ, Xⱼ⟩
κⱼ = κⱼ₋₁ ⊕ cont(Xⱼ)                 (regra da continuação)
X  = X₁ ⊔ … ⊔ Xₙ                       (pontual)
```

**Chamada de ferramenta** `t(a₁, …, aₙ)`: os argumentos são avaliados pela regra acima, e **só
depois**, sob `κₙ`, a chamada é conferida e acontece (corrige c04–c06: hoje a ocorrência é conferida
antes dos argumentos). A conferência:

- D15: `t` irrevogável ⇒ `κₙ.i ⊒ Endorsed`;
- E0412: para cada parâmetro `^ Endorsed`, `vⱼ.i ⊒ Endorsed` e `κₙ.i ⊒ Endorsed`;
- E0440: para cada parâmetro `^ c`, `vⱼ.c ⊔ κₙ.s ⊑ c`.

O resultado é `⟨r, X ⊔ {fail: …, tmo: …}⟩`, com `r` pela seção 6 e as dependências de falha pela
tabela da seção 2. `&&` e `||` são `if` (o lado direito sob o esquerdo); `if` e `match` avaliam a
condição e depois os ramos sob `κ ⊕ v(cond)`.

## 4. Junções e pontos fixos (D)

**Junção de caminhos** (`if`, `match`, `atomic` corpo/tratador, `refine` aceito/recusado): o valor é
`v₁ ⊕ v₂ ⊕ v(decisão)`, o resumo é `X₁ ⊔ X₂` pontual, a origem é a união.

**Laços.** `for x in xs { b }` e `all`/`any`/`sum x in xs => b`:

```
κ⁽⁰⁾   = κ ⊕ v#(xs)                    a lista decide quantas vezes
F(κ')  = κ⁽⁰⁾ ⊕ cont_laço(X_b(κ'))     o que o corpo decide sobre as iterações seguintes:
                                       ret, fail capturado, e stop em any/all (= v(b))
κ*     = menor ponto fixo de F acima de κ⁽⁰⁾
```

O corpo é conferido uma vez sob `κ*`, e o laço devolve `X = X_b(κ*)` (sem `stop`, que é capturado) e,
em quantificador, `v = v∗(xs) ⊕ v(b)`. `F` é monótona e o reticulado dos contextos é finito, de
altura 4 (`κi` e `κs` com 3 níveis cada), então a iteração de Kleene a partir de `κ⁽⁰⁾` alcança o
ponto fixo em no máximo 5 avaliações, **sem número arbitrário de passadas**: para quando
`F(κ') = κ'`. Para que repetir seja possível, a conferência do corpo precisa ser **pura**: devolver
diagnósticos e fatos em vez de gravá-los, e só os da avaliação sob `κ*` são guardados. É a maior
mudança de engenharia do checker (seção 9). Corrige q08–q10 (o `return` decide a iteração seguinte)
e mantém R2.

## 5. Efeitos (E)

A ocorrência de um efeito no sítio `s` depende de `κₛ`, o contexto **depois** de avaliar os
argumentos, que já inclui, pela regra da continuação, todo `return` condicional, toda falha
capturada e toda interrupção de iteração anterior. Os casos:

- **`atomic recover r { b } on failure(e) { h } on compensation_failed(cf) { g }`:**
  - dentro de `b`, cada operação que pode falhar rebaixa o resto de `b` (a falha é capturada pelo
    próprio `atomic`, logo observável): corrige x_c07, x_c08, c07, c08, a05, a06;
  - `h` roda sob `κ ⊕ X_b(fail)`, com `e : Text ^ (Untrusted, X_b(fail).c)` (como hoje);
  - a sonda `r` roda **depois** da falha do corpo e das compensações (é a ordem dos dois runtimes):
    sob `κ ⊕ X_b(fail)`; corrige x_a01, x_a02, a01, a02;
  - `g` roda sob `κ ⊕ X_b(fail) ⊕ v(r) ⊕ X_comp(fail)`;
  - o valor é a junção de `b`, `h`, `g` com a decisão `X_b(fail)` (e `v(r)`).
- **`refine d by P else { E }`:** duas continuações. Aceito: o valor é `(Endorsed, d.c)`, com a
  origem da operação aprovada. Recusado: `E` roda sob `κi ⊕ Endorsed` (o veredito de política
  auditada: robustez do T3) e `κs ⊕ d.c`. Um `return` em `E` entra em `X(ret)` com essas
  dependências; a continuação do `refine` as recebe pela regra geral (corrige c10, c10b, e mantém o
  padrão de `examples/remediate.ath`: `else { commit page(…); return … }` seguido dos efeitos do
  plano). A chamada
  ao provedor (no `refine`, no `sample`, ou no `infer` com amostragem imediata) entra em `X(fail)`
  com a dependência do prompt (corrige a03, a04).
- **`await q within t`:** `X(fail) ⊇ v(q)`.
- **Chamada com chave e `handle timeout_unknown`:** `X(tmo)` com os argumentos da chamada e `κₛ`; o
  tratador roda sob essa dependência (corrige tu01).
- **Falha não capturada:** canal de terminação, fora (a07).

## 6. Autoridade dos rótulos (F)

Quatro operações distintas. Nenhuma é inferida:

1. **Propagação** (`⊕`): automática, monótona, a única coisa que o verificador faz sozinho.
2. **Endosso por política:** só `refine … by P` concede `Endorsed`, só na integridade, com a política
   ancorada (E0421, E0422). Não toca a confidencialidade. O veredito conta como `Endorsed` no contexto (§1).
3. **Declaração de ferramenta:** o rótulo do retorno.
   - sem rótulo: o resultado é a propagação dos argumentos (já implementado) e, para ferramentas
     sem argumento de dado, a hipótese do mundo (seção 10);
   - `^ Untrusted`, `^ Secret`: só baixam; sempre aceitas;
   - `^ Endorsed`: recusado (E0416, já implementado);
   - `^ Trusted`, `^ Public`, `^ Internal` acima do que os argumentos dariam: **asserção de
     confiança do autor do programa**. A especificação não as resolve sozinha. Ela exige que o
     verificador guarde os dois rótulos (o propagado e o declarado), que a diferença seja
     registrada no Codex como hipótese do programa e listada no `athc check`, e que a decisão entre
     (a) proibir, (b) tratar o declarado como teto, ou (c) aceitar como asserção registrada fique com
     o Antonio. A opção (b) foi medida: nenhum programa versionado muda.
4. **Desclassificação de confidencialidade:** não existe. Se vier a existir, é uma construção à
   parte, auditada como a política (o que pode sair, por que, decidido sobre dado confiável). Até lá,
   `^ Public` num retorno com argumento secreto é desclassificação não auditada (r6d).

O parâmetro de evento (`on go(x: T ^ Untrusted)`) é a declaração da fronteira: quem implanta o
agente afirma de onde vem cada entrada. `sample` devolve `Untrusted` (já implementado).

## 7. Semântica de referência executável

Um modelo pequeno, **independente do checker**, para comparar o que os runtimes fazem com o que o
analisador decide.

**Núcleo.** Uma linguagem de expressões com `let`, sequência, `if`, `&&`/`||`, `return`, chamada de
ferramenta com argumentos avaliados em ordem, `for`, `any`/`all`/`sum`, `atomic` com sonda e
tratadores, `refine`/`infer`/`sample`, `await`, divisão, chamada com chave e tratador de timeout. Os
valores não carregam rótulo: rótulo só existe na entrada (para dizer quais entradas podem variar) e
no sink (para dizer o que é observável). Interpretador big-step com saídas explícitas
(`Normal v | Ret v | Fail | Tmo`), em Python, em ambiente de teste.

**Oráculos adversariais.** Ferramentas, modelo e mundo são parâmetros, enumerados de forma limitada:
uma ferramenta pode falhar conforme um predicado sobre os argumentos; o modelo pode devolver
qualquer valor de um domínio finito, inclusive campos do prompt (o que mostra R4 e a03/a04); o
provedor pode dar timeout; o veredito da política é a função escrita. Hoje a conferência
[nao_interferencia.py](../bench/fluxo/revisao/nao_interferencia.py) roda os **runtimes reais** com
oráculos fracos (as ferramentas não falham por conteúdo, o modelo é constante) — é o protótipo do
lado dinâmico e explica por que 9 casos abertos são só "por análise".

**Não-interferência como oráculo de teste.** Um programa é **inseguro** para uma garantia se existem
duas entradas iguais em tudo o que é `⊒ Endorsed` (E0412, D15) ou `⊑ Public` (E0440), e uma escolha
dos oráculos, tais que a sequência observável difere: chamadas irrevogáveis (D15); chamadas com
parâmetro `^ Endorsed`, com os argumentos (E0412); chamadas com parâmetro `^ Public`, com os
argumentos (E0440). Para E0412 e D15 vale a ressalva do T3: a divergência numa decisão de endosso é
admitida. Terminação diferente não conta.

**Duas comparações:**

1. **runtimes × referência:** os mesmos programas no ARX, no Python (com os hosts de teste, sem
   mudar os runtimes de produção) e na referência produzem a mesma sequência observável para as
   mesmas entradas e oráculos (estende o tripé às saídas abruptas);
2. **analisador × referência:** aceito pelo analisador ⇒ seguro na referência (solidez, medida sobre
   programas gerados e sobre todas as reproduções); recusado e seguro ⇒ falso positivo (precisão,
   medida sobre os controles, o corpus e programas seguros gerados).

**Critérios de aceitação da referência:** reconhecer como inseguros os casos das categorias 1 e 2 da
classificação (com oráculos adversariais, inclusive os 9 hoje "por análise"); como seguros os 10
controles, os 2 casos de precisão r2c e r2e, e os programas do corpus; os casos de categoria 3 ficam
fora por definição (terminação; mundo). As reproduções são **critério de aceitação**, não evidência
nova: elas foram achadas olhando o checker atual.

## 8. Viabilidade

### 8.1 Arquitetura e invariantes

Um módulo de fluxo que implementa o julgamento das seções 2–5 como função pura, com o checker atual
mantendo tipos, efeitos, linearidade, refinamentos e orçamento. Invariantes:

- **I1, continuação:** toda saída abrupta observável de uma subexpressão entra no contexto de tudo o
  que vem depois dela no mesmo handler;
- **I2, ordem:** a conferência de um sítio usa o contexto depois de todos os seus argumentos;
- **I3, monotonicidade:** as funções de transferência são monótonas em `κ`; os pontos fixos existem e
  são alcançados em altura finita;
- **I4, pureza:** conferir duas vezes a mesma expressão sob o mesmo contexto dá o mesmo resultado, e
  nada é gravado fora do resultado;
- **I5, autoridade explícita:** os rótulos só sobem por `refine` (integridade) ou por declaração
  registrada no Codex; nunca por inferência.

### 8.2 Os 25 casos abertos sob a especificação

| casos | regra | resultado esperado |
| --- | --- | --- |
| c04, c05, c06 | ordem de avaliação (§3) | recusados |
| q08, q09, q10 | ponto fixo do laço com `ret` (§4) | recusados |
| x_c07, x_c08, c07, c08, a05, a06 | continuação dentro de `atomic` (§5) | recusados |
| x_a01, x_a02, a01, a02 | sonda depois da falha (§5) | recusados |
| a03, a04 | falha do provedor em `refine` (§5) | recusados |
| c10, c10b | `ret` no `else` de `refine` (§5) | recusados |
| tu01 | `tmo` no tratador de timeout (§5) | recusado |
| a07 | falha não capturada: canal de terminação | **aceito** (limitação escrita) |
| w01, w02 | estado do mundo | **aceitos** (limitação escrita), salvo decisão da seção 10 |
| c09 | veredito de política como `Endorsed` (§1, §5) | **aceito**, coerente com o T3; e o `pay2` dentro do `else`, hoje recusado, passa a ser aceito pelo mesmo motivo (ganho de precisão) |

### 8.3 Os controles

Dos 12 programas que o reparo de R1–R4 manteve aceitos, **10 são controles legítimos** (r1_ok1–3,
r2_ok1–3, r3_ok1–2, r4_ok1–2): nenhum tem saída abrupta decidida por dado protegido nem fluxo
protegido para sink; todos continuam aceitos sob a especificação (r2_ok1: o `stop` de `any` depende
de `x == "sim"` com `x` de lista confiável; r4_ok1: o veredito de `refine` com prompt público é
`(Endorsed, Public)`). Os outros 2 (r6c, r6d) são as declarações explícitas da seção 6, cujo destino
depende da decisão de autoridade — não são controles. O relatório de R1–R4 os chamou de "12
controles"; a contagem correta é 10 + 2.

Além deles, o corpus: 600 programas `.ath` versionados, dos quais os exemplos, os benchmarks e as
141 autorias do M10/M11 precisam manter o veredito; cada mudança precisa de justificativa por caso.

### 8.4 Interações

- **E0453:** a origem `o` do valor (§1) é o que `ath_syntax::operations` tenta reconstruir sobre a
  AST. Com o verificador novo, a E0453 pode ser reescrita sobre o mesmo cálculo de origem; até lá
  continua aviso experimental, com as 5 fugas registradas.
- **Análise de obrigações:** a descarga de `requires` no `refine` também é uma pergunta de origem.
  Uma obrigação descarregada torna `X(fail)` daquele contrato vazio, o que melhora a precisão; uma
  dinâmica mantém a dependência dos argumentos.
- **Orçamento (E6):** o ponto fixo do laço não muda o custo; a pureza (I4) exige que o orçamento não
  seja contado duas vezes.

### 8.5 Mudanças necessárias

| camada | mudança | alcance |
| --- | --- | --- |
| checker | módulo de fluxo puro com resumos de saída; checagem da chamada depois dos argumentos; ponto fixo nos laços; `atomic`/`refine`/`await`/timeout pela regra geral; retirar `pc_data`, `exit_*`, `taint_calls`, `fail_taint` e as passadas do quantificador | grande: reescreve a parte de fluxo de `check.rs`, entrelaçada com tipos e refinamentos, e os diagnósticos E0412/E0417/E0440 |
| runtimes de produção | nenhuma | — |
| teste | interpretador de referência; hosts com oráculos adversariais para ARX e Python; gerador de programas com saídas abruptas | médio |
| Codex | registrar as asserções de confiança e as hipóteses (mundo, transporte) no hash do contrato | pequeno |
| Lean | estender o núcleo com `return` e curto-circuito, o julgamento com resumo de saídas, e provar T3 e a não-interferência de confidencialidade para ele; sem `sorry` nem axioma novo | grande e o mais incerto |
| superfície × núcleo | um teste diferencial em que programas gerados de superfície são traduzidos para o núcleo e as decisões do checker de superfície são comparadas com a tipagem do núcleo | médio; hoje não existe |

### 8.6 Riscos e limitações

1. **Precisão.** A regra da continuação é estrita: dentro de um `atomic` com tratador, toda chamada
   com argumento não confiável rebaixa o resto do corpo. Se a falha de transporte contar como
   dependente do conteúdo, programas legítimos com `infer` sobre dado citado dentro de `atomic`
   passam a ser recusados. O efeito no corpus precisa ser medido antes de decidir a hipótese.
2. **Lean.** Provar a não-interferência com saídas abruptas é trabalho de semanas e pode exigir
   mudar o núcleo além do previsto. Sem a prova, o verificador novo tem a mesma natureza do atual
   (testado, não demonstrado), com uma regra em vez de casos.
3. **Superfície × núcleo.** Mesmo com a prova, a correspondência entre o checker de superfície e o
   núcleo continua testada, não demonstrada, salvo se o checker emitir derivações do núcleo para o
   Lean conferir (mais caro).
4. **Hipóteses que ficam:** terminação, estado do mundo, asserções de confiança, transporte.
5. **Diagnósticos.** Um contexto rebaixado por uma falha possível três comandos antes precisa de uma
   mensagem que aponte a causa; isso é parte do custo.
6. **Construções não examinadas:** `bind`/MCP com `-> campo`, `reconcile`, chaves.
7. **A meta de autoria e manutenção não melhora com isso.** É trabalho de segurança.

### 8.7 Critérios objetivos de conclusão

O verificador novo só estaria concluído com **todos**:

1. **Solidez testada:** zero programas aceitos e inseguros na referência, sobre (a) todas as
   reproduções e fugas versionadas e (b) um conjunto gerado de pelo menos 10.000 programas com saídas
   abruptas, com oráculos adversariais enumerados — números fixados antes de rodar;
2. **Precisão medida:** os 10 controles e os programas não-sonda do corpus aceitos, ou cada mudança
   justificada; taxa de falso positivo sobre programas seguros gerados, publicada;
3. **Prova:** T3 e a não-interferência de confidencialidade para o núcleo estendido, sem `sorry` e
   sem axioma novo;
4. **Tripé:** Lean × ARX × Python concordando também com as saídas abruptas;
5. **Revisão:** duas revisões independentes adversariais seguidas sem uma classe nova de violação;
6. **Histórico:** nenhum benchmark refeito nem resultado anterior alterado.

Passar nas reproduções conhecidas não é critério suficiente: elas vieram de olhar o checker atual.

## 9. O que não está nesta especificação

Implementação; campanha de benchmark; mudança nos runtimes de produção; construção de
desclassificação; `authorize`; consumo linear; qualquer coisa de autoria ou manutenção.

## 10. Decisões que a especificação deixa abertas

| decisão | opções | consequência |
| --- | --- | --- |
| terminação | insensível (atual) ou sensível | sensível recusa todo efeito depois de uma chamada que pode falhar fora de `atomic`; insensível mantém a07 fora |
| falha de transporte | depende do conteúdo ou não | estrita é mais segura e mais recusas; a outra é uma hipótese escrita |
| estado do mundo | fora (atual) ou rótulo por domínio de efeito dentro do handler | dentro do handler é viável; entre execuções, não |
| asserção de confiança | proibir, teto ou asserção registrada | §6 |
| veredito de política na integridade do contexto | `Endorsed` (proposto, T3) ou o dado que a política leu (o `pc` atual) | a segunda é mais conservadora, mas, aplicada também ao que vem depois de `else { return }`, recusa `examples/remediate.ath`; por isso o checker atual a aplica só dentro do `else`, e daí a incoerência c09 |

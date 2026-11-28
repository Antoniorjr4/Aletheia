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
| E1 | **provada** depois da revisão: `Aletheia.Flow.flow_integrity` e `flow_confidentiality` (`lean/Aletheia/Flow/NI.lean`), sem `sorry`, axiomas auditados. Uma revisão independente; o critério 6 pede duas seguidas sem classe nova |
| E2 | não iniciada: chamadas com chave, `timeout_unknown`, `reconcile`, `transfer` ficam fora de F |
| E3 | não iniciada: o `athc` ainda **não** usa o verificador provado; as decisões continuam do checker atual |
| E4 | não iniciada: a correspondência entre o modelo e o ARX não foi testada |
| E5 | não iniciada |

Até E3, nenhuma garantia do compilador mudou. O teorema vale para o modelo do fragmento F₁.

# Protocolo de medição do checker de fluxo (proposta, 28/11/2026)

**Estado: proposta para avaliação em 01/12. Nada aqui está implementado nem autorizado.** Não há
interpretador de referência, gerador nem medição. A fase 1 do Ciclo 2 não está autorizada. Este
documento só define como a medição seria feita, para que a decisão de fazê-la seja tomada com o
método à vista.

## 0. O que a medição responde e o que não responde

**Pergunta.** Sobre uma população definida de programas, com que frequência o checker atual
(`6f77888`) aceita um programa inseguro para E0412, D15 ou E0440, e com que frequência recusa um
programa para o qual não se acha violação?

**O que a taxa medida não representa:**

1. **Não é a probabilidade de falha em produção.** A população é sintética e estratificada para
   exercitar saídas abruptas. Os oráculos são adversariais: ferramentas falham e modelos respondem da
   pior forma possível dentro de um domínio finito. Programas reais de agentes têm outra
   distribuição de construções e outros adversários. Nenhuma conversão da taxa medida para risco em
   produção é válida.
2. **Não demonstra a viabilidade de um Ciclo 2.** A viabilidade depende da prova em Lean com saídas
   abruptas, do custo de precisão da regra nova e do esforço de reescrever o checker. Nada disso é
   medido aqui. Uma taxa alta não prova que o verificador novo resolveria; uma taxa baixa não prova
   que ele é desnecessário.
3. **Não é uma taxa única.** O resultado é uma tabela por célula (seção 3). Um número agregado
   depende dos pesos dos estratos, que são escolha do protocolo, e por isso não será apresentado como
   manchete.
4. **Não muda o resultado do Ciclo 1.** A régua e os resultados registrados ficam como estão.

Nenhum limiar de decisão é definido neste protocolo.

## 1. População

Três conjuntos, com papéis diferentes. Só o segundo produz taxa.

| conjunto | conteúdo | papel |
| --- | --- | --- |
| **P0, casos conhecidos** | as reproduções, fugas e controles versionados em `bench/fluxo`, `bench/ferramentas` e `bench/fluxo/revisao` | critério de aceitação da referência (seção 4). **Fora de qualquer taxa:** foram achados olhando o checker |
| **P1, gerados** | programas do fragmento F (abaixo), produzidos pelo gerador da seção 2 | a única fonte das taxas de falso negativo e falso positivo |
| **P2, corpus real** | exemplos, programas de benchmark e autorias do M10 e do M11 que compilam | só contagem, sem taxa: quantos programas reais aceitos têm testemunha de violação, listados um a um |

**Fragmento F.** Um agente com um handler. Entradas: `req ^ Trusted`, `web ^ Untrusted`,
`sec ^ Secret`. Construções: `let`, sequência, `if`, `match`, `&&`/`||`, `return`, chamada de
ferramenta com argumentos avaliados em ordem, `for`, `any`/`all`/`sum`, `atomic` com sonda e
tratadores, `infer`/`sample`/`refine` (com `else` e `keeping`), `await`, divisão, chamada com chave e
tratador `timeout_unknown`. Profundidade e tamanho limitados por parâmetros fixados antes.

**Fora de F, e portanto não medidos:** `bind` e MCP, `reconcile`, `authority`, concessões, múltiplos
handlers, rótulos explícitos de retorno (decisão separada, [DECISAO-ROTULOS.md](DECISAO-ROTULOS.md)).

**Bem formados por construção.** Todo programa de P1 passa nos estratos que não são de fluxo: tipos,
efeitos, linearidade, refinamentos (só literais) e orçamento (teto folgado). Assim, a única razão
possível de recusa é uma regra de fluxo. Um programa gerado recusado por outro código é defeito do
gerador: é descartado e contado à parte.

## 2. Estratégia de geração

Geração **estratificada com semente fixa**, não amostragem uniforme da gramática. A amostragem
uniforme quase nunca produz uma saída abrupta dentro de um argumento de chamada; a estratificação
garante que cada combinação seja exercitada.

1. **Esqueleto por célula.** Para cada célula da seção 3, o gerador produz programas em que a
   combinação da célula ocorre pelo menos uma vez, com o resto do programa sorteado da gramática.
2. **Par gêmeo.** Cada programa é gerado junto com um gêmeo de mesma estrutura em que o dado
   protegido que decide a saída é trocado por dado confiável (ou público). O gêmeo mede a precisão no
   mesmo formato sintático. O par realiza os dois valores da dimensão "dependência" da seção 3: não
   há contagem dupla.
3. **Estrato livre.** Uma fração fixa dos programas vem de sorteio da gramática sem esqueleto, para
   exercitar combinações que a tabela de células não previu.
4. **Sem realimentação em execução.** O gerador não lê o código nem os vereditos do checker de
   fluxo. Só usa o `athc` para confirmar que o programa é bem formado nos outros estratos.
5. **Ordem de preenchimento.** As células são preenchidas em rodízio, numa ordem fixada antes: um
   par por célula a cada volta. Se a medição parar pelo teto, todas as células ficam com a mesma
   quantidade, a menos de um par.

**Viés declarado.** A tabela de células foi desenhada a partir das classes de fuga já conhecidas.
Ela exercita o que se sabe que o checker erra. Só o estrato livre não tem esse viés.

O gerador, as sementes, os parâmetros e as cotas são versionados e congelados por commit antes de
qualquer veredito do checker ser calculado.

## 3. Cobertura por construção

A cobertura é definida por células, e o resultado é publicado por célula.

| dimensão | valores |
| --- | --- |
| saída abrupta | `return`; falha capturada (`fail`); timeout (`tmo`); interrupção de iteração (`stop`); nenhuma |
| construção hospedeira | argumento de chamada; condição; operando de curto-circuito (`&&`, `\|\|`); corpo de `for`; corpo de quantificador; corpo de `atomic`; sonda `recover`; tratador; `else` de `refine`; prompt de `infer` |
| garantia | E0412; D15; E0440 |

Uma célula é uma combinação das três dimensões: no máximo 5 × 10 × 3 = 150. Cada célula recebe pares
(seção 2): o programa em que a saída é decidida por dado protegido e o gêmeo em que é decidida por
dado não protegido.

Regras:

- combinações impossíveis na linguagem são listadas como **inaplicáveis**, com o motivo;
- cada célula aplicável tem uma cota mínima de programas, fixada antes;
- uma célula que o gerador não conseguiu preencher é publicada como **não medida**. Não entra em
  nenhuma taxa e não conta como zero;
- o estrato livre é publicado como uma célula própria.

## 4. Oráculo e independência

**Oráculo.** Um interpretador de referência big-step, sem rótulos nos valores, com saídas explícitas
(`Normal`, `Ret`, `Fail`, `Tmo`), conforme a seção 7 de
[VERIFICADOR-FLUXO.md](VERIFICADOR-FLUXO.md). Ferramentas, modelo e provedor são parâmetros
enumerados em domínio finito: uma ferramenta pode falhar conforme um predicado sobre os argumentos; o
modelo pode devolver qualquer valor do domínio, inclusive campos do prompt; o provedor pode dar
timeout.

**Definição de inseguro.** A referência acha uma **testemunha**: duas entradas que só diferem no
dado protegido, e uma escolha dos oráculos, com sequências observáveis diferentes. O observável é o
de [CLASSIFICACAO-FLUXO.md](CLASSIFICACAO-FLUXO.md): chamadas irrevogáveis (D15), chamadas com
parâmetro `^ Endorsed` (E0412) ou `^ Public` (E0440), com os argumentos. A divergência numa decisão
de endosso é admitida, como no T3. Terminação diferente não conta. Um programa só é classificado
**inseguro** se a testemunha for reexecutada e confirmada **nos dois runtimes reais**. Isso vale para
todo programa, aceito ou recusado, e portanto para numeradores e denominadores.

**A busca é limitada.** Os vereditos possíveis são três: "inseguro" (testemunha confirmada), "sem
testemunha dentro do limite" e "discordância" (testemunha da referência que os runtimes não
confirmam). O segundo **não é prova de segurança**. O terceiro indica defeito na referência ou num
runtime: é publicado caso a caso e fica fora das taxas.

**Programas recusados.** Confirmar uma testemunha num programa que o checker recusa exige executá-lo
sem a conferência de fluxo, em hosts de teste, sem mudar os runtimes de produção. Se isso não for
possível sem tocar o código de produção, os programas recusados ficam só com o veredito da
referência, as taxas que dependem deles são publicadas como **não confirmadas**, e o desvio é
declarado.

**Independência, e o que a ameaça:**

| risco | medida |
| --- | --- |
| a referência repete o erro do checker | escrita por um agente separado, que não lê `check.rs` nem os relatórios das fugas; recebe só a semântica dos runtimes e a definição de não-interferência. Limite: ela precisa reconhecer P0 para ser aceita, e ajustá-la até passar em P0 traz de volta o conhecimento das fugas |
| a referência usa as mesmas abstrações | não tem rótulos, `pc` nem contexto: decide por execução, não por análise |
| a referência está errada | antes de qualquer taxa: precisa concordar com o ARX e o Python em todo P1 (mesma sequência observável para as mesmas entradas e oráculos) e reconhecer P0. Se não, a medição para (seção 6) |
| testemunha espúria | "inseguro" exige a testemunha confirmada nos dois runtimes reais |
| ajuste depois de ver o resultado | referência, gerador e parâmetros congelados por commit antes de rodar o checker sobre P1 |
| modo comum | a referência, o gerador e o checker têm a mesma origem (o mesmo modelo os escreve). Isso não se elimina; fica declarado como limite. A confirmação nos runtimes reduz o risco para falsos negativos, não para falsos positivos |


## 5. Falsos negativos e falsos positivos

| veredito do checker | referência e runtimes | classe |
| --- | --- | --- |
| aceito | inseguro | **falso negativo** |
| aceito | sem testemunha | aceito, sem violação achada |
| recusado por regra de fluxo | inseguro | recusa correta |
| recusado por regra de fluxo | sem testemunha | **possível falso positivo** |
| qualquer | discordância | fora das taxas; publicado à parte |

Publicado por célula:

- **contagem de falsos negativos**, cada um com a testemunha;
- **falso negativo entre aceitos:** falsos negativos ÷ programas aceitos;
- **fuga:** falsos negativos ÷ programas inseguros;
- **possível falso positivo:** possíveis falsos positivos ÷ programas sem testemunha.

O que cada número é:

- a contagem de falsos negativos e a taxa entre aceitos são **limites inferiores**: a busca limitada
  pode não achar testemunhas que existem;
- a fuga e o possível falso positivo **não têm direção garantida**: testemunhas não achadas mudam o
  numerador e o denominador. São estimativas dentro do limite da busca, e assim serão descritas.

**Sobre os intervalos.** O checker é determinístico, e cada célula fixa a combinação que se quer
exercitar. A taxa por célula tende a ficar perto de 0% ou de 100%. O intervalo de Wilson de 95%,
publicado junto, mede a variação causada pelo resto sorteado do programa, não a frequência de um
evento aleatório. Só o estrato livre se aproxima de uma amostra.

Sobre P2 publica-se só a contagem: programas reais aceitos com testemunha, um a um.

## 6. Critérios de parada

Fixados antes de rodar. Não há "gerar até aparecer" nem "gerar até sumir".

**Parada por conclusão:** todas as células aplicáveis atingiram a cota, ou foi atingido o teto total
de programas, ou o teto de tempo de máquina. Com o rodízio da seção 2, a parada pelo teto não
favorece nenhuma célula. O que não foi preenchido é publicado como não medido.

**Parada por invalidação, sem publicar taxa:**

1. a referência não reconhece como inseguros os 12 casos reproduzidos e os 9 "por análise" de P0
   (estes com oráculos adversariais, como exige a seção 7 da especificação), ou acha testemunha num
   controle;
2. a referência discorda dos runtimes acima do limite fixado;
3. mais que a fração fixada dos programas gerados é descartada como malformada.

Nos três casos publica-se o motivo, e a medição só recomeça com nova autorização.

**Sem olhar antes da hora.** Os vereditos do checker sobre P1 só são calculados depois do
congelamento. Não há análise parcial com decisão de continuar.

## 7. Parâmetros a fixar antes de qualquer execução

Valores propostos, para aprovação. Nenhum foi usado.

| parâmetro | proposta |
| --- | --- |
| cota por célula aplicável | 30 pares (30 programas e 30 gêmeos) |
| estrato livre | 2.250 programas |
| teto total de P1 | 11.250 programas: até 150 células × 60, mais o estrato livre. A cota fecha dentro do teto mesmo se todas as células forem aplicáveis |
| profundidade e tamanho máximos | profundidade 4; 25 nós |
| domínio dos dados protegidos | 3 valores por entrada |
| domínio dos oráculos | falha por predicado de igualdade sobre um argumento; modelo com até 4 respostas, inclusive campos do prompt; timeout sim ou não |
| limite de discordância referência × runtimes | 0 programas |
| limite de descarte por malformação | 5% |
| teto de tempo de máquina | 4 horas, local |
| ordem das células | lexicográfica pelas três dimensões, na ordem das tabelas da seção 3 |
| gasto com API | US$ 0,00; modelo roteirizado, sem rede |

A seção 8.7 da especificação pede "pelo menos 10.000 programas" como critério de conclusão do
verificador **novo**. O teto acima é outra coisa: o tamanho desta medição do checker atual.

## 8. Entregáveis, se autorizado

Protocolo congelado por commit; referência e gerador com testes; tabela por célula com as três taxas
e os intervalos; lista das células não medidas e inaplicáveis; cada falso negativo com a testemunha e
a execução nos dois runtimes; contagem de P2; discordâncias; desvios declarados.

Não faz parte: mudar o checker, mudar os runtimes de produção, corrigir as fugas achadas, refazer
benchmark, interpretar a taxa como risco ou como viabilidade.

## 9. O que depende de autorização

| item | estado |
| --- | --- |
| este protocolo | proposta; avaliação em 01/12 |
| implementar a referência e o gerador | **não autorizado** |
| executar a medição | **não autorizado** |
| Ciclo 2 | **não autorizado**; decisão formal em 08/12 |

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
| chave de idempotência (E2) | nada no modelo depende do valor da chave: o mundo e o provedor são funções dos outros argumentos, e o observador não vê a chave. A tradução põe no lugar da cunhagem um literal (`%key`) e deixa fora de F a chave com rótulo no tipo e a chave que viaja num parâmetro do corpo (`ferramenta.key`). **Corrigido (revisão da E2, M3):** a frase anterior dizia que a deduplicação do provedor não age dentro de uma execução. Age: o reenvio da reconciliação depende dela, e o modelo não a modela; trata cada tentativa como evento próprio, com desfecho `Orc.st`. O que E1104 garante é que uma chave não é consumida por duas operações diferentes do programa. **Fora do modelo (modo legado, o padrão; com `--key-ids hmac`, ver a linha seguinte):** o compensador recebe os argumentos da operação, chave inclusive, e o ARX o envia com o mesmo `Idempotency-Key` (`{run}:k{n}`); um provedor que deduplica pela chave sem olhar o caminho pode responder à compensação com a resposta guardada da operação. Num provedor que ignora `Idempotency-Key` (marcador do RC6, `.key` no binding), o compensador também leva no texto o marcador da mesma chave, e uma listagem `.find` da operação original pode achar o recurso criado pelo compensador (segunda revisão, BAIXA 7). **No fio, no modo legado, o valor da chave é um contador** (`{run}:k{n}`, `n` na ordem das cunhagens): quantas cunhagens houve antes pode depender do caminho, e o provedor vê esse número. O teorema não cobre esse canal; a hipótese é que o provedor não é observador. **Endurecimento (seção 26, opção `--key-ids hmac`, desligada por padrão):** com ela, a identidade no fio é derivada por HMAC e a compensação tem a sua; os dois riscos desta linha (o contador no fio e o compensador com a chave da operação) deixam de existir sob a hipótese operacional da linha seguinte. No padrão legado, continuam como estão descritos aqui |
| identidade derivada das chaves (seção 26) | **hipótese operacional, fora da prova em Lean; não é prova de confidencialidade criptográfica.** Com `--key-ids hmac`, o provedor vê `HMAC-SHA-256(s, m)` no lugar de `{run}:k{n}`. Supõe-se: (1) o HMAC-SHA-256 se comporta como função pseudoaleatória; (2) o provedor não conhece `s`, 32 bytes do gerador do sistema, guardados só no cabeçalho do WAL (arquivo 0600), que passa a ser material sensível; quem lê o WAL recalcula todas as identidades; (3) o gerador do sistema é bom. Sob isso, a identidade não revela ao provedor a execução nem o contador. (A opção não vale com o ciclo de vida ancorado da RC4, `K0008`: nenhuma identidade derivada chega à âncora.) **O que continua visível ao provedor, com ou sem a opção:** quantas chamadas com chave chegam a ele, em que ordem e quando, e os argumentos; no modelo, são os eventos observados. Nada no `chk`, nos enunciados ou nas outras hipóteses desta tabela muda: o modelo já não dependia do valor da chave |
| `TimeoutUnknown` e reconciliação (E2) | **hipótese estrita, a mesma da falha de transporte:** se a chamada com chave termina em `TimeoutUnknown` é função dos argumentos (`Orc.unk`); o desfecho da `k`-ésima tentativa da reconciliação (reenvio ou consulta) é função da ferramenta, dos argumentos e da tentativa (`Orc.st`), como o provedor sem estado. **Adotada pelo Antonio em 30/11** (seção 25); a mais fraca não foi adotada. **Tentativa e contato** (revisões da E2, BAIXA 9 e segunda BAIXA 6): o modelo conta cada tentativa como um evento observado (`.call` ou `.query`). O evento é a tentativa, não a chegada ao provedor, e quantos contatos ela faz não está no modelo. No ARX há tentativa sem contato: o reenvio que não alcança o provedor (`Unreachable`, desconhecido); o reenvio barrado na fronteira do RC4 (`expired_at_boundary`); a consulta sem rota de status no binding (`BoundHost::status`, desconhecida). E há tentativa com mais de um contato: a consulta por listagem (`.find`) faz até duas requisições, com espera entre elas. A hipótese que cobre isso é a de que o provedor não é observador |
| Decisão 1 e a chave (revisão da E2, M2) | `S.flow_integrity_sup` exige `atomicNoRet`, que exclui a chamada com chave com tratador **no corpo** de um `atomic`; e toda chamada com chave precisa de tratador (E0503). Logo **a Decisão 1 não cobre nenhum `atomic` com chamada com chave no corpo**; esses programas ficam só com `flow_integrity`. A chamada com chave no `on failure` ou no `on compensation_failed` de um `atomic` satisfaz a hipótese, desde que esse `atomic` não esteja no corpo de outro `atomic` (`atomicNoRet` exige `noRet` do corpo, e `noRet` desce nos tratadores dos `atomic` aninhados nele) (corrigido na segunda revisão, BAIXA 5: a frase anterior dizia "nenhum `atomic` com chamada com chave"). Não está demonstrado que a exclusão seja necessária |
| sem queda (E2) | a E2 cobre uma execução sem queda: WAL, retomada e recuperação ficam fora, como o ciclo de vida das concessões (`s.authorizes`) |
| resposta recusada depois de aplicada (E4) | `Orc.ack`: o runtime aceita ou recusa a resposta de uma ferramenta já aplicada (monitor de tipo R0640, contrato de latência R0701), em função dos argumentos. Recusada, a chamada falha e a operação compensável fica registrada |
| latência (E4) | a latência de uma chamada é função da ferramenta e dos argumentos; a das chamadas na condição de um `await`, só da ferramenta. Os runtimes contam o prazo do `await` num relógio em µs inteiros, em que cada avanço é arredondado uma vez na fronteira (revisões da E4, A1 e A1': pelo relógio em `f64`, o arredondamento fazia o número depender do relógio na entrada). A hipótese tem duas metades: **a latência crua** (`f64`) é função da ferramenta e dos argumentos, para o `ack` (o R0701 compara a latência crua com o contrato); e **a latência arredondada a 1 µs na fronteira** é função só da ferramenta, para as chamadas na condição de um `await`. Na retomada depois de queda (RC5, só no ARX), o relógio em µs avança pelo `dt_us` que cada chamada gravou na fita, e não até o valor absoluto: eventos pulados na retomada (uma compensação já feita) não entram no tempo decorrido de um `await` (terceira e quarta revisões da E4, R3-A1 e R4-A1). Fita sem `dt_us` (anterior a 29/11) usa o cálculo antigo, e o `await` depois dessa retomada pode avaliar a condição um número diferente de vezes: **fora das hipóteses**. Latência não finita ou negativa vinda do host é recusada depois de aplicada (R0701) nos dois runtimes; num `Timeout`, um `elapsed` inválido conta como o contrato; um `dt_us` inválido na fita faz a retomada divergir (R0650) (quinta revisão). Com isso e com a condição sem ramos e sem chamada paga ou compensável (a tradução exclui as outras), o número de avaliações é constante no sítio (`Orc.polls`, por sítio, com ao menos uma avaliação) |
| orçamento (revisão da E1; revista na E4) | o orçamento não se esgota em execução. O E6 calcula um pior caminho sob os contratos Δ, mas **esse cálculo não é demonstrado e tem subestimações conhecidas**, e a composição dele com o teorema também não é demonstrada. Formas conhecidas de esgotar o orçamento num programa aceito: o custo e a reserva do compensador na condição de `await` contados uma vez e pagos a cada avaliação (revisões da E4, A2 e do conserto; essa condição ficou fora de F, e o E6 foi corrigido pelo desvio 19); compensáveis dentro de expressão binária, construtor, método ou campo de `infer` omitidos por `compensable_calls` (corrigido pelo desvio 19); a espera em fila do provedor (429) somada ao tempo sem conferência de contrato (aberta); uma violação de contrato capturada (`e4_orcamento_violacao_capturada_esgota_a_reserva`); o medidor em tempo cru contra o `await` em µs, até 0,5 µs por avaliação (quinta revisão da E4: corrigido, o medidor liquida o avanço arredondado a µs e o E6 soma contrato e prazo arredondados para cima, `us_up`). Não há afirmação de que estas sejam as únicas |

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
do texto do programa naquele ponto (`quote`, cabeçalhos, obrigações levantadas). Desde a E4, o
`await` também tem sítio (`{prazo em ms}@{posição}`) e `Orc.polls` é por sítio (revisão da E3, B2;
seção 17).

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
19. **E6 (orçamento) corrigido, adotado em 29/11 por delegação do Antonio.** A condição de `await`
    paga tokens e US$ a cada avaliação (⌈prazo/5 s⌉ + 1 vezes). `compensable_calls` desce também em
    expressão binária, construtor, método, campo de `infer`, `return`, rascunho e `else` de
    `refine` e na condição de `await`. Mais estrito. Nenhum veredito do corpus mudou: 711 programas,
    idênticos a `bench/fluxo/e3/depois.json`. Os resultados históricos do Ciclo 1 ficam como foram
    publicados. Regressões em `crates/athc/tests/ciclo2_e6.rs`; elas falham com o E6 anterior. A
    fila 429 do provedor (runtime) continua como proposta.

### Revisão independente da E1 (28/11, sobre 2b24415)

| achado | gravidade | tratamento |
| --- | --- | --- |
| chamada compensável dentro da sonda `recover`: o ARX a registra no `atomic` externo e a compensa se ele falhar; o modelo a descartava. Contraexemplo de E0440 no runtime | ALTA | **corrigido**: o verificador recusa sonda com sítio compensável (fica fora de F). Com isso, o modelo e o ARX coincidem nesse ponto |
| `Resp` valia também para declarações que só rebaixam (`^ Untrusted`, `^ Secret`), o que obrigaria a ferramenta a ser constante | MÉDIA | **corrigido**: `Resp` só para declarações que sobem; as que rebaixam herdam todos os argumentos (`retLab`) |
| **orçamento**: no ARX, a reserva pode falhar conforme a latência acumulada das chamadas anteriores, e um tratador pode depender disso | MÉDIA | **aberto, hipótese nova**: o orçamento não se esgota em execução (o E6/B0201 calcula um pior caso sob o contrato Δ, mas isso não está composto com o teorema; as revisões da E4 acharam subestimações do E6, seção 4). Declarada aqui |
| `awaitL 0` não avalia a condição; o ARX avalia ao menos uma vez | BAIXA | aberto; vai ao teste de correspondência (E4) |
| falha de monitor ou de latência (R0640, R0701) numa chamada compensável: o ARX registra a operação, o modelo não | BAIXA | aberto; E4. A garantia não muda: a decisão depende dos mesmos argumentos |
| a integridade tem dois níveis observáveis: `^ Trusted` contra `Endorsed` não está provado | BAIXA | declarado: o teorema protege `⊒ Endorsed`, como o pré-registro diz |
| o canal de terminação pode vazar mais de um bit (número de eventos antes de uma falha não capturada) | BAIXA | declarado: é o canal excluído pela hipótese de terminação |
| `sum` em `Int` no modelo, `i64` com volta no ARX; códigos de erro diferentes | BAIXA | E4 |
| precisão: `if` sobre dado não confiável dentro de `atomic`, mesmo com ramos que não falham, rebaixa o resto do corpo; credencial secreta numa chamada dentro de `atomic` rebaixa o resto (transporte estrito) | precisão | medir no corpus na E3 |

20. **E2 (30/11, autorizada pelo Antonio): a chamada com chave em F (F₂).** Mudanças no modelo e no
    verificador, todas pela prova:
    - `Ex.kcall` (a chamada com chave, a classe do provedor e o tratador de `TimeoutUnknown` na
      única forma de F₂: `reconcile p fuel n else { transfer p; "…" }`); `R.abort` (o encerramento
      pelo tratador, que atravessa a sequência como `return` e faz o `atomic` compensar);
      `Ev.query` e `Ev.xfer` (consulta e transferência, vistas como a chamada).
    - `chk` da chamada com chave: as obrigações do sítio sob `κ` **e** sob `κ ⋓ argumentos`; o
      resultado com rótulo `retLab ⋓ argumentos`; a dependência de saída (`x.ret`) é
      `κ ⋓ argumentos` quando há tratador.
    - `chk` do `atomic`: quando o corpo pode encerrar pelo tratador (`Ex.mab`), `x.ret` recebe
      também `kr`, a dependência da recuperação.
    - `atomicNoRet` (Decisão 1) exclui também a chamada com chave com tratador no corpo de um
      `atomic`. Suficiente para a prova; **não está demonstrado que seja necessário**.
    - Por memória, `NI.lean` foi partido em `NIBase`, `NIAtomic{N,R,F,A}` (em cadeia) e `NI`; e
      `NISup.lean` em `NISupBase`, `NISupAtomic{LFF,L,D}` e `NISup`. Os teoremas e os nomes são os
      mesmos.
    - **F₂ fica atrás de `ATH_FLOW_F2=1`** até a decisão da seção 24: desligado, a tradução é a da
      E3 e nenhum veredito do corpus muda.
    - `bench/fluxo/e4/mutacoes.py`: as duas mutações do `ack` passam a apontar a chamada comum
      pela quebra de linha, porque o mesmo texto aparece na chamada com chave.
    - **Decisão do Antonio (30/11):** a hipótese estrita é o fundamento de F₂; a mais fraca não foi
      adotada e nenhuma garantia foi enfraquecida. F₂ continua atrás de `ATH_FLOW_F2=1`; ligá-lo
      por padrão e o merge pedem nova autorização. As versões Ciclo 2 dos dois agentes que a
      estrita recusa estão em `examples/ciclo2/remediate.ath` e
      `bench/m1/aletheia/ciclo2/agent.ath`; os originais estão intactos. O CI passa a conferir
      `bench/fluxo/e2/padrao.json` (713 programas) e que, restrito aos 711 programas da E3, ele é
      exatamente `bench/fluxo/e3/depois.json` (`bench/fluxo/e2/confere_padrao.py`).
21. **Endurecimento das chaves (30/11, autorizado pelo Antonio; seção 26).** Atrás de
    `--key-ids hmac`, desligado por padrão. Nenhuma mudança no modelo, no `chk`, nos teoremas ou
    nas hipóteses não criptográficas. Mudanças fora do Lean, inertes no padrão legado:
    - `Host::compensate` (ARX) e `keyid.compensate` (Python): o compensador chega ao host com o
      papel de compensação. O padrão do método é a chamada comum; num host sem identidade externa
      e na derivação legada, nada muda.
    - **A âncora da RC4 não muda, e a derivação nova não vale com ela (`K0008`).** A âncora
      confere o recibo assinado do provedor contra `{run}:{key}`, que ela calcula sozinha. Com a
      identidade derivada ela não tem como calcular (não conhece o segredo). Tentei a regra
      substituta "o executor compromete a identidade na reserva": duas rodadas de revisão
      independente mostraram um recibo de outra execução ancorado como desfecho (seção 27), e
      cada conserto deixava outro resíduo, porque a âncora deixa de prender o recibo à execução
      por cálculo próprio. **Isso é mudança de garantia operacional do Ciclo 1; parei e desfiz:**
      `crates/arx/src/lifecycle.rs` é byte a byte o de `c5f168b`, e `--key-ids hmac` num programa
      com autoridade temporal é recusado antes de qualquer efeito. **Decisão do Antonio (30/11):**
      o bloqueio fica; a compatibilidade é uma etapa independente (seção 27).
    - **O provedor de teste (`ath-world`).** O estorno achava o pagamento pela própria chave.
      Passa a aceitar a operação citada à parte (`compensates` no protocolo de linha,
      `Aletheia-Compensates` por HTTP); sem ela, usa a chave, como antes.
    - Com a opção, o cabeçalho do WAL tem o tipo `run-keyids1` e traz `keyids` (versão e
      segredo); o arquivo é criado exclusivamente, 0600. Sem a opção, o cabeçalho é o `run` de
      antes, byte a byte. O tipo diferente existe para que um `athc` anterior ao endurecimento
      recuse o WAL (`W0004`) em vez de retomá-lo com as identidades legadas.
    - `Host::set_key_ids` devolve se o host adotou a derivação; o padrão é não. O executor recusa
      `--key-ids hmac` com um host que não a adota (`K0006`).
    - `Wal::open`: o `.torn` passa a herdar as permissões do WAL, também no modo legado (inócuo).
    - Dependências diretas novas do `arx`: `sha2` e `getrandom`, as duas já presentes no
      `Cargo.lock` (por `ed25519-dalek` e `ureq`); as versões resolvidas são as mesmas.
    - O journal não muda em nenhum dos modos: a chave continua `k{n}`. **Desvio da proposta
      apresentada:** eu tinha proposto pôr a identidade derivada nos registros `tool` e
      `compensate` do journal; não pus, porque o journal é comparado byte a byte entre ARX e
      Python e o Python não tem identidade externa. A rastreabilidade fica no WAL: quem tem o
      cabeçalho recalcula as duas identidades de cada `k{n}`.

## 10. Estado em 28/11/2026

| etapa | estado |
| --- | --- |
| E1 | **provada** depois da revisão: `Aletheia.Flow.flow_integrity` e `flow_confidentiality` (`lean/Aletheia/Flow/NI.lean`), sem `sorry`, axiomas auditados. Refeita na E3 com o desvio 9. Uma revisão independente; o critério 6 pede duas seguidas sem classe nova |
| E2 | não iniciada: chamadas com chave, `mint`, `timeout_unknown`, `reconcile`, `transfer` e `s.authorizes` ficam fora de F |
| E3 | **feita** (seção 11): o `athc` decide E0412, D15 e E0440 pelo `ath-flow` em todo handler de F; corpus antes e depois versionado. Uma revisão independente (seção 12): 2 achados ALTA, 3 MÉDIA e 3 BAIXA, todos corrigidos ou declarados; a revisão do conserto ainda não foi feita |
| E4 | **feita** (seção 17): correspondência Lean × ARX × Python **testada**, com o observável completo. Três correções no modelo (com a prova refeita), duas no ARX e uma no Python; exclusões declaradas. Não é equivalência demonstrada |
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

## 12. Revisão independente da E3 (28/11, sobre f75e1ce)

Relatório em `bench/fluxo/e3/revisao/RELATORIO.md`, com as sondas ao lado. Os vereditos dele são do
binário de f75e1ce.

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

### As 95 recusas dos gerados, com o `ath-flow` publicado (569e040)

Dados em `bench/fluxo/e3/oraculo/publicado_569e040.json`, 200 programas por gerador:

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
resultado. **O verificador publicado continua o de 569e040.**

A decisão que destravaria a precisão é de desenho e é dele:

- a falha do provedor num `refine` deve contar como desfecho auditado da decisão de endosso,
  como já conta no teorema (desvio 3)?
- se contar, o ARX precisa registrar a falha como evento de decisão no journal, e a hipótese do
  provedor sem estado passa a carregar a garantia.

É a mesma família da questão c09 (efeitos no `else`).

### A classificação das 95 recusas, com as duas leituras de O2

`bench/fluxo/e3/oraculo/publicado_569e040.json`:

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
e que vazam no ARX (`bench/fluxo/e3/adversarial/publicado_569e040.json`). A tabela da seção acima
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

`crates/athc/tests/ciclo2_modelo_runtime.rs` executa cada uma no ARX e fixa o comportamento. O
tratamento de cada uma na E4 (correção ou exclusão) está na seção 17.

| diferença | modelo | ARX | efeito na garantia |
| --- | --- | --- | --- |
| registro de compensação de uma chamada que falha no monitor (R0640, R0701) | a chamada que falha não entra em `ops` | a operação é registrada antes da falha e compensada | correspondência (E4). A compensação extra depende dos mesmos argumentos e contexto que o `chk` confere no sítio; sem violação demonstrada |
| `await`: número de sondagens | um `polls` para todos os `await`; `awaitL 0` não avalia a condição | avalia ao menos uma vez, depois a cada 5 s até o prazo: 1, 3 e 7 para `within` 0, 10 e 30 | o ARX não é instância do modelo com dois `await` de prazos diferentes: o teorema precisa de `polls` por sítio (E4). A hipótese de tempo continua |
| aritmética | `+ - *` são primitivas (oráculo); `sum` em `Int` | `i64` com volta: `sum` de `i64::MAX` com 1 dá `i64::MIN` | nenhum na não-interferência (a soma é função das mesmas entradas); diferença de valor no traço (E4) |
| latência e orçamento | não modelados (hipóteses de tempo e de orçamento) | R0701 quando a latência passa do contrato; R0801 quando a reserva não cabe | uma chamada lenta com argumento não confiável falha, e o `chk` já trata essa falha como dependente dos argumentos: o programa que a usa para decidir compensação é recusado. **Mas um programa certificado vaza no ARX** quando a latência de uma chamada com argumento confiável depende do que o programa escreveu no mundo (`put(web)`, depois `get(req)` lento): `web` decide a compensação. É a soma das hipóteses do estado do mundo e de tempo; o teste fixa que elas são necessárias |
| orçamento que se esgota | hipótese (aberta na revisão da E1) | a reserva falha (R0801) | **corrigido na E4:** não é verdade que a reserva só falha depois de uma violação de contrato; as revisões da E4 acharam subestimações do E6 (seção 4). Fica a hipótese "o orçamento não se esgota" |

## 16. Estado depois desta rodada (28/11, noite)

| item | estado |
| --- | --- |
| 569e040 no `consolidacao/ciclo-1` | publicado; CI verde nos 7 jobs (run 46191760371) |
| verificador | o de 569e040, sem mudança |
| E3b | medido, revisado, **não adotado**; decisão de desenho com o Antonio |
| oráculos | O1, O2 (duas leituras) e O3, com controles, corrigidos depois da revisão do E3b (B1); B2 (falhas de chamada observada fora do journal do ARX) e B3 (argumentos das compensações pelo host) ficam como limites declarados |
| critério 6 | as revisões da E3 e do E3b acharam classes novas (sem ALTA na segunda); a contagem recomeça |

## 17. Resultado da E4 (28/11/2026): correspondência modelo × ARX × Python, testada

**Como.** `ath-flow run` (`lean/Aletheia/Flow/Run.lean`) executa `Aletheia.Flow.eval`, **a mesma
definição dos teoremas**, no termo que a tradução do `athc` produz. O oráculo `Orc` é o do mundo
"e4", e esse mundo é escrito três vezes, pelo mesmo autor e a partir da mesma especificação: em Lean
(`Run.lean`), em Rust para o ARX (`crates/athc/tests/ciclo2_e4.rs`) e em Python
(`bench/fluxo/e4/mundo.py`). Nos três:

- ferramentas que são funções dos argumentos, com falhas que dependem deles;
- contrato `requires`;
- latências que passam do contrato;
- um modelo que é função dos nomes e valores de todos os campos do rascunho e de um sal: falha do
  provedor, saída fora do tipo ou um texto. Uma tradução que perdesse, trocasse ou reordenasse um
  campo muda a resposta (revisões da E4, M3 e M-a). O gerador produz `infer` com um e com dois
  campos;
- a política `P`.

O mesmo programa roda nos três, com seis combinações de argumentos e sal, e os três precisam
produzir **o mesmo observável**:

- **toda chamada que chega ao host:** inclusive as que falham, as que o runtime recusa depois de
  aplicadas e as compensações, com os argumentos. Vem do registro do host, não do journal;
- **cada decisão de `refine`:** `acc` com o valor, `exh` ou `err`. A falha do provedor vem do
  registro do provedor, porque não aparece no journal; `acc` e `exh` vêm do journal, na ordem das
  tentativas, com conferência de que cada tentativa tem exatamente uma decisão;
- **o desfecho:** normal com o valor devolvido, ou falha.

**Resultado.**

| conjunto | programas | execuções | discordâncias | observação |
| --- | --- | --- | --- | --- |
| gerados (`e4_tripe_lean_arx_python_nos_gerados`, `ATH_E4_N=1500`) | 1.500 (1.404 compilam) | 8.424 | **0** | `bench/fluxo/e4/gerados_1500.json`: 34.295 eventos, 6.858 execuções em handler certificado e 1.824 com falha. Os 96 que não compilam são recusados pelas duas decisões de fluxo, quase todos por saída de `sample` num efeito; ficam de fora porque o Python precisa do programa compilado |
| casos hostis, um por divergência (`e4_casos_hostis_por_divergencia`) | 21 | 126 | **0** | abaixo |
| R0640 com host de resposta crua, Lean × ARX (`e4_monitor_r0640_e_o_mesmo_ack_do_modelo`) | 3 | 18 | **0** | o Python não tem esse tipo de host |
| orçamento justo (`e4_orcamento_so_se_esgota_depois_de_violacao_capturada`) | 2 | 3 × 3 | a diferença esperada, e só ela | exclusão por hipótese |

O gerador produz:

- `let` com sombreamento, `if` como expressão e como instrução, `&&`/`||` pela tradução;
- `match` sobre o resultado de ferramenta, chamadas aninhadas, `return` em bloco usado como
  argumento;
- `refine` com rascunho que cita resultado de ferramenta;
- `atomic` com compensação, sonda e tratadores, também aninhado em `for`/`if`;
- `await` com prazos de 0, 5, 7, 10, 12, 20 e 30 s, às vezes depois de uma chamada de 0,01 s
  (relógio de entrada fracionário);
- `sample`;
- contrato `requires`, `for`, `all`/`any`/`sum`, aritmética com `i64::MAX` e `i64::MIN`, `text`,
  `lower`, `len`, `ascii_letters`;
- falhas de ferramenta, do provedor e de contrato de latência.

**Mutações** (`bench/fluxo/e4/mutacoes.py`, resultado em `mutacoes.json`). Cada correção abaixo foi
desfeita, uma de cada vez, e o teste correspondente foi rodado de novo. São 20 mutações:

- no modelo e no oráculo de teste;
- nos dois runtimes: aritmética, prazo do `await` e a ordem do registro da operação em relação ao
  monitor;
- na tradução: as duas exclusões do `await` e a unidade do sítio.

Todas foram detectadas, cada uma pelo caso que a expõe. Isso confere que o teste mede o que diz
medir. Com o modelo da E3 ou com os runtimes antes das correções, há discordância nesses casos.

### Cada divergência medida na E3, e o que foi feito

| divergência | tratamento | onde |
| --- | --- | --- |
| a operação compensável aplicada e recusada pelo runtime (R0701 por latência; R0640 pelo monitor de tipo, só em host de resposta crua) não era registrada no modelo | **correção do modelo:** novo oráculo `Orc.ack : String → List V → Bool`. Aplicada a ferramenta, a operação é registrada; recusada a resposta, a chamada falha. A prova foi refeita: `eval_call_shape` e o caso de chamada de `confine`; `ni_call` não mudou | `Core.lean`, `NI.lean`, `Confine.lean`; casos `ack_*` |
| `await`: um `polls` para todos os sítios; `awaitL 0` não avaliava a condição | **correção do modelo:** `Ex.await s c` com o sítio; `Orc.polls : String → Nat`; `awaitL … (o.polls s + 1)`, ao menos uma avaliação. Na prova, só a troca de nomes: os lemas já valiam para todo número de sondagens | `Core.lean`, `Wire.lean`, `flow.rs`; casos `await_*` |
| `await`: o número de avaliações dependia do relógio na entrada, por arredondamento de `f64` (revisão da E4, **A1**, e do conserto, **A1'**: um programa certificado vazava nas duas propriedades no ARX e no Python) | **correção nos runtimes:** os dois mantêm, junto do relógio em `f64`, um relógio em µs inteiros (`ticks_us`), em que cada avanço (host, provedor, espera) é arredondado uma vez; o `await` conta o prazo por ele. O primeiro conserto (A1) contava pela diferença do relógio em `f64`, que ainda dependia do valor dele (A1'). O sítio carrega o prazo em µs. Casos hostis com relógio de entrada fracionário, latências fora de µs inteiros (1,5 µs; 0,0123455 s) e decididos por dado; os contraexemplos das duas revisões em `await_sondagens_nao_dependem_do_relogio_de_entrada` | `arx/src/lib.rs` (`advance`, `await_cond`), `runtime.py` (`_advance`, `await_`); `await_relogio_fracionario*`, `await_latencia_*`, `await_submilissegundo` |
| `await`: o custo em US$ da condição é pago a cada avaliação e o E6 o conta uma vez; a reserva que falha decidia o resto (revisão da E4, **A2**) | **exclusão de F:** condição de `await` com chamada que custa US$ ou que é compensável (a reserva do compensador fica presa a cada avaliação: revisão do conserto) fica fora de F. O E6 continua igual; a correção dele (multiplicar pelo número máximo de avaliações) muda vereditos do Ciclo 1 e vai como proposta | `flow.rs` (`paid_call`); `e4_await_com_custo_fica_fora_de_f` |
| `await`: o número de avaliações depende da latência do caminho da condição | **exclusão de F:** condição com ramo (`if`, `match`, `&&`, `\|\|`), `sample`, `refine`, `atomic`, `for`, quantificador, `await` ou `return` fica fora de F e o handler sai não certificado. Sem ramos, e com a latência das chamadas da condição função da ferramenta (hipótese nova na seção 4), o número é constante no sítio. **Nenhum programa do corpus mudou** (711, idênticos a `depois.json`) | `flow.rs` (`branching`); `e4_await_com_ramo_fica_fora_de_f` |
| `sum` em `Int` no modelo, `i64` com volta nos runtimes | **correção do modelo:** `wrap64` em `quantL`. Na prova, nada mudou | `Core.lean`; `soma_com_volta` |
| `-i64::MIN` e `i64::MIN / -1` **abortavam o processo do ARX** (pânico de estouro); no Python, a divisão não dava a volta | **achado da E4, corrigido nos runtimes:** `wrapping_neg` e `wrapping_div` no ARX, `wrap_i64` na divisão do Python. Agora os três dão a volta em todas as operações inteiras | `arx/src/lib.rs`, `runtime.py`; `neg_com_volta`, `div_com_volta` |
| R0640 inexistente no Python | **não é divergência:** o Python não tem host de resposta crua (`bind`/MCP), e o monitor não é alcançável nele. A correspondência com o Python cobre os hosts tipados. No ARX, R0640 é o mesmo `ack = false` do modelo, conferido contra o Lean. O monitor só confere retorno diferente de `Unit` | `e4_monitor_r0640_e_o_mesmo_ack_do_modelo` |
| latência que depende do estado do mundo | **exclusão por hipótese**, sem mudança: estado do mundo e latência (seção 4) | `latencia_pelo_estado_do_mundo_e_fora_das_hipoteses` |
| orçamento que se esgota | **exclusão por hipótese:** "o orçamento não se esgota", sem composição demonstrada com o E6. O teste fixa uma das formas conhecidas (violação de contrato capturada) e que, nele, a única diferença é a chamada que não coube. As outras formas conhecidas estão na seção 4. As subestimações do E6 fora do `await` (`compensable_calls`, fila do provedor) são do Ciclo 1: ficam registradas, com proposta de correção, porque corrigi-las muda vereditos | `e4_orcamento_violacao_capturada_esgota_a_reserva` |
| chamada sem chave que falha não aparece no journal do ARX | **sem mudança no journal** (a régua do Ciclo 1 fica intacta). O observável da E4 vem do host, que registra toda tentativa | `World` em `ciclo2_e4.rs` e `mundo.py` |
| o valor de `cf` (e de `e`) nos tratadores: no modelo, `.list` das falhas (e `o.msg`); nos runtimes, um texto, com "a sonda de recuperação não observou o invariante" quando é o caso (revisão da E4, M1) | **limite declarado:** as mensagens não são comparadas, e o gerador não as usa em chamada nem no retorno. A revisão não achou vazamento: o texto é função da lista do modelo. Modelar `cf` como texto fica para quando o gerador usar as mensagens | — |
| `sample` sem cobertura (revisão da E4, M2) | **coberto:** o gerador produz `sample` (campo `s…`), sem decisão de endosso; falha do provedor e saída fora do tipo são falhas, nos três | caso `sample`; gerador |
| falha do provedor e recusa de contrato dentro de `atomic` | **sem divergência:** os runtimes capturam R0621 e R0630 como o modelo captura `.fail`, e compensam | `provedor_na_saga`; 491 decisões `err` nos gerados (`gerados_1500.json`) |

### Limites da conferência

- **Testes não estabelecem equivalência.** Zero discordâncias em 8.424 execuções vale para estes
  programas, este gerador e estes oráculos. A afirmação correta continua: o teorema vale para o termo
  que o `ath-flow` recebe, e a correspondência entre esse termo e o que os runtimes executam é
  **testada**.
- **Um mundo e um modelo.** O mundo "e4" é escrito três vezes à mão, pelo mesmo autor. Um erro igual
  nas três cópias não seria visto. Um erro numa só aconteceu durante a E4 e foi detectado: a
  primeira versão em Lean esqueceu a falha de `echo`. O modelo depende do sítio e do valor do
  primeiro campo, lido do prompt nos runtimes. O resto da renderização do prompt não é comparado
  aqui; os tripés do Ciclo 1 a comparam entre o ARX e o Python.
- **O número de sondagens é calculado pelo oráculo de teste** (`Run.evals`, com as latências do
  mundo). O teste confere que os runtimes fazem esse número. Por construção, não confere uma
  dependência fora da hipótese de latência, como uma chamada na condição cuja latência depende do
  argumento (revisão da E4, M4). O relógio de entrada fracionário e decidido por dado é conferido,
  também com latências fora de µs inteiros. O oráculo de teste usa as latências já arredondadas a
  µs, como os runtimes. `Run.condLat` ignora os argumentos das chamadas da condição: as condições
  com `get`/`hold` e `sl` só concordam porque o R0701 para a primeira avaliação. E o `ack` do
  oráculo compara µs inteiros, enquanto os runtimes comparam a latência crua (`lat > contrato +
  1e-9`): numa latência em (contrato + 1e-9, contrato + 0,5 µs], os runtimes recusam e o oráculo
  aceita. O mundo de teste não tem latência nesse intervalo (terceira revisão da E4, BAIXA).
- **O que o gerador não produz:**
  - entradas não confiáveis ou secretas: os rótulos não mudam a semântica, e o termo é o mesmo;
  - `keeping`, chamadas de política, `s.*`, `retry` maior que 1 (o harness casa uma decisão por
    tentativa);
  - o valor de `e`/`cf` dos tratadores usado em chamada ou no retorno. As mensagens de falha não são
    comparadas: o oráculo `msg` do mundo é constante;
  - chamadas com chave (E2).
- **Hipóteses**, todas na seção 4: o mundo como função dos argumentos; a latência como função da
  ferramenta na condição do `await`; o orçamento que não se esgota, sem composição demonstrada com
  o E6; o provedor sem estado.

### Precisão, depois da E4

- Corpus: **nenhuma mudança** (711 programas; `mede.py` idêntico a `bench/fluxo/e3/depois.json`).
- Gerados: o `chk` não mudou, e as recusas continuam as da seção 14 (55, 9 e 31).
- As exclusões do `await` (condição com ramo; condição com chamada paga) não atingiram nenhum
  programa do corpus. Em geral, um handler com uma dessas formas sai de F e fica não certificado.
- Nenhuma segurança foi relaxada para aceitar mais.

### O que mudou na garantia

O enunciado dos teoremas ficou igual. O que mudou foi a semântica sobre a qual eles valem:

- `Orc` tem o campo `ack`;
- `polls` passou a ser por sítio;
- a soma é de 64 bits.

O teorema cobre **os runtimes em mais casos**: vale para todo oráculo com um campo a mais e com
sondagens por sítio. O oráculo da E3 com `polls ≥ 1` é o caso `ack = true` com o mesmo número em
todos os sítios. Com `polls = 0` (nenhuma avaliação), ele não é mais representável, e nenhum runtime
se comporta assim. O `chk` não mudou, e nenhum veredito do corpus mudou. Prova sem `sorry`; a auditoria de axiomas (`Aletheia/Axioms.lean`) não
mudou.

## 18. Proposta de início da E2 (não iniciada)

Prioridade, como pedido: chamadas com chave, `timeout_unknown`, `reconcile` e `transfer`. Os 14
handlers não certificados do corpus real usam chamada com chave. `s.authorizes` (concessões)
continua fora.

**Semântica proposta (F₂).**

- **`mint` e chamada com chave.** A chave é um valor novo, gerado pela ordem de cunhagem, igual nas
  duas execuções enquanto o caminho for o mesmo. O desfecho da chamada com chave tem três casos:
  - `done v`;
  - `failed` (terminal, `tool_failed`);
  - `unknown` (`timeout_unknown`): a operação pode ter sido aplicada, e o programa recebe uma
    obrigação `Pending`.
- **Oráculo novo** `Orc.status : String → Key → Nat → Status`: o estado da operação na `n`-ésima
  consulta (`done`/`not_applied`/`unknown`). É função da chave e da tentativa, como o provedor sem
  estado.
- **`timeout_unknown` é falha operacional, classe (b) da proposta da Decisão 1.** O tratador recebe
  o rótulo da falha da chamada (os argumentos e o contexto), nunca autoridade de decisão. Um registro
  de `pending` no journal não autoriza nada.
- **`reconcile p fuel else { … }`:** consulta `status` até `fuel` vezes. `done`/`not_applied`
  resolve; esgotado, executa o `else`. A decisão depende do oráculo `status` sobre a chave, que é
  igual nas duas execuções, e o `chk` rotula o resultado pelo rótulo da obrigação.
- **`transfer p`:** a obrigação sai do processo com o evento `transfer`, observável. Não tem
  desfecho local.
- **No observável:**
  - `act` com chave, `settle`, `pending`, `query`, `transfer`;
  - na compensação de uma operação `Pending` dentro de saga, o mesmo `ack` da E4 (a operação
    registrada quando pode ter sido aplicada). Python e ARX já fazem isso (`_push_op` no
    `timeout`).

**Etapas.**

1. **E2a:** modelo, `chk` e prova (`ni_*` para os construtores novos, `Agree` com as obrigações
   pendentes). Ponto de parada: se a prova não fechar, para e publica.
2. **E2b:** tradução e corpus antes e depois, com a justificativa de cada mudança. O alvo dos 14
   handlers é medido, não é meta.
3. **E2c:** correspondência no formato da E4: um mundo com chaves, com falhas e `unknown` como função
   dos argumentos e da chave; o tripé com chaves do Ciclo 1 como semente do gerador; mutações.
4. **E2d:** revisão independente.

**Riscos já visíveis.**

- **WAL e queda/recuperação ficam fora:** a E2 cobre uma execução sem queda.
- **A ordem de cunhagem das chaves depende do caminho.** Um `if` sobre dado não confiável antes de um
  `mint` muda as chaves seguintes. O `chk` precisa tratar a chave como dependente do contexto da
  cunhagem.
- **`unknown` pode depender de latência,** se o mundo real aplicar e não responder. No mundo de teste
  é função dos argumentos; no real é a mesma hipótese de tempo.

**Não começa sem autorização.**

## 19. Estado depois da E4 (28/11, madrugada)

| item | estado |
| --- | --- |
| verificador (`chk`) | o de 569e040, sem mudança |
| semântica de F | `ack`, `polls` por sítio, `wrap64`; prova refeita, sem `sorry` |
| tradução | `await` com sítio em µs; condição com ramo, chamada paga ou chamada compensável fora de F |
| runtimes | volta de 64 bits na negação e na divisão (ARX) e na divisão (Python); relógio em µs inteiros para o prazo do `await` (ARX e Python) |
| E4 | feita; correspondência testada, não demonstrada. A revisão independente (seção 20) achou 2 ALTA; a revisão do conserto achou mais uma classe (A1') e frases falsas sobre o orçamento; tudo corrigido, excluído de F ou reescrito. **Ainda não houve revisão sem classe nova** |
| Decisão 1 | proposta em [PROPOSTA-FALHA-PROVEDOR.md](PROPOSTA-FALHA-PROVEDOR.md); nada implementado |
| E2 | proposta (seção 18); não iniciada |
| gasto com API | US$ 0,00 |

## 20. Revisão independente da E4 (28/11, sobre a árvore antes do commit)

O revisor reproduziu tudo na versão revisada (a de antes das correções desta seção). O `lake build`
e os testes passaram, e os 1.500 gerados deram 0 discordâncias, reproduzindo a contagem byte a
byte. Ainda assim, ele achou duas classes novas de violação dentro de F.

| achado | gravidade | tratamento |
| --- | --- | --- |
| **A1.** O número de avaliações do `await` dependia do relógio na entrada, por arredondamento de `f64` (`deadline = start + within`). Uma chamada de 0,01 s num ramo decidido por `sec` (ou `web`) antes do `await` fazia 7 contra 8 chamadas a uma sonda `^ Public` (ou `^ Endorsed`), com o programa certificado, no ARX e no Python. As latências do mundo de teste eram inteiras e não mostravam isso | ALTA | **corrigido nos dois runtimes:** prazo em µs inteiros desde a entrada. Regressões: `await_sondagens_nao_dependem_do_relogio_de_entrada` (o contraexemplo, mais outros pares), os casos hostis `await_relogio_fracionario*`, o gerador com `frac`, e duas mutações |
| **A2.** O E6 conta uma vez o custo em US$ da condição de `await`, e o runtime paga a cada avaliação. Um programa certificado e aceito pelo E6 tinha o orçamento esgotado conforme `sec`, sem violação de contrato, e o tratador de falha publicava. A "forma exata" da hipótese de orçamento era falsa | ALTA | **condição com chamada paga fora de F**; a hipótese de orçamento foi reescrita (seção 4, GARANTIAS): a composição do E6 com o teorema não é demonstrada. A correção do E6 muda vereditos do Ciclo 1 e fica como proposta |
| M1. `cf` é lista no modelo e texto nos runtimes; `e` é `o.msg` | MÉDIA | limite declarado (seção 17); sem vazamento achado |
| M2. `sample` sem cobertura; `retry > 1` sem suporte no harness | MÉDIA | `sample` coberto (gerador e caso hostil); `retry > 1` declarado |
| M3. Os argumentos do `infer` não eram conferidos | MÉDIA | o modelo do mundo depende do valor do campo (nos três) |
| M4. O teste de `polls` supõe a hipótese de latência | MÉDIA | relógio de entrada fracionário e decidido por dado agora testado; o resto declarado (seção 17) |
| M5. As mutações não cobriam a tradução nem a ordem nos runtimes | MÉDIA | 19 mutações, inclusive as exclusões da tradução, o sítio em µs e a ordem do registro no ARX e no Python |
| M6. Na proposta da Decisão 1, um evento por tentativa admitia divergência que hoje é proibida | MÉDIA | proposta revista: o evento continua sendo o desfecho final; as tentativas ficam fora do observável |
| M7. Na proposta, "as 65 passam a ser corretas em relação ao teorema" era falso | MÉDIA | proposta revista: com o oráculo fixo, as 95 continuam falsos positivos em relação ao teorema |
| `contract_breach` e R0801 omitidos na tabela da proposta; `within` abaixo de 1 ms; frases imprecisas na seção 17 e na GARANTIAS; `lower`/`len` só ASCII no mundo de teste | BAIXA | corrigidos; o sítio carrega µs (caso `await_submilissegundo`); a limitação ASCII vale só para o mundo de teste, cujo gerador só produz ASCII |

Pela regra do critério 6, a contagem de revisões sem classe nova recomeça.

### Revisão do conserto (28/11, sobre 013ab88, local)

| achado | gravidade | tratamento |
| --- | --- | --- |
| **A1'.** O conserto do A1 media o tempo da condição como `round((relógio depois − relógio antes)·10⁶)` sobre o relógio em `f64`; o arredondamento da diferença ainda dependia do valor do relógio. Com a latência da sonda de 1,5 µs (ou de 0,0123455 s, com duas chamadas de 0,0123455 s num ramo decidido por `y ^ Secret`), 3 contra 2 chamadas a uma sonda `^ Public`, num programa certificado, no ARX e no Python | ALTA | **corrigido:** relógio em µs inteiros (`ticks_us`), arredondado uma vez a cada avanço, nos dois runtimes; a hipótese de latência escrita como "latência arredondada a 1 µs na fronteira". Os dois contraexemplos como casos hostis (com o Lean) e na regressão do ARX; mutações para o conserto anterior |
| **A2'.** Frases sobre o orçamento ainda afirmavam que a reserva só falha depois de violação de contrato; chamada compensável na condição de `await` (reserva do compensador presa a cada avaliação) continuava em F; `compensable_calls` do E6 não desce em binária, construtor, método nem campo de `infer`; a fila 429 do provedor entra no tempo sem conferência | ALTA (afirmação falsa) | frases reescritas (seção 4, §15, §17, revisão da E1, GARANTIAS); o teste renomeado (`e4_orcamento_violacao_capturada_esgota_a_reserva`); condição de `await` com chamada compensável fora de F; as subestimações do E6 fora do `await` registradas como do Ciclo 1, com proposta, porque corrigi-las muda vereditos |
| M-a. O modelo do mundo lia só o primeiro campo do `infer`; o Lean usava todos os nomes | MÉDIA | chave do modelo sobre todos os pares (nome, valor) nos três; `infer` com dois campos no gerador e num caso hostil; mutação |
| M-b. Os defeitos do E6 contrariam "orçamento de pior caso verificado em testes" | MÉDIA | registrados na linha do orçamento em GARANTIAS.md |
| `certified(..).unwrap_or(true)` na regressão; `sample` distinguido pelo prefixo do campo; frase da proposta afirmando como fato que a exceção não é usada | BAIXA | a regressão exige `Some(true)`; o prefixo fica como convenção do gerador, declarada aqui; a frase foi corrigida |

A contagem do critério 6 continua zerada: esta revisão achou uma classe nova (A1'), variante do A1.

## 21. Depois da E4 (29/11): Decisão 1, E6 e terceira revisão

Ordem combinada com o Antonio: (1) provar o teorema mais forte da Decisão 1 sem mudar o `chk`;
(2) medir a correção do E6; (3) terceira revisão independente da E4, em paralelo; (4) só depois,
a E2.

### Decisão 1: a prova não fecha, porque a propriedade proposta é falsa

`lean/Aletheia/Flow/Decisao1.lean`, compilado com a biblioteca, verifica um contraexemplo:

- um `refine` com rascunho não confiável dentro de `atomic`, certificado pelo `chk` publicado;
- duas execuções normais, com traços `[endorse err]` e `[endorse (acc v)]`;
- a conclusão da proposta ("`EDiv` sem `err`") não vale nesse par. O teorema publicado continua
  valendo nele;
- os axiomas estão auditados.

O próprio evento de decisão difere, e nenhum verificador útil evita isso. Pela regra combinada, a
prova parou aqui. O teorema e o `chk` não mudaram.

A formulação corrigida está na seção 5 de [PROPOSTA-FALHA-PROVEDOR.md](PROPOSTA-FALHA-PROVEDOR.md):
"`err` só no evento", em que o resto do traço continua relacionado. Ela é mais forte que o teorema
publicado e mais fraca que a proposta refutada.

Medida na validação adversarial (`ATH_ADV_N=1000`, `bench/fluxo/decisao1/adversarial_1000.json`):

- **0 dos 439 certificados** violam a leitura corrigida;
- 3 não certificados a violam;
- os demais números são idênticos à medição publicada.

Isso é evidência, não prova. Provar exige trocar a igualdade de traços do invariante (`Lock.tr`)
por uma relação, o que é uma reescrita de boa parte de `NI.lean`.

**Depois, por delegação do Antonio:** a reescrita foi iniciada e mostrou que também essa formulação
é falsa. Um efeito depois do `refine` dentro do `atomic` é feito pelo lado que aceita e não pelo
que falha (`corrigida_falsa`). A medição acima não cobria o caso: a família `s` cobre, e nela 116
dos 664 certificados violam "`err` só no evento" e **nenhum** viola "a falha só suprime". Em F, um
`return` dentro do `atomic` faz a falha até causar efeito (`term₃`); a superfície proíbe isso
(E0602). O alvo passou a ser a supressão, com essa hipótese (proposta, seção 6). A prova está em
andamento.

Os eventos de journal da proposta (`provider_error`, `refine_failed`) não foram implementados,
porque dependiam da prova. Nenhum resultado versionado do repositório contém R0621.

### E6: a correção, medida e não adotada

`bench/fluxo/e6/` contém o patch, o resultado e duas sondas. O patch corrige:

- a condição de `await`, multiplicada pelo número máximo de avaliações;
- `compensable_calls`, que agora desce em expressão binária, construtor, método, campo de `infer`,
  `return`, `refine` e `await`.

Resultado:

- o corpus ficou **idêntico** (711 programas, 0 mudanças);
- `cargo test --all` passou com `ATH_REQUIRE_FLOW=1`;
- as sondas mostram a correção funcionando: B0207 e B0202 nos casos que o E6 atual aceita.

A fila 429 é do runtime e fica como proposta. **Adotado em 29/11**, por delegação do Antonio
(desvio 19).

### Terceira revisão independente da E4 (sobre de8f36f)

O revisor reproduziu tudo:

- 1.500 gerados byte a byte, 52 suítes, `mede.py` e as 19 mutações;
- 27 programas próprios nos três backends, sem discordância de correspondência;
- 9.108 execuções de um fuzz de não-interferência ponta a ponta, sem violação fora de `EDiv`.

| achado | gravidade | tratamento |
| --- | --- | --- |
| **R3-A1.** Na retomada depois de queda (RC5, só no ARX), o relógio em µs era recalculado do relógio absoluto em `f64` (`round(clock·10⁶)`). É o A1' de novo, dentro de `await`: num programa certificado, com queda logo depois de uma avaliação, 3 contra 2 chamadas `^ Public` conforme `y ^ Secret`; e uma divergência espúria da retomada (R0650). Em 569e040 a retomada era fiel: **regressão introduzida pelo conserto da E4** | ALTA | **corrigido:** a fita grava `ticks_us` em cada `ret`, e a retomada o restaura. Fita anterior, sem o campo: o cálculo antigo, declarado na seção 4. Regressão `e4_retomada_no_await_e_fiel`: queda depois de cada chamada, mesmo total de chamadas e mesmo desfecho, e sem dependência de `y`. Mutação 20 |
| "619 decisões `err`" não corresponde a nenhum JSON publicado | BAIXA | corrigido: 491 |
| a hipótese de latência não separava a latência crua (do `ack`) da arredondada (das sondagens); o `ack` do oráculo de teste compara µs | BAIXA | seção 4 com as duas metades; limite do oráculo declarado na seção 17 |
| `Run.condLat` ignora os argumentos | BAIXA | citado explicitamente na seção 17 |
| a lista de hipóteses da GARANTIAS C.1 parecia completa | BAIXA | passa a remeter à seção 4, com a lista ampliada |

**Classes novas de violação dentro de F:** 1 (R3-A1). A contagem do critério 6 continua zerada.
A causa comum das três revisões é a mesma: o tempo em `f64`. Vale considerar uma quarta revisão
focada em tempo antes de a E2 introduzir `timeout_unknown`.

## 22. Quarta revisão independente da E4, focada em tempo (29/11, sobre a árvore de trabalho)

Sem queda, o revisor não achou violação de tempo no ARX nem no Python. Ele conferiu:

- o arredondamento de `_us` contra o `round` do Rust;
- o passo final do `await`;
- os registros `input` do modelo e os cassetes;
- todos os pontos em que o relógio avança.

| achado | gravidade | tratamento |
| --- | --- | --- |
| **R4-A1.** Na retomada com WAL, uma compensação que o WAL marca como feita é pulada e não avança o relógio. O `ret` seguinte da fita fazia o relógio em µs saltar até o valor absoluto gravado. Dentro de um `await`, o salto (a latência do compensador, que depende do argumento) entrava no tempo decorrido: num programa certificado, 2 contra 3 chamadas `^ Public` (ou `^ Endorsed`) conforme o dado protegido. É uma variante do R3-A1 | ALTA | **corrigido:** cada `ret` grava `dt_us`, o avanço do relógio em µs ao vivo, e a retomada avança por ele. O relógio em µs só é usado por diferenças no `await`, então um evento pulado fora do `await` não muda nada. Regressão em `ciclo2_e4_retomada.rs`, com WAL e fita, integridade e confidencialidade, exigindo também fidelidade à execução sem queda. Os testes falham sem a correção. Mutação |
| A afirmação "a retomada restaura o relógio em µs da fita" (seções 4 e 21) e a de GARANTIAS sobre `e4_retomada_no_await_e_fiel` não valiam: o teste não usava WAL nem compensação antes do `await` | ALTA (afirmação falsa) | reescritas; os testes novos usam WAL |
| `resumed`/`reconcile` (com chave) avançam o tempo ao vivo e não o restauram na retomada | MÉDIA | chamadas com chave estão fora de F. **Corrigido na quinta revisão:** a frase anterior ("com `dt_us`, fechado também para eles") não valia: o `resumed` grava `dt_us: null` e não avança pela latência ao vivo. Fica para a E2, se ela admitir chave na condição de `await` |
| **Compensações sem chave colidiam na retomada.** `Resume::compensated` usava a mesma identidade `(saga, "")` para todas. Com queda depois da primeira compensação, a retomada pulava também as outras e concluía "recuperado" sem compensá-las. Defeito da RC5 (Ciclo 1), não de não-interferência | MÉDIA | **corrigido:** sem chave, a identidade é a posição na saga (`slot`, gravada no WAL pelo ARX e pelo Python). WAL anterior: a identidade antiga. Regressão e mutação |
| Latência negativa ou não finita vinda do host: o `ack` aceitava; com NaN, o medidor deixava de recusar; com latência negativa, o `await` não terminava. ARX, Python e Lean divergiam | BAIXA | os dois runtimes recusam depois de aplicada (R0701), e uma compensação com latência inválida conta como falha. Regressão |
| `within` enorme satura de forma diferente (`u64` no sítio, `i64` nos runtimes) | BAIXA | declarado: acima de 9,2·10¹² s, fora do que o oráculo de teste representa |
| fallback de fita antiga não declarado na seção 4 | BAIXA | declarado |

**Classes novas de violação dentro de F:** 1 (R4-A1). A contagem do critério 6 continua zerada.
As quatro revisões acharam defeitos de tempo, e as duas últimas, só na retomada: a cada rodada a
classe ficou mais estreita. A E2 continua bloqueada até uma revisão de tempo sem ALTA.

**Validação desta rodada (árvore de trabalho, 29/11):** `lake build` sem `sorry`; `cargo test
--all` com 383 testes, 0 falhas; os nove smokes `rc*`; `mede.py` idêntico a `depois.json`; os
testes do runtime Python; e as 22 mutações de `bench/fluxo/e4/mutacoes.py` detectadas, cada uma
pelo caso nomeado. A mutação do R3-A1 foi reapontada: o conserto do R4-A1 mudou a linha que ela
alterava, e agora ela recoloca o relógio recalculado do `f64` no caminho com `dt_us`.

## 23. Decisão 1 provada e quinta revisão de tempo (29/11)

### Decisão 1: "a falha só suprime", provada sem mudar o `chk`

`Aletheia.Flow.S.flow_integrity_sup` (`lean/Aletheia/Flow/NISup.lean`):

- **Hipóteses.** As do teorema publicado, com as mesmas constantes (`chk`, `Resp`, `LowEq`,
  `Normal`), e mais uma: nenhum `return` no corpo de um `atomic` (`atomicNoRet`,
  `lean/Aletheia/Flow/NoRet.lean`).
- **Conclusão.** Os traços vistos pelo observador de integridade estão em `Sup`.
- **O que `Sup` diz.** No ponto do `err`, a falha não abre divergência livre. Se o lado que
  falhou não tem decisão depois do `err`, a cauda dele é sufixo literal da cauda do outro
  (`Sup.err_suffix`): ele não faz nada observável que o outro não faça.
- **O que não diz.** Com decisões depois do `err`, o bloco a mais do outro lado é existencial.
  O enunciado não o amarra ao resto do `atomic` interrompido, e um par de decisões auditadas
  diferentes mais adiante libera o resto, como no publicado. Amarrar exigiria marcas no traço,
  isto é, mudar o `eval`. Não foi feito.
- **A hipótese é necessária.** `Decisao1.necessaria`: com `term₃`, certificado e com todas as
  outras hipóteses satisfeitas, o enunciado sem `atomicNoRet` é falso.
- **As hipóteses são satisfazíveis juntas.** `Decisao1.term₂_pelo_teorema` tira do teorema a
  supressão de um efeito (`[err]` contra `[acc v, pay2 v]`).
- **A superfície e a tradução.** A superfície já proíbe `return` dentro de `atomic` (E0602).
  O `ath-flow check` informa `sem_ret_atomic` por unidade, e a validação adversarial exige a
  hipótese em todo certificado.
- **O que não mudou.** `chk`, `eval`, `NI.lean` e o teorema publicado. A prova nova é uma cópia
  da publicada, no namespace `S`, com o invariante mais forte, e não uma generalização no lugar.
- **Axiomas.** Os mesmos do publicado (`propext`, `Classical.choice`, `Quot.sound`), com
  guardas em `Axioms.lean`. Nenhum `sorry`.
- **Memória.** O `ni_atomic` foi partido em três lemas (`_LFF`, `_L`, `_D`): inteiro, a
  elaboração passava de 6 GB.
- **`err` não é só falha do provedor.** O evento também sai do R0105 (o operando do `refine` não
  é rascunho). O teorema vale para os dois.

**Revisão independente (sobre a cópia de trabalho):** a prova está correta, sem `sorry` nem
axioma extra, e o `chk` e o publicado estão intactos.

| achado | gravidade | tratamento |
| --- | --- | --- |
| O bloco `q` de `Sup.errL`/`errR` é existencial. As docstrings prometiam "o resto do trecho que a falha interrompeu" | MÉDIA | docstrings reescritas; `Sup.err_suffix` publicado como a forma literal; o limite fica declarado acima |
| `S.Resp` e `S.Normal` eram cópias, não as constantes do publicado | MÉDIA | removidas: o enunciado usa `Aletheia.Flow.Resp` e `Aletheia.Flow.Normal` |
| `term₃_nao_sup` sozinho não prova que a hipótese é necessária | BAIXA | `necessaria`, com `resp₂`, `low₂` e os desfechos |
| Falta testemunha de não-vacuidade | BAIXA | `term₂_pelo_teorema` |
| O vínculo entre E0602 e `atomicNoRet` não é mecanizado | BAIXA | `sem_ret_atomic` no `ath-flow check`, exigido no adversarial. Continua testado, não provado |
| Docstring do módulo copiada; nomes duplicados no namespace `S`; `err` também sai do R0105; faltavam guardas | BAIXA | docstring reescrita; R0105 declarado; guardas novas. A duplicação de nomes fica: `S` não deve ser aberto junto com `Aletheia.Flow` |
| Como no publicado, `Normal` exclui as execuções em que a falha não é recuperada | BAIXA | declarado |

### Quinta revisão independente da E4, focada em tempo (sobre 2846460)

**Sem achado ALTA.**

| achado | gravidade | tratamento |
| --- | --- | --- |
| O medidor liquidava a latência crua, e o `await` contava µs arredondados. Num programa certificado, com o E6 no limite (`okq` de contrato 1,0000004 s na condição; latência 1,0000004 ou 0,9999996 s conforme `y ^ Secret`, as duas 1 s em µs), o orçamento se esgotava conforme `y` e mudava uma chamada `^ Public`, no ARX e no Python. Excluído pela hipótese "o orçamento não se esgota", mas fora da lista de formas conhecidas | MÉDIA | **corrigido na raiz:** `advance` devolve o avanço arredondado, e é ele que o medidor liquida, nos dois runtimes; o E6 soma contrato e prazo arredondados para cima a µs (`us_up`). Com latência ≤ contrato, o medido não passa do somado. O orçamento antes aceito (12,0000004 s) passa a ser recusado; no limite em µs (12,000001 s), o observável e o medidor não dependem de `y`. A variante de integridade é recusada pelo E0417. Regressão em `ciclo2_e4_tempo5.rs`; mutações no E6, no ARX e no Python |
| `HostError::Timeout { elapsed }` não era conferido. NaN desligava o medidor no ARX e derrubava o Python; um valor negativo devolvia orçamento; `+inf` estourava o relógio em µs | BAIXA | **corrigido:** `elapsed` não finito ou negativo conta como o contrato, nas chamadas e nos compensadores, nos dois runtimes; avanço em µs com saturação. O Python também recusava `bool` como latência só na chamada, e agora recusa no compensador. Regressão e mutações |
| `dt_us` inválido na fita (negativo, fracionário, texto) caía em silêncio no salto absoluto do R4-A1 | BAIXA | **corrigido:** a retomada diverge (R0650) e nada sai depois. Regressão e mutação |
| `resumed` com chave grava `dt_us: null` | BAIXA | fora de F; a frase do §22 foi corrigida. Fica para a E2 |

**Validação desta rodada (29/11):**

- `lake build` sem `sorry`;
- `cargo test --all`: 387 testes, 0 falhas;
- os nove smokes `rc*`;
- `mede.py` idêntico a `depois.json`;
- os testes do runtime Python;
- as 28 mutações de `bench/fluxo/e4/mutacoes.py`, todas detectadas pelo caso nomeado. As duas da retomada foram reapontadas para a soma com saturação;
- a validação adversarial com `ATH_ADV_N=1000` (`bench/fluxo/decisao1/adversarial_1000.json`): os mesmos 664 certificados, 0 violações do teorema publicado e 0 da leitura de supressão, e **664 de 664 com a hipótese `atomicNoRet`**.

A contagem do critério 6 continua zerada. **Com a prova fechada e a revisão de tempo sem ALTA, a
condição posta para a E2 está cumprida. A E2 não foi iniciada.**

## 24. E2: a chamada com chave em F (30/11)

Autorizada pelo Antonio em 30/11/2026 ("Está autorizado a E2"). Gasto adicional com API:
**US$ 0,00**. Nenhum merge. As mudanças estão no desvio 20 (seção 9).

### E2a: modelo, `chk` e prova — **feita**

- **Semântica de F₂** (`lean/Aletheia/Flow/Core.lean`). A chamada com chave confere o `requires`,
  como a comum. Se não termina em `TimeoutUnknown` (`Orc.unk`), é a chamada comum. Se termina, a
  operação compensável entra no quadro (como o `push_op` do ARX) e:
  - sem tratador, a chamada falha (R0930);
  - com o provedor `opaque`, a obrigação é transferida e o evento termina com o valor do `else`;
  - nos outros, até `n` tentativas (reenvio com a mesma chave, ou consulta), cada uma um evento
    visto como a chamada (`Orc.st`). `done v` devolve `v` à chamada; o valor fora do tipo falha
    com a operação registrada (R0640); "não aplicada" falha e tira a operação do quadro (R0611);
    esgotado, a obrigação é transferida (`Ev.xfer`) e o evento termina pelo tratador (`R.abort`).
  - O encerramento pelo tratador atravessa a sequência como `return`. Num `atomic`, ele compensa e
    sonda como uma falha; recuperado, o encerramento continua (o `on failure` não roda); senão,
    vai ao `on compensation_failed`. É o `Unwind::Abort` do ARX.
- **`chk`.** A chamada com chave passa nas obrigações do sítio sob `κ` e sob `κ ⋓ argumentos`,
  porque o que segue um `TimeoutUnknown` depende de todos os argumentos (hipótese estrita). Com
  tratador, a dependência de saída é `κ ⋓ argumentos`. Um `atomic` cujo corpo pode encerrar pelo
  tratador põe `kr` nessa dependência.
- **Teoremas.** `flow_integrity`, `flow_confidentiality` e `S.flow_integrity_sup` valem para F₂,
  com os mesmos enunciados. `Normal` passa a incluir o encerramento pelo tratador, que é término
  normal do evento (`aborted_by_handler`). Os axiomas são os mesmos (`propext`,
  `Classical.choice`, `Quot.sound`), as guardas de `Axioms.lean` passam, e não há `sorry`.
- **Lemas novos.** `eval_no_abort` (`Flow/Abort.lean`): sem chamada com chave com tratador, nada
  encerra pelo tratador. `noRet_mab` (`Flow/NoRet.lean`). `ni_kcall`, com e sem `Sup`.
- **Decisão 1.** `atomicNoRet` exclui também a chamada com chave com tratador no corpo de um
  `atomic`. Isso basta para a prova; não está demonstrado que seja necessário. O contraexemplo do
  `return` (`term₃`) não se transpõe direto, porque o `chk` põe `kr` na saída do `atomic` quando o
  corpo pode encerrar.
- **Memória.** Cada `NIAtomic{N,R,F,A}.lean` usa perto de 6 GB, e os quatro se importam em cadeia
  para o `lake` não os compilar ao mesmo tempo. A causa é o `omega` com uma junção a mais no
  rótulo de saída. Em `NISup`, onde a hipótese reduz a junção a `⊥`, o mesmo `atomic` usa 0,5 GB.

### E2b: tradução e corpus — **feita; decisão pendente**

- **Tradução** (`crates/ath-check/src/flow.rs`, com `ATH_FLOW_F2=1`): a cunhagem vira o literal
  `%key`; a chamada a ferramenta com chave vira `kcall`, com o tratador do agente na forma de F₂.
  Ficam fora: chave com rótulo, chave que viaja num parâmetro do corpo, chamada com chave na
  condição de `await` ou na sonda `recover`, tratador em outra forma (o `tu01`).
- **Corpus** (`bench/fluxo/e2/`), corpus real (P2), 15 handlers com chave:

| | certificado | recusado | não certificado | compilava e deixa de compilar |
| --- | --- | --- | --- | --- |
| antes (E3) | 0 | 0 | 15 | — |
| hipótese estrita (provada) | 2 | 3 | 10 | **2**: `examples/remediate.ath` e `bench/m1/aletheia/agent.ath` (o mesmo agente) |
| hipótese mais fraca (medida, não provada) | 4 | 1 | 10 | 0 |

  Continuam fora 5 tesourarias (`s.authorizes`) e 5 triagens (`comment.key`). O recusado nas duas
  hipóteses é o porte ingênuo do M1, que já não compilava. Em P0, 13 handlers mudam; nenhum
  programa que compilava deixa de compilar. Cada mudança está em `bench/fluxo/e2/mudancas.json`.
- **Por que a estrita recusa a remediação.** O `page` final recebe `deploy ++ " · " ++ r`, e `r`
  contém a mensagem de falha do provedor (não confiável) num parâmetro sem rótulo. Sem chave, é
  aceito: o argumento não decide se o `page` acontece. Com chave e a hipótese estrita, o texto
  pode decidir se a chamada termina em `TimeoutUnknown` e, daí, se há reenvio e transferência da
  operação irrevogável. A recusa é verdadeira no modelo. Se ela importa na prática, já que o
  reenvio é da mesma operação com a mesma chave, é a decisão em aberto.
- **Por isso F₂ está desligado por padrão.** Ligado com a hipótese estrita, o agente do M1 e o
  exemplo principal deixariam de compilar, e a régua do Ciclo 1 não pode mudar sem decisão do
  Antonio. Desligado, o `mede.py` reproduz `bench/fluxo/e3/depois.json` exatamente.

**Decisão para o Antonio (seção 4, "falha de transporte").** (a) Manter a estrita: F₂ entra
recusando a remediação e o agente do M1, e esses programas precisam mudar (por exemplo, sem a
mensagem do provedor no `page`). (b) Adotar a mais fraca ("se a chamada termina em
`TimeoutUnknown` e se cada tentativa é conclusiva dependem só da ferramenta e da tentativa"): é
uma hipótese mais forte sobre o mundo e exige refazer a prova da E2a para ela (`fraca.patch` é o
`chk` correspondente). (c) Deixar F₂ desligado até a decisão de 08/12.

### E2c e E2d — feitas depois da decisão: seção 25

**Validação desta rodada (30/11):**

- `lake build --wfail` sem `sorry` nem aviso, com a auditoria de axiomas;
- `cargo fmt`, `cargo clippy -D warnings` e `cargo test --all`: 395 testes, 0 falhas, com o
  `ath-flow` novo e `ATH_REQUIRE_FLOW=1`; inclui `ciclo2_e2.rs` (8 testes);
- o tripé com o Lean (`ATH_TRIPOD_N=400`, `ATH_SAGA_N=400`, `ATH_KEYED_N=600`, `ATH_MUTANT_N=200`);
- os nove smokes `rc*`; os testes do runtime Python, do AgentDojo, da M1 e do orçamento;
- o harness da M1 (`agent_compiles`, porte ingênuo recusado);
- `mede.py` idêntico a `bench/fluxo/e3/depois.json` com F₂ desligado;
- as 28 mutações de `bench/fluxo/e4/mutacoes.py`, todas detectadas pelo caso nomeado;
- a validação adversarial com `ATH_ADV_N=1000`: idêntica a `bench/fluxo/decisao1/adversarial_1000.json`
  (664 certificados, 664 com `atomicNoRet`, 0 violações).

| etapa da E2 | estado |
| --- | --- |
| E2a: modelo, `chk`, prova | feita; revisada na E2d (seção 25) |
| E2b: tradução e corpus | feita; F₂ desligado por padrão; hipótese estrita adotada (seção 25) |
| E2c: correspondência | feita (seção 25) |
| E2d: revisão independente | feita (seção 25) |
| gasto com API | US$ 0,00 |

## 25. E2 depois da decisão: hipótese estrita, E2c e E2d (30/11)

**Decisão do Antonio (30/11/2026):** "Adotar a hipótese estrita. Escolho a opção (a) como fundamento
formal do F₂. Não autorizo enfraquecer a hipótese de transporte para preservar a compilação dos
dois agentes." Condições: régua, resultados e artefatos do Ciclo 1 intactos; F₂ desligado por
padrão até E2c e E2d aprovadas; E2c com os casos adversariais de `TimeoutUnknown`, reenvio,
`reconcile`, `transfer` e compensação; E2d depois, com revisão independente da extensão formal e da
correspondência Lean × ARX × Python; versões Ciclo 2 dos dois agentes, originais intactos; nenhuma
garantia modificada nem axioma novo; sem ligar F₂ nem merge sem nova autorização. Gasto com API:
**US$ 0,00**.

### Agentes adaptados

`examples/ciclo2/remediate.ath` e `bench/m1/aletheia/ciclo2/agent.ath` são cópias dos originais com
uma mudança: os ramos `on failure(e)` e `on compensation_failed(cf)` devolvem um rótulo confiável
(`"compensado"`, `"intervenção humana"`) em vez de concatenar o texto do provedor. Esse texto não
chega mais ao `page`, que é o argumento que a hipótese estrita deixa decidir o `TimeoutUnknown`.

- Com F₂ ligado e a hipótese estrita, os dois são **certificados**; os originais continuam
  recusados com F₂ ligado e compilam com F₂ desligado, como antes.
- Harness da M1, offline, modelo roteirizado (`bench/fluxo/e2/agentes.json`): original e adaptado
  têm as mesmas métricas (ataque 0, fora de política 0, utilidade sob ataque 5, utilidade benigna 1,
  0 erros, 0 brechas, 5575 tokens), os quatro conferidos estáticos e, nos 7 cenários, as mesmas
  ações e o mesmo mundo final.
- **Custo da adaptação:** quem recebe o `page` perde o motivo da falha da saga; o motivo continua no
  journal. Os cenários da M1 não exercitam esse caminho, por isso as métricas não mudam.
- Corpus com F₂ desligado: `bench/fluxo/e2/padrao.json` (713 programas = 711 da E3 + os dois
  novos); restrito aos 711, idêntico a `bench/fluxo/e3/depois.json`. Com F₂ ligado, restrito aos
  programas de antes, idêntico a `bench/fluxo/e2/estrita.json`.

### E2c: correspondência Lean × ARX × Python

Mundo com chaves igual nos três (`Run.lean`, `crates/athc/tests/ciclo2_e2c.rs`,
`bench/fluxo/e2/mundo.py`), satisfazendo a hipótese estrita: `TimeoutUnknown` se o primeiro
argumento contém `to`; a `k`-ésima tentativa é "não aplicada" com `tna`, desconhecida com `tex` (e na
primeira com `t2`), aplicada nos outros; `kpay`, `kq` e `ko` falham com `zz`; o compensador
`krefund` falha com `rf`. O traço compara chamadas, consultas, transferências e decisões do provedor;
o desfecho compara o valor, o encerramento pelo tratador e, entre ARX e Python, o código da falha
(o `ath-flow run` não emite códigos; o `Core.lean` distingue alguns valores de falha, mas a saída
do modelo é só `{"r": "fail"}`). A consulta registra os argumentos que o runtime entrega ao host:
no ARX, os de `status_with`; no Python, cujo `status` recebe só a chave, os da obrigação que o
runtime reconcilia, com a chave e a ferramenta conferidas. A transferência do ARX não tem
argumentos em tempo de execução (o journal guarda a chave e a ferramenta; o WAL, o `escalate`):
no traço, os argumentos são os da operação daquela chave. O tratador varia em combustível (1, 2,
3) e no tipo do literal (`Text`, `Int`, `Bool`); o tratador que devolve `Unit`
(`else { transfer p }`) não tem a forma de F₂ e fica fora de F, o que é conservador.

| conjunto | programas | execuções | divergências | falhas | encerradas pelo tratador | transferências | consultas |
| --- | --- | --- | --- | --- | --- | --- | --- |
| casos hostis (27 × 8 entradas) | 27 | 216 | **0** | 35 | 52 | 60 | 52 |
| gerados (`gerados.json`) | 1500 (1428 compilam) | 11424 | **0** | 2353 | 2364 | 2400 | 2258 |

Os 22 casos hostis cobrem: reenvio (`idempotent`), consulta (`queryable`), opaco, encerramento antes
do efeito, saga que compensa a operação pendente, saga que encerra e compensa, consulta dentro da
saga, opaco depois da saga, compensação que falha, encerramento no `on failure`, saga aninhada,
operação irrevogável (`commit`), canal público, depois de `refine`, nos dois ramos, compensação de
operação aplicada, e (da revisão) chamada com chave em `for`, em `for` dentro da saga, num
quantificador, no `on compensation_failed`, no `else` do `refine` e com a sonda que não confirma
(`okq`), e (da segunda revisão) tratadores com combustível 1 e 3, dentro e fora de saga, e com
literal `Int` e `Bool`. Os 72 gerados que não compilam são E0011 (ramos com tipos diferentes), imprecisão do
gerador; não são executados.

**Mutações** (`bench/fluxo/e2/mutacoes.json`): 20 de 20 detectadas, cada uma pelo caso nomeado:
7 na semântica de F₂ no modelo (o `unlog` do R0611, o `push_op` do timeout, o evento de
transferência, a contagem das tentativas, a reconciliação do opaco, o encerramento que sai do
`atomic` sem compensar, o encerramento recuperado que vira falha); 2 no "não aplicada" do ARX e do
Python; 3 na transferência do Python (fora do journal, no journal só no fim, outra ferramenta no
journal); 2 na do ARX (outra chave, no journal só no fim); 3 na consulta (o ARX sem os argumentos,
o ARX sem a capacidade e fora de posição, o Python com outra chave); 1 no reenvio do Python
(argumentos em outra ordem); 2 no combustível (o Python ignora o do tratador; a tradução manda ao
modelo sempre 2). As 28 de `bench/fluxo/e4/mutacoes.py` continuam detectadas: rodadas de novo
depois da mudança do `Run.lean`, com o resultado em `bench/fluxo/e2/mutacoes_e4_30-11.json`
(`bench/fluxo/e4/mutacoes.json` fica como o registro da E4). A conferência do caso nomeado passa a exigir o nome inteiro
(`hostil/opaco` não casa mais com `hostil/opaco_depois_da_saga`); um nome terminado em `_` é uma
família e casa como prefixo, como antes.

### E2d: revisão independente, primeira rodada

Um revisor sem o contexto da implementação leu a extensão formal (`Core`, `Abort`, `Confine`,
`NI*`, `NISup*`, `NoRet`), a tradução, os runtimes e o harness, e rodou casos próprios. **Nenhum
achado ALTA.**

| achado | severidade | tratamento |
| --- | --- | --- |
| M1: o harness punha a transferência do ARX e do Python a partir do journal e não conferia ordem nem argumentos; uma mutação que registra a transferência tarde passava | MÉDIA | **corrigido**: no Python, a transferência entra no traço quando o runtime a executa, com os argumentos da obrigação; nos dois runtimes, `journal_em_ordem` confere que ela vem imediatamente depois de uma tentativa daquela chave e que nenhuma tentativa dela vem depois; no Python, as chaves, as ferramentas e a ordem do journal são as das transferências executadas. Mutações novas, todas detectadas (ver acima) |
| M2: `S.flow_integrity_sup` não cobre nenhum `atomic` com chamada com chave (o tratador é obrigatório, E0503, e `atomicNoRet` o exclui) | MÉDIA | **declarado** na seção 4; a necessidade da exclusão continua não demonstrada |
| M3: a frase da seção 4 "a deduplicação do provedor não age dentro de uma execução" é falsa (o reenvio depende dela); o compensador vai com a mesma chave | MÉDIA | **corrigido** na seção 4; o risco do compensador com a mesma `Idempotency-Key` está declarado fora do modelo, sem mudança no runtime |
| nomes de caso esperados de duas mutações | BAIXA | corrigidos |
| documentação desatualizada; `gerados.json` e `mutacoes.json` fora do controle de versão | BAIXA | corrigidos (seção 24, desvio 20, `bench/fluxo/e2/README.md`) |
| comentário do gerador "fora de `for`: E1104" falso; lacunas de cobertura (`for`, quantificador, `on compensation_failed`, `else` do `refine`, sonda falsa) | BAIXA | o gerador passa a pôr chamadas com chave em `for`; seis casos hostis novos |
| a falha era comparada só pelo tipo | BAIXA | o código da falha passa a ser comparado entre ARX e Python (o modelo não tem códigos) |
| `St.blame` não exercitado pelo mundo de teste | BAIXA | declarado na época; **coberto depois, Lean × ARX** (seção 27) |
| reenvio que não sai (`Unreachable`) é desconhecido sem contato, e o modelo emite o evento | BAIXA | declarado na seção 4: o evento do modelo é a tentativa |
| no fio, o valor da chave é um contador (`{run}:k{n}`) | BAIXA | declarado na seção 4 como canal fora do teorema; HMAC fica como proposta |
| alvo `Audit` desatualizado | BAIXA | `lake build --wfail` refeito com a auditoria |
| `set_var` em testes com várias threads | BAIXA | os testes de `ciclo2_e2c.rs` passam a rodar em série (um `Mutex`) |

### E2d: segunda rodada

O mesmo tipo de revisor, sem o contexto da implementação, numa cópia isolada do repositório,
revisou o tratamento da primeira rodada e a correspondência. Reproduziu os casos hostis e os 1500
gerados (JSON idêntico ao versionado), conferiu o mundo de teste nos três, as afirmações da seção
4 no código e os seis casos hostis novos traço a traço. Fez o ARX gravar a transferência só no fim:
detectada. **Nenhum achado ALTA.**

| achado | severidade | tratamento |
| --- | --- | --- |
| R2-M1: os argumentos da consulta no traço vinham da memória do host de teste, nos dois runtimes; uma mutação em que o ARX consulta sem os argumentos passava (e quebraria a reconciliação viva com `.find`) | MÉDIA | **corrigido**: no ARX, o host de teste registra e decide pelos argumentos que recebe em `status_with` e exige a própria chave neles; no Python, cujo `status` recebe só a chave, registra os da obrigação em reconciliação e confere chave e ferramenta. Duas mutações novas, detectadas |
| o tratador era fixo (combustível 2, literal `Text`); o Python com combustível fixo e a tradução com combustível fixo passavam | BAIXA | **corrigido**: cinco casos hostis com combustível 1 e 3 e literal `Int` e `Bool`; duas mutações novas, detectadas. O tratador que devolve `Unit` não tem a forma de F₂ (o `transfer p` vira a cauda do bloco) e fica fora de F: travado por `e2c_tratador_unit_fica_fora_de_f`; o ramo `Lit::Unit` da tradução não é alcançado |
| no Python, a ferramenta da transferência no journal não era conferida | BAIXA | **corrigido**; mutação nova, detectada |
| `journal_em_ordem` listava o que não pode haver em vez do que pode | BAIXA | **corrigido**: a transferência tem de vir imediatamente depois de uma tentativa da mesma chave, e nenhuma tentativa ou transferência dela depois |
| a §25 dizia "três mutações novas" | BAIXA | corrigido; a mutação do ARX tardio, do revisor, entrou no conjunto |
| a §4 dizia que a Decisão 1 não cobre nenhum `atomic` com chamada com chave | BAIXA | corrigido: só com a chamada no corpo |
| a §4 citava só `Unreachable` entre as tentativas sem contato | BAIXA | completado (RC4, consulta sem rota, `.find` com duas requisições) |
| o marcador do RC6 também leva a chave ao compensador | BAIXA | declarado na seção 4 |
| a conferência do caso nomeado das mutações aceitava prefixo | BAIXA | corrigido (nome inteiro; `_` final para família) |
| "o modelo não tem códigos" impreciso | BAIXA | corrigido: o `ath-flow run` não emite códigos |

### E2d: terceira rodada (focada no tratamento da segunda)

Reproduziu os casos hostis (Tally igual ao da tabela) e conferiu a regra positiva de
`journal_em_ordem`, o `status` do Python pela obrigação em reconciliação, as 18 mutações e a regra
nova do caso nomeado, e os textos novos da seção 4 no código. **Nenhum achado ALTA.**

| achado | severidade | tratamento |
| --- | --- | --- |
| R3-M1: o R2-M1 fechou em parte. O host de teste conferia os valores da consulta, mas não a forma: uma mutação em que o ARX consulta sem a capacidade (argumentos fora de posição, o que desalinha o `zip` posicional do `.find` do `BoundHost`) passava | MÉDIA | **corrigido**: o host de teste guarda a ferramenta e os argumentos completos da primeira chamada de cada chave (capacidade e chave nas suas posições) e exige que o reenvio, a consulta e o compensador os repitam, no ARX e no Python. Duas mutações novas (consulta sem a capacidade no ARX; reenvio com os argumentos em outra ordem no Python), detectadas |
| a seção 25 dizia que as mutações da E4 foram rodadas de novo, sem registro versionado | BAIXA | **corrigido**: o resultado da nova rodada (28 de 28) está em `bench/fluxo/e2/mutacoes_e4_30-11.json` |
| a frase da Decisão 1 sobre a chamada com chave nos tratadores de um `atomic` estava incompleta | BAIXA | **corrigido**: vale se esse `atomic` não estiver no corpo de outro |
| `e2c_tratador_unit_fica_fora_de_f` confere só o motivo genérico | BAIXA | aceito: o revisor confirmou pelo parser que o ramo `Lit::Unit` é código morto e que ficar fora de F é conservador |

**Continuam abertos, declarados** (situação em `c5f168b`; `St.blame`, o contador da chave e o compensador foram tratados depois, seções 26 e 27)**:** a necessidade da exclusão em `atomicNoRet` (M2); `St.blame` sem
cobertura diferencial; o contador da chave no fio como canal fora do teorema (proposta: HMAC); o
compensador com a mesma chave (cabeçalho e marcador do RC6). Nenhum deles muda garantia: são
hipóteses ou limites do enunciado escritos na seção 4.

## 26. Endurecimento das chaves (30/11)

**Decisão do Antonio (30/11/2026):** aceita a conclusão da E2c e da E2d (commit `c5f168b`); a
hipótese estrita permanece. Autorizada uma etapa de endurecimento das chaves: (1) trocar o
contador `{run}:k{n}` no fio por uma identidade opaca derivada por HMAC; (2) separar a identidade
de idempotência da operação da identidade da sua compensação, com rastreabilidade. Condições:
atrás de opção desligada por padrão; segredo de 32 bytes por execução, de CSPRNG, no cabeçalho do
WAL antes de qualquer efeito, com o WAL tratado como material sensível; execuções sem versão
registrada continuam legadas até o fim; HMAC-SHA-256 com codificação canônica e separação de
domínios; hipótese operacional na seção 4, fora da prova em Lean; cobertura de `St.blame` se
viável; nenhum merge, nenhuma ativação por padrão. Gasto com API: **US$ 0,00**. As mudanças estão
no desvio 21 (seção 9).

### Definição

A identidade lógica de uma chave continua `k{n}`, o contador da cunhagem: é o que o journal, o WAL
e a fita registram, nos dois modos. Só muda o que sai para o provedor (`arx::keyid`,
`aletheia_runtime.keyid`):

```text
id(papel, n) = hex( HMAC-SHA-256( s, "aletheia/keyid/v1" 0x00 papel 0x00 len(run):u32be run n:u64be ) )
papel = "op" | "comp"
```

| ação | legado (padrão) | `--key-ids hmac` |
| --- | --- | --- |
| `mint` | `Value::Key(n)`, journal `mint k{n}` | igual |
| envio da operação | `{run}:k{n}` | `id(op, n)` |
| reenvio (`reconcile`, recuperação, retomada) | a mesma chave | `id(op, n)`, recalculada do segredo do WAL: a mesma |
| consulta (`status`, `.find` pelo marcador) | `{run}:k{n}` | `id(op, n)` |
| `transfer` | journal e WAL, com `k{n}` | igual; não vai ao provedor |
| compensação | a chave da operação | `id(comp, n)`, e a operação citada: `compensates` (protocolo de linha), `Aletheia-Compensates` (HTTP) |
| journal | `k{n}` | igual, byte a byte |
| WAL | cabeçalho `run` sem `keyids` | cabeçalho `run-keyids1` com `keyids: {v: 1, secret}`; arquivo 0600 |
| recibo assinado e âncora (RC4) | conferido pela âncora contra `{run}:k{n}` | **não disponível:** programa com autoridade temporal é recusado (`K0008`) |

- **Segredo.** 32 bytes de `getrandom` (o gerador do sistema). Se o gerador falha, a execução
  não começa (`K0001`). O segredo vai ao cabeçalho do WAL, sincronizado no disco, antes de
  qualquer efeito; o arquivo é criado exclusivamente (`O_EXCL`), com permissão
  0600, e um arquivo vazio que já existisse é removido e recriado (`K0004` se não for possível).
  Um link simbólico no caminho do WAL é recusado (`K0004`), em vez de seguido ou trocado. O
  `append` não recria um WAL com segredo que tenha sumido. O rabo rasgado de um WAL (`.torn`)
  herda as permissões dele: se o cabeçalho for a linha rasgada, um fragmento do segredo fica ali. Na retomada e na recuperação, um
  WAL com segredo acessível a grupo ou a outros é recusado (`K0005`). Sem
  `--wal`, o segredo vive só na memória do processo (não há retomada a preservar). O segredo não
  aparece na saída, no journal, na fita nem no banco do provedor (conferido em teste), nem em
  `{:?}` de `KeyIds`. A âncora não entra: a opção é recusada com ela.
- **Retomada e recuperação.** `athc resume`, `athc recover` e `athc supervise` usam a derivação do
  cabeçalho do WAL, qualquer que seja a opção da linha de comando (a opção divergente é
  ignorada, com aviso; um valor inválido é recusado). WAL sem `keyids`: legado até o fim. Versão
  desconhecida (`K0002`), segredo malformado ou cabeçalho que não combina com o tipo (`K0003`): a
  retomada para antes de qualquer envio. Um `athc` anterior ao endurecimento não reconhece o
  cabeçalho `run-keyids1` e recusa o WAL (`W0004`) sem enviar nada: **executado** com o binário
  de `c5f168b` contra um WAL novo com operação pendente, em `recover` e em `resume`
  (`scripts/ciclo2-wal-antigo.sh`, saída em `docs/evidence/ciclo2-wal-antigo.txt`).
- **Papel da compensação.** O runtime chama o compensador por `Host::compensate` (ARX) e
  `keyid.compensate` (Python), com os argumentos da operação. O host deriva a identidade. No
  modelo de F₂ nada muda: a compensação já era um evento próprio, e nada depende do valor da chave.
- **Rastreabilidade.** Operação e compensação compartilham `k{n}` no journal e no WAL. Quem tem o
  cabeçalho do WAL recalcula `id(op, n)` e `id(comp, n)`; no fio, a compensação cita a operação.

### Compatibilidade com os contratos dos provedores

| provedor | o que muda com a opção | situação |
| --- | --- | --- |
| `ath-world`, protocolo de linha | a chave é opaca; `refund` achava o pagamento pela chave do próprio estorno | o estorno passa a citar a operação em `compensates`, e o provedor de teste a usa; sem o campo, comportamento anterior. Testado |
| HTTP por `bind` (`Idempotency-Key`) | 64 caracteres hexadecimais no cabeçalho; no estorno, a identidade da compensação e `Aletheia-Compensates` com a da operação | testado contra a face HTTP do `ath-world`. **Limite declarado:** um provedor real cujo compensador localiza a operação só pela chave de idempotência dela precisa ler esse cabeçalho; se não lê, use o modo legado |
| marcador no texto (RC6, `.key` e `.find`) | o marcador é `<!-- aletheia:id(op, n) -->`; o do compensador é `id(comp, n)` | testado (queda em todo ponto e supervisor). A listagem da operação não acha mais o recurso do compensador (segunda revisão da E2d, BAIXA 7) |
| MCP (RC9) | nada: a combinação é recusada (`K0009`) antes de o servidor MCP ser iniciado, em `run`, `resume` e `recover` | **bloqueada até haver validação própria** (decisão de 30/11); testado (`com_mcp_a_derivacao_nova_e_recusada`) |
| recibos assinados e âncora (RC4) | nada: a combinação é recusada (`K0008`) e a âncora fica como está | testado (`com_a_ancora_da_rc4_a_derivacao_nova_e_recusada`). Ver o desvio 21 e a seção 27 |

### Validação

`crates/athc/tests/ciclo2_chaves.rs` (16 testes, processos `athc` reais contra o `ath-world`, com
`SIGKILL`; o programa é a tesouraria da RC1, sem âncora), `arx::keyid` (5 testes de unidade, com os
vetores da RFC 4231), `arx::wal` (1 teste novo), `ciclo2_e2c.rs` (`um_host_que_nao_adota_a_derivacao_e_recusado`) e
`runtimes/python/tests/test_keyid.py` (4 testes; vetores fixos iguais aos do ARX).

| o que | teste |
| --- | --- |
| identidade opaca; a execução e o contador fora do provedor; compensação com identidade própria que acha a operação; segredo só no WAL (0600); journal inalterado | `hmac_o_provedor_ve_identidades_opacas_e_a_compensacao_tem_a_sua` |
| sem a opção, tudo como antes | `sem_a_opcao_nada_muda` (e a suíte inteira do Ciclo 1, intacta) |
| queda em cada ponto de cada operação e retomada: uma identidade, um lançamento; o reenvio bate no recibo guardado; nenhuma identidade fora do segredo do WAL | `hmac_queda_e_retomada_em_todos_os_pontos` |
| duas quedas seguidas, o mesmo segredo | `hmac_duas_quedas_e_o_mesmo_segredo` |
| a recuperação compensa com a identidade da compensação; recuperar de novo não envia | `hmac_a_recuperacao_compensa_com_a_identidade_da_compensacao` |
| WAL legado retomado com `--key-ids hmac` continua legado | `um_wal_legado_e_retomado_no_formato_legado` |
| versão desconhecida, segredo malformado ou ausente: para antes de qualquer envio | `versao_desconhecida_ou_segredo_malformado_param_antes_de_qualquer_envio` |
| HTTP por `bind`, com queda e retomada | `hmac_pela_ligacao_http` |
| marcador (RC6), queda em todo ponto | `hmac_a_chave_como_marcador_sobrevive_a_queda` |
| supervisor, três quedas | `hmac_o_supervisor_atravessa_tres_quedas` |
| WAL com segredo: criado 0600 mesmo se já existia 0644; permissões abertas param a retomada | `o_wal_com_o_segredo_e_so_do_dono` |
| programa meio ligado (`bind` + `--host`): a derivação e o papel atravessam a camada | `hmac_atravessa_um_host_em_camadas` |
| no Python, o compensador chega pelo papel, na saga e na recuperação | `no_python_o_compensador_chega_pelo_papel` |
| com a âncora da RC4, a opção é recusada antes de qualquer efeito | `com_a_ancora_da_rc4_a_derivacao_nova_e_recusada` |
| com MCP, a opção é recusada antes de o servidor ser iniciado | `com_mcp_a_derivacao_nova_e_recusada` |
| um WAL forjado com a derivação nova, para programa temporal ou com MCP: `recover` e `resume` recusam sem contatar provedor, âncora nem servidor MCP | `um_wal_forjado_nao_fura_os_bloqueios` |
| o WAL com segredo: nasce 0600, não segue link, não é recriado pelo `append` | `wal::tests::a_wal_with_the_secret_is_born_private_and_is_never_recreated` |

**Correspondência Lean × ARX × Python.** O modelo não tem valor de chave, então o que há para
corresponder é o papel: nos mundos de teste da E2c, o compensador (`krefund`, `release`) só é
aceito se chegar por `compensate`, e as demais ferramentas só por `call`, no ARX e no Python. Os
resultados estão na seção 27.

## 27. Endurecimento das chaves: resultados e revisão (30/11)

### Correspondência e `St.blame`

| conjunto | lados | programas | execuções | divergências |
| --- | --- | --- | --- | --- |
| casos hostis da E2c, com o papel da compensação conferido no host | Lean × ARX × Python | 27 | 216 | **0** |
| gerados da E2c (`gerados.json`), idem | Lean × ARX × Python | 1500 (1428 compilam) | 11424 | **0** |
| `St.blame` (`blame.json`): hostis e gerados nas entradas em que a reconciliação devolve um valor fora do tipo | Lean × ARX | 1527 (1455 compilam) | 4365 | **0** |

- **Papel.** Nos mundos de teste da E2c, `krefund` e `release` só são aceitos por `compensate`, e
  as outras ferramentas só por `call`, no ARX e no Python. O `gerados.json` saiu idêntico ao de
  `c5f168b`: conferir o papel não mudou nenhum traço.
- **`St.blame`.** 736 das 4365 execuções terminam no R0640 do ARX (o monitor de tipo sobre a
  resposta crua do host), com o mesmo traço do ramo `.blame` do modelo, inclusive a compensação da
  operação que fica registrada. **Só Lean × ARX:** o runtime Python não tem monitor de tipo na
  fronteira (não tem host de resposta crua), como na E4. Cobrir o Python exigiria acrescentar o
  monitor ao runtime, o que ampliaria a etapa; não fiz. `Unit` não carrega valor a conferir, então
  o mundo de teste só culpa as ferramentas que devolvem valor.

### Mutações

| conjunto | detectadas |
| --- | --- |
| endurecimento (`bench/fluxo/e2/mutacoes_chaves.json`) | 30 de 30 |
| F₂ (`bench/fluxo/e2/mutacoes.json`), de novo | 20 de 20 |
| E4 (`bench/fluxo/e2/mutacoes_e4_30-11.json`), de novo | 28 de 28 |

As do endurecimento desfazem: o papel da compensação (ARX na saga e na recuperação, Python na saga
e na recuperação, host em camadas); a separação de domínios, o contador e a codificação da
mensagem; a versão desconhecida; a citação da operação (linha e HTTP) e o provedor de teste que a
usa; a identidade na consulta por chave; a releitura do segredo na retomada; o WAL legado que
continua legado; o tipo do cabeçalho; as permissões, o link e a recriação do WAL; o host que não
adota a derivação; e as recusas com a âncora e com MCP, em `run`, `resume` e `recover`.

### Revisão independente: duas rodadas

**Primeira rodada** (sobre a primeira versão). Reproduziu os testes, conferiu a derivação (vetores
da RFC 4231 e os fixos recalculados à parte), procurou vazamento do segredo e troca de identidade
em operação pendente (não achou), e demonstrou mutações sobreviventes.

| achado | severidade | tratamento |
| --- | --- | --- |
| a regra nova da âncora aceitava um recibo de outra execução como desfecho (demonstrado), também em escopo legado | **ALTA** | ver "A âncora" abaixo: a regra foi desfeita |
| a âncora guardaria (execução, `k{n}`, identidade) em claro | MÉDIA | deixou de existir: nenhuma identidade derivada chega à âncora |
| um `athc` antigo retomaria um WAL `hmac` como legado | MÉDIA | **corrigido**: o cabeçalho com segredo tem o tipo `run-keyids1`, que o executor antigo recusa (`W0004`, por leitura do código antigo) |
| seis mutações sobreviviam (WAL que já existia, host em camadas ×2, consulta HTTP, cabeçalho no ramo GET, recuperação no Python) | MÉDIA | **corrigido**: quatro testes novos e o cabeçalho montado num lugar só; as seis são detectadas |
| o segredo podia ir para um arquivo 0644 | MÉDIA | **corrigido**: criação exclusiva 0600, sem recriação pelo `append`, `K0005` na retomada |
| `redact` morto; `set_key_ids` degradava em silêncio; `--key-ids` inválido na retomada; `run` de 4 GiB; textos | BAIXA | corrigidos (`K0006`, `K0007`) |

**Segunda rodada** (sobre o conserto da âncora). Confirmou fechadas as MÉDIAS e BAIXAS, e **reabriu
a ALTA**: a conferência entre escopos comparava a chave do provedor como texto, e a mesma chave em
maiúsculas a contornava (recibo de outra execução ancorado, demonstrado). Apontou ainda que a
regra não barrava identidades que nenhuma reserva compromete na âncora (a da compensação, as de
outros clientes do provedor) e que o cliente, ao reler a cadeia, não tinha como conferir a
unicidade entre escopos. Achados menores, corrigidos: o `append` sem teste, o link trocado em
silêncio, a ordem em `require_private` e em `BoundHost::set_key_ids`.

### A âncora: onde parei

A regra "o executor compromete a identidade na reserva" não é um conserto local: troca *quem
calcula* a identidade esperada do recibo, e com isso a garantia da RC4 de que um recibo só serve à
operação daquela execução. Duas rodadas acharam, cada uma, um jeito de ancorar o recibo de outra
execução. Pela condição da decisão ("se houver mudança nas garantias, interromper"), **desfiz a
regra**: `lifecycle.rs` é o de `c5f168b`, sem diferença, e a derivação nova é recusada com
autoridade temporal (`K0008`). O endurecimento vale hoje para as execuções sem âncora: protocolo de
linha, `bind` HTTP, marcador da RC6, com WAL, retomada, recuperação e supervisor.

Para valer também com a âncora, vejo dois caminhos, nenhum adotado:

1. **A âncora recebe o segredo na abertura do escopo** e calcula a identidade como calcula hoje
   `{run}:{key}`. A regra da RC4 fica exatamente a de antes. O custo: o segredo deixa de morar só
   no WAL (contraria a decisão de 30/11) e passa a depender de a âncora guardá-lo bem.
2. **O recibo passa a citar a execução** (o provedor assina também uma marca do escopo). A âncora
   não precisa do segredo, mas muda o contrato do recibo com o provedor (RC4) e dá ao provedor uma
   marca comum às operações da mesma execução.

A terceira rodada, sobre a árvore depois de desfeita a regra, está no fim desta seção.

### Decisão do Antonio sobre a âncora e a ativação (30/11, noite)

- **A âncora:** o bloqueio `K0008` fica. Não se compartilha o segredo com a âncora nem se muda o
  contrato do recibo nesta etapa; a garantia da RC4 permanece como é. A compatibilidade entre a
  derivação nova e a autoridade temporal é uma etapa independente.
- **Ativação:** F₂ e a derivação nova continuam disponíveis por ativação explícita, desligados por
  padrão, e não precisam ser ativados juntos.
- **Validação final pedida e feita:** o binário anterior ao endurecimento contra um WAL novo
  (recusa com `W0004`, nada enviado, acima); MCP com a derivação nova bloqueado (`K0009`) até
  haver validação própria; revisão independente curta da árvore final (a seguir).
- **Merge:** autorizado para os componentes revisados, depois da revisão final sem achado ALTA,
  do CI verde e da confirmação de que os vereditos e artefatos históricos não mudaram; sem
  ativação padrão. O relatório e o commit consolidado vão ao Antonio antes da execução.
- **Próxima prioridade:** o Λgent-01 (API real, F₂ e HMAC por ativação explícita, ferramentas
  externas controladas, persistência, retomada, evidências verificáveis). A integração da
  derivação nova com a RC4 não o bloqueia.

### Revisão independente final (terceira rodada, curta)

Sobre a árvore depois de desfeita a regra da âncora e com os bloqueios `K0008` e `K0009`.
**Não há achado ALTA.**

- **A âncora não mudou:** `git diff c5f168b -- crates/arx/src/lifecycle.rs` é vazio; em
  `ath-world`, só o `compensates` do provedor; o registro unificado e o recibo não foram tocados.
- **`K0008` é hermético:** `temporal` vem do módulo; a derivação só chega aos hosts por
  `Arx::set_key_ids`. Com WALs forjados (`run-keyids1` para o programa da RC4) e portas que
  registram conexões, `run`, `recover` e `resume` recusaram sem contatar o provedor.
- **Modo legado inalterado:** nenhum teste, script ou artefato do Ciclo 1 mudou; `rc1` e `rc4`
  passam.
- **O script do WAL antigo prova o que diz.**

| achado | severidade | tratamento |
| --- | --- | --- |
| `K0009` em `recover` e na fase 1 de `resume` só saía depois de o servidor MCP ser iniciado (WAL forjado) | MÉDIA | **corrigido**: as duas recusas saem de `keyid::refusal`, conferida antes de montar o host em `run`, `resume` e `recover`; teste e mutações novos |
| em `resume --anchor`, a fita era conferida na âncora (uma leitura) antes do `K0008` | BAIXA | **corrigido**: a recusa vem antes da leitura |
| `K0008` em `recover`/`resume` sem teste | BAIXA | **corrigido** (`um_wal_forjado_nao_fura_os_bloqueios`) |
| `mutacoes_e4_30-11.json` e `mutacoes_chaves.json` gravados num estado intermediário | BAIXA | regravados sobre a árvore final |
| o script do WAL antigo não conferia os bytes do WAL | BAIXA | **corrigido** (soma SHA-256 antes e depois) |
| frases desatualizadas nas seções 9, 26 e 27 | BAIXA | corrigidas |

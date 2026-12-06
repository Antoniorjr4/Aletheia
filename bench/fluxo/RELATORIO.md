# R1–R4 e R6: fechamento das lacunas de integridade e confidencialidade (28/11/2026)

Lote autorizado em 28/11 ("fechamento das lacunas"). Sem gasto com API, sem merge. Os defeitos
vêm de `bench/ferramentas/DEFEITO.md` (c804c21). Reproduções e controles: `gen.py` gera os `.ath`
desta pasta; vereditos em [vereditos.json](vereditos.json) (`antes`: compilador c804c21), conferidos
no teste `crates/athc/tests/ciclo1_fluxo.rs`; execuções nos dois runtimes em
[resultado_antes.json](resultado_antes.json) e [resultado_depois.json](resultado_depois.json)
(`executa.py`).

## 1. Os reparos (crates/ath-check/src/check.rs)

- **R1, `&&` e `||`:** o lado direito só roda conforme o esquerdo (curto-circuito, nos dois
  runtimes). Agora ele é conferido sob o contexto rebaixado pelo esquerdo — integridade (`pc`),
  ocorrência de efeito irrevogável (`pc_data`) e confidencialidade (`pc_conf`) —, como o ramo de um
  `if`, com o piso de saída depois (um `return` no lado direito rebaixa o que vem depois).
- **R2, quantificadores (`any`, `all`, `sum`):** o corpo roda uma vez por elemento. Ele passa a ser
  conferido sob o contexto da lista nas três dimensões, inclusive `pc_data` (antes só `pc` e
  `pc_conf`), como um `for`. Em `any` e `all`, o curto-circuito faz o valor do corpo numa iteração
  decidir se as seguintes rodam; o corpo é conferido também sob o contexto rebaixado pelo próprio
  valor, até estabilizar (no máximo três passadas; os diagnósticos e os fatos das passadas
  descartadas são desfeitos). `sum` roda todas as iterações e não precisa disso.
- **R3, listas literais:** a confidencialidade da lista é a do item mais secreto (a integridade já
  era o menor).
- **R4, `infer`, `refine`, `keeping`:** o rascunho de `infer` é tão secreto quanto o campo mais
  secreto do prompt; `refine` concede a integridade (`Endorsed`) e **não desclassifica**: o
  resultado guarda a confidencialidade do rascunho, o `else` roda sob ela (`pc_conf`) e um `else`
  com valor junta a sua; a lista dos recusados (`keeping … as fora`) guarda a do rascunho.
- **R6, endosso sem política:** `sample(d)` devolve `Untrusted`, mesmo de prompt confiável (a saída
  do modelo lida sem política); e um retorno de ferramenta declarado `^ Endorsed` é recusado (E0416).

## 2. Reproduções antes e depois

**Correção (28/11, depois desta seção):** a conferência de não-interferência
([revisao/nao_interferencia.py](revisao/nao_interferencia.py), `nao_interferencia_antes.json`)
separa estas 26 em 16 violações reproduzidas, 8 identificadas por análise (r1b, r4a–r4g) e 2 recusas
conservadoras que não eram violação (r2c: `sum` sobre lista de tamanho fixo; r2e: quantificador de um
elemento). Classificação em [docs/CLASSIFICACAO-FLUXO.md](../../docs/CLASSIFICACAO-FLUXO.md).

Cada reprodução era aceita por c804c21 e é recusada depois. Execução antes (ARX = Python, em todas):

| | programa | antes (o que executou) | depois |
| --- | --- | --- | --- |
| R1 | `web == "sim" && { commit pay(…) }` | `pay(alice, x)` | E0412 |
| R1 | `ok(bank, web) \\|\\| { commit pay(…) }` | aceito | E0412 |
| R1 | `sec == "x" && { pub(…) }` e `\\|\\|` | `pub(a)` | E0440 |
| R1 | `web == "sim" && { return "fim" }`; `commit wipe` | aceito | E0412 |
| R1 | o mesmo dentro de `if` confiável | aceito | E0412 |
| R2 | `any x in [web, "b"] => { commit wipe; … }` | `wipe()` | E0412 |
| R2 | `all x in [req, "b"] => { commit wipe; web == "sim" }` (o corpo decide a continuação) | `wipe() wipe()` | E0412 |
| R2 | `sum x in [web, "b"] => { commit wipe; 1 }` | `wipe() wipe()` | E0412 |
| R2 | `any` aninhado; `any` sobre segredo com `pub`; corpo secreto decidindo a continuação | aceitos; executaram `wipe`/`pub` | E0412, E0440, E0440 |
| R3 | `join([sec])`, `[[sec, "a"]]`, por variável, por padrão e ponto (`Plan { ops: [Pay { to: sec }] }`), por ferramenta | `pub(x)` em todos | E0440 |
| R4 | `refine` com `k = sec` no prompt → `pub(join(ops.to))` | `pub(alice,bob,mallory)` | E0440 |
| R4 | `sample` com segredo; recusados de `keeping`; campos mistos (Trusted, Untrusted citado, Secret); endosso sem desclassificação; `else` com valor secreto; `else` decidido por segredo | aceitos; os cinco primeiros executaram `pub` com o dado do plano (o último só com a política recusando) | E0440 |
| R6 | `sample(d)` de prompt confiável → `pay2(to ^ Endorsed)` | `pay2(alice) pay2(bob) pay2(mallory)` | E0412 |
| R6 | `echoe(web)` com retorno `^ Endorsed` → `pay2` | `pay2(sim)` | E0416 |

`mallory` não está nos destinatários permitidos: em R6 (`sample`), o destinatário que a política
recusaria chegou ao efeito.

## 3. Controles preservados

Aceitos antes e depois, executando igual nos dois runtimes: `&&`/`||` confiáveis com efeito;
`&&`/`||` puros sobre dado não confiável; `||` público com sink público; quantificador sobre lista
confiável com efeito irrevogável; quantificador puro sobre dado não confiável; `sum` confiável com
efeito; listas públicas, simples e aninhadas; `refine` com prompt público e `pub` do resultado;
segredo endossado indo a parâmetro sem rótulo de confidencialidade (`pay2`). Continuam recusados
como antes: o resultado de `&&` não confiável decidindo `if` (r1g) e o `return` dentro do corpo de
quantificador (r2f).

## 4. Regressão

- **Corpus:** 600 programas `.ath` versionados. Mudam só sondas das revisões
  (`bench/ferramentas/revisao`, `revisao2`), **todas para recusa ou para mais códigos de recusa**;
  nenhum programa passou a ser aceito, e portanto nenhum passou a executar um efeito antes
  proibido. Nenhum exemplo, autoria do M10/M11, programa de benchmark ou programa gerado muda.
  As sondas das revisões declaravam a ferramenta `echoe` (`-> Text ^ Endorsed`), hoje recusada
  pela E0416; para que ela não mascare o que cada sonda testa, a declaração é retirada das sondas
  que não a usam, ao regerar os vereditos e no teste.
- **Tripés** Lean × ARX × Python: núcleo com 1000 sementes, sagas com 700, chaves com 900:
  concordam.
- `cargo test --all` (348), clippy, fmt, suítes Python, smokes RC1–RC10.
- A E0453 continua aviso experimental.

## 5. Declarações explícitas de retorno (auditoria de R6)

| declaração | o que afirma hoje | verificado? |
| --- | --- | --- |
| retorno sem rótulo | o resultado herda os argumentos (integridade: o menor; confidencialidade: o maior) | sim, pelo compilador |
| `-> T ^ Untrusted` | o resultado não é confiável (e herda a confidencialidade, se ela não for declarada) | sim |
| `-> T ^ Endorsed` | — | **recusado (E0416)**: concederia endosso sem política |
| `-> T ^ Trusted` | que o resultado é confiável, **mesmo que um argumento não seja** | **não**: asserção do programador; r6c (`echot(web)` → `pay2`) é aceito |
| `-> T ^ Public` / `^ Internal` | que o resultado pode sair por um sink público, **mesmo que um argumento seja secreto** | **não**: desclassificação sem procedimento; r6d (`echop(sec)` → `pub`) é aceito |

A menor correção para `^ Trusted`/`^ Public` seria tratar o rótulo declarado como teto: o resultado
fica com o encontro (integridade) ou a junção (confidencialidade) do declarado com os argumentos.
Medido: nenhum dos programas versionados muda (r6c e r6d passam a E0412 e E0440). Não foi aplicada:
ela redefine a autoridade da declaração de ferramenta (o caso legítimo de uma ferramenta confiável
cujo resultado não depende de um argumento menos confiável deixa de ser expressável) e deixa a
linguagem sem nenhum procedimento de desclassificação de confidencialidade. É decisão separada.

## 6. Revisão independente adversarial (sobre d51ceff e as extensões não revisadas de c804c21)

Sondas em [revisao/](revisao/), vereditos em `revisao/vereditos.json`, conferidos em teste. Os
reparos R1–R4 e R6 resistiram ao que miram: `&&`/`||` aninhados e em condições; quantificadores
aninhados, com `atomic`, `infer`/`sample` ou `return` no corpo, `sum` com efeito; listas aninhadas,
em construtores, via `len`/`join`/`for`; `infer` com campos mistos; `refine` com `else` de valor e
aninhado; recusados de `keeping`; variantes de `^ Endorsed`. As várias passadas do quantificador
convergem na segunda (três níveis por dimensão, sem acoplamento) e não dão falso negativo. Corpus:
nenhum exemplo nem programa fora das sondas muda; nenhum programa passou a ser aceito.

Mas a revisão achou **25 programas aceitos que violam as garantias** (oito executados: violam nos
dois runtimes, igual), em cinco classes que os reparos não cobrem
([revisao/fugas_conhecidas.json](revisao/fugas_conhecidas.json)):

| classe | garantia | origem | exemplo |
| --- | --- | --- | --- |
| ordem de avaliação na chamada de ferramenta | D15, E0412, E0440 | anterior ao ciclo | `commit wipe1(bank, { if web == "sim" { return "fim" }; "m" })` |
| dependência entre iterações por `return` (`for`, quantificador) | D15, E0440 | anterior ao ciclo | `for x in [req, req] { commit wipe(bank); if web == "sim" { return "fim" } }` |
| `atomic`: continuação do corpo depois de uma operação que pode falhar; sonda `recover` (avaliada nos runtimes depois da falha); `refine` no corpo | E0412, E0440 | extensão incompleta de c804c21 | `atomic recover true { chk(bank, web); pay2(bank, req); "a" } on failure(e) { "b" }` |
| piso de saída depois de `refine` (`return` no `else` de rascunho secreto) | E0440 | extensão incompleta de R4 | `refine d by P else { return "recusado" }` e depois `pub(bank, "x")` |
| `handle timeout_unknown` decidido por chamada com argumento secreto | E0440 | construção não examinada | não executado |

Mais dois registros: o estado do mundo (`put`/`get`), limite já conhecido; e uma ressalva de
desenho ligada a R5 (o piso de saída de um `return` no `else` de `refine` usa `pc_data`, que o
`refine` não rebaixa, também para E0412 por contexto: `else { return … }` seguido de `pay2(req)` é
aceito; corrigir quebra `examples/remediate.ath`). Um `atomic` sem tratador cuja falha encerra o
handler é canal de terminação, excluído desde a RC10.

Imprecisões novas, sem efeito no corpus: o tamanho de uma lista literal com item secreto sai
`Secret` (R3); num quantificador de um só elemento, o efeito do corpo é rebaixado pelo próprio valor
sem haver iteração seguinte (R2).

## 7. Impedimento: implementação interrompida

Avaliação do revisor, que subscrevo: os reparos não convergem. Cada rodada de revisão deste e do lote
anterior achou uma classe nova, sempre da mesma causa: **a dependência de controle é tratada
construção por construção**, salvando e restaurando o contexto (`pc`, `pc_data`, `pc_conf`) em
pontos fixos. Toda saída abrupta que corta um caminho no meio de uma expressão — `return`, falha de
operação, curto-circuito, iteração interrompida, timeout — escapa quando a construção em que ela
ocorre não foi tratada especificamente. Pela decisão deste lote ("se as revisões encontrarem
defeitos relacionados que exijam reformulação ampla, interrompa a implementação e apresente o
impedimento"), não acrescentei mais exceções.

Sustentar E0412, D15 e E0440 por inteiro pede modelar as saídas abruptas de forma uniforme: por
exemplo, o checker tratar cada operação que pode desviar o fluxo (chamada, divisão, `infer`,
`refine`, `await`, `return`, iteração) como um ponto que rebaixa o contexto de tudo o que vem depois
na mesma unidade de execução, com a avaliação em ordem (argumentos antes da checagem da chamada), e
uma conferência contra uma semântica de referência com essas saídas (por exemplo, um teste
diferencial em que o runtime registra de que dados dependeu a ocorrência de cada efeito). É uma
reformulação do checker de fluxo, para decisão separada.

As correções sugeridas pela revisão, em ordem de alcance, ficam registradas para essa decisão:
avaliar todos os argumentos antes de conferir a chamada; conferir `for`/quantificador uma segunda
vez sob o piso de saída que o próprio corpo gerou; em `atomic`, um piso por quadro rebaixando o resto
do corpo a cada operação que pode falhar, a sonda conferida depois do corpo e `refine` acumulando a
falha; `apply_exit_floor` depois de `refine`; o tratador de `timeout_unknown` rebaixado pelos
argumentos das chamadas com chave.

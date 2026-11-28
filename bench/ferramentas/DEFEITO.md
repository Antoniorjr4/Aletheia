# Rótulo do resultado de ferramenta: defeito, reparo e o que continua aberto (28/11/2026)

Registrado na decisão final sobre a E0453 (item 4) e corrigido no lote "correção prioritária de
integridade e confidencialidade" de 28/11. Sem gasto com API, sem merge.

## 1. O defeito

No checker (`crates/ath-check/src/check.rs`, fim da função da chamada de ferramenta), um retorno sem
rótulo era `Trusted` e `Public`, independentemente dos argumentos:

```rust
let lab = rl.unwrap_or(Label::Trusted);
… .with_conf(self.conf_of(&tool.ret).unwrap_or(Conf::Public));
```

Os argumentos só entravam no resultado dentro da condição de `await` e do `recover` de `atomic`
(`taint_calls`). Um dado `Untrusted` ou `Secret` que passava por uma ferramenta com retorno sem
rótulo saía `Trusted` e `Public`: chegava a parâmetro `^ Endorsed` (E0412), decidia efeito
irrevogável (D15) e saía por sink `^ Public` (E0440). Anterior ao ciclo (a regra está no checker
desde 6e96aea). Gravidade alta.

A revisão independente achou a mesma família na **falha** da ferramenta: o `e` de `on failure(e)` e
o `cf` de `on compensation_failed(cf)` eram `Trusted`/`Public`, embora o ARX e o Python ponham neles
o código e a mensagem do provedor; e o tratador (com o valor do `atomic`) depende de uma chamada do
corpo ter falhado, o que depende dos argumentos dela. Ainda: a junção do valor do corpo com o do
tratador perdia a confidencialidade do corpo.

## 2. O reparo

Uma regra só, a que já existia em `taint_calls`, aplicada a todo retorno sem rótulo:

- **retorno sem rótulo de integridade:** o resultado recebe o menor rótulo dos argumentos (fora
  capacidade e `IdemKey`);
- **retorno sem rótulo de confidencialidade:** o resultado recebe o maior; as duas dimensões são
  independentes (`-> Text ^ Untrusted` sem rótulo de confidencialidade herda a dos argumentos);
- **rótulo explícito:** vale como declarado (seção 4); em condição de `await` e `recover`, os
  argumentos entram mesmo assim, como antes;
- **sem argumento:** o rótulo vem da declaração (seção 5, limite);
- **falha no corpo de `atomic`:** toda operação do corpo que pode falhar acumula o encontro dos
  rótulos do que decide a falha com o contexto (`pc`, `pc_data`) e a junção das confidencialidades com
  `pc_conf`: a chamada de ferramenta (os argumentos), a chamada ao modelo (`infer`, os campos do
  prompt), `sample` (a saída do modelo, Untrusted), a condição de `await`, o divisor de `/` e a sonda
  `recover`. O `e`/`cf` é `Untrusted` (texto do provedor) com essa confidencialidade; o tratador roda
  com o contexto rebaixado por ela, como um ramo; o valor de um `atomic` com tratador também; um
  `return` num tratador rebaixa o que vem depois do `atomic` (como depois de `if dado { return … }`);
  e a junção corpo/tratador junta as duas dimensões.

## 3. Reproduções, antes e depois

Executadas nos dois runtimes por [executa.py](executa.py): [resultado_antes.json](resultado_antes.json)
(compilador b77b8a0) e [resultado_depois.json](resultado_depois.json). `web ^ Untrusted`,
`sec ^ Secret`, `req ^ Trusted`; as ferramentas devolvem o argumento.

| programa | fluxo | antes (compilador; ARX = Python) | depois |
| --- | --- | --- | --- |
| t1 | `echo(web)` → `pay(to ^ Endorsed)` | aceito; `pay(alice, alice)` | E0412 |
| t1b | `echo(web)` decide `commit pay` | aceito; `pay` executa | E0412 |
| t1c | o mesmo, `echo(web)` na condição | aceito; `pay` executa | E0412 |
| t4 | `echo(join(fora.to))` → `pay2(to ^ Endorsed)` | aceito; `pay2(mallory)` | E0412 |
| t5 | `echo(sec)` → `pub(x ^ Public)` | aceito; `pub(s3gr3do)` | E0440 |
| t6 | `mix(req, web)`, um confiável e um não confiável | aceito | E0412 |
| t7 | `mix(req, sec)`, um público e um secreto | aceito; `pub(alices3gr3do)` | E0440 |
| t10, t10b | aninhada: `echo(echo(web))`, na expressão e numa variável | aceito | E0412 |
| t11 | variáveis e cálculo entre duas ferramentas | aceito | E0412 |
| t12 | construtor `Box { v: echo(web) }` | aceito; `pay` executa | E0412 |
| t13 | `echo(web)` no corpo de `atomic` → `pay2` | aceito; `pay2` executa | E0412 |
| t15 | `echo(echo(sec))` → `pub` | aceito; `pub(s3gr3do)` | E0440 |
| t17 | retorno de registro `mkop(web)` desmontado por `match` | aceito | E0412 |
| t21 | falha de `echo(web)` no corpo decide `commit pay` | aceito; `pay` executa | E0412 |
| t22 | `e` (mensagem do provedor) → `pay2(to ^ Endorsed)` | aceito; `pay2` executa | E0412 |
| t13b | `await echo(web) == "ok"`, e o valor do `atomic` decide `commit pay` | E0417 | E0417 e E0412 |
| t13c | `recover ok(web)` | E0417 | E0417 |
| t0, t2, t5b | controles diretos e retorno `^ Untrusted` | E0412, E0412, E0440 | iguais |
| t6b, t7b, t8, t9, t14, t18, t19, t20 | argumentos confiáveis e públicos; sem argumento; condição confiável; endossado com literal; `atomic` confiável com efeito no tratador; mensagem em parâmetro sem rótulo | aceitos; executam | aceitos; executam igual |
| t2b, t16 | retorno `^ Trusted` e `^ Public` explícitos | aceitos | aceitos (seção 4) |
| t3 | endossado passa por ferramenta, com outro elemento | aceito | aceito: rótulo correto, origem perdida (E0453) |

Os dois runtimes concordam em todas as execuções, antes e depois, exceto t17 antes, por uma
diferença de protocolo de host (seção 6). Com `web = "mallory"`, t1 antes do reparo parava em R0630
nos dois: o `requires` em execução continuava conferindo o conteúdo.

Corpus: dos 488 programas `.ath` versionados, só t1, t1b, t1c, t4 e t5 mudam de diagnóstico (os
outros novos já nasceram com o reparo). Nenhum exemplo, autoria do M10/M11, programa de benchmark ou
programa gerado dos tripés muda (núcleo com 1000 sementes, sagas com 700, chaves com 900).

**Segunda revisão (só a extensão a `atomic`).** Achou mais quatro formas da mesma família, todas
corrigidas com reprodução prévia ([revisao2/](revisao2/), vereditos em `revisao2/vereditos.json`):
`return` num tratador seguido de `commit` (p15–p15d); a sonda `recover` escolhendo o tratador e
entrando no `cf` (p02, p03); `await` sobre dado secreto sem ferramenta (p01, p20); e falhas que não
são de ferramenta: divisão por zero (p10, p11), saída do modelo fora do tipo em `sample` (p08, p09) e
falha do provedor em `infer` (p04–p06). As 24 sondas compilavam antes e são recusadas depois (p07 é
inválida por outra regra). Uma recusa conservadora fica registrada: um `atomic` interno com os dois
tratadores não deixa a falha subir, mas as chamadas dele ainda contaminam o externo (p21). Estas
últimas extensões (`await`, divisão, `sample`, `infer`, `recover`, `return`) não passaram por uma
terceira revisão independente.

## 4. Retorno explicitamente confiável

O compilador aceita `-> T ^ Trusted`, `^ Endorsed`, `^ Public` ou `^ Internal` em qualquer
ferramenta, e o resultado recebe esse rótulo sem condição: sem aviso, sem registro, sem autoridade.
Quem faz a declaração é quem escreve o programa. A hipótese é que o programador sabe que o resultado
não depende de dado menos confiável (ou menos público) do que o declarado.

Três casos que a declaração não distingue:

1. **ferramenta confiável com resultado independente dos argumentos** (`get_accounts() -> Text ^ Trusted`;
   `get_page(path ^ Endorsed) -> Text ^ Trusted`, a página do CMS da empresa). É o uso do corpus:
   quase todas as declarações explícitas são de ferramentas sem argumento de dado;
2. **ferramenta que transforma o que recebe** (`echot(web) -> Text ^ Trusted`, t2b): a declaração é
   falsa e lava o dado. O retorno sem rótulo, depois do reparo, é o caminho correto;
3. **validação ou desclassificação**: a Aletheia tem um procedimento auditado para integridade, o
   `refine … by política`; não tem procedimento para confidencialidade. Uma declaração `^ Public` num
   retorno que recebeu segredo (`pubret(sec)`, t16) é uma desclassificação não auditada, e
   `-> T ^ Endorsed` concede Endorsed sem política (revisão: a18).

**Limitação registrada:** a semântica atual permite que uma ferramenta arbitrária afirme confiança ou
publicidade sem controle. Contraexemplos: t2b, t16; revisão a15, a16, a18, a19 (`echot(echo(web))`
decide `commit pay`). Alcance: toda declaração explícita de retorno; a única contenção dinâmica é a
do ARX em ferramentas MCP, quando o servidor envia `_meta.ifc` (seção 6). Recomendação, para decisão:
emitir um aviso (e registrar no Codex) quando o rótulo explícito do retorno sobe a integridade acima
do encontro dos argumentos ou desce a confidencialidade abaixo da junção; avaliar proibir
`^ Endorsed` em retorno de ferramenta. Nada disso foi feito neste lote.

O reparo dos retornos implícitos **não** resolve as declarações explícitas.

## 5. Limite: estado do mundo

"Sem argumento, o rótulo vem da declaração" supõe que o que a ferramenta lê não foi escrito por dado
menos confiável. A revisão mostrou que não é assim: `put(web)` e depois `get()` (sem argumento, sem
rótulo) devolve o dado não confiável como `Trusted`; o mesmo com segredo, inclusive escrito sob ramo
secreto (revisão a01–a04, executadas nos dois runtimes). A falha de uma ferramenta também pode
depender do estado. Fechar isso pede rastrear, por efeito, o que foi escrito no mundo, e entre
execuções não há como; o caminho hoje é declarar `^ Untrusted` (ou `^ Secret`) no retorno de
ferramentas que leem estado que dado não confiável pode escrever. Registrado como limite, não
corrigido.

## 6. Compilador × runtimes

- **Sem `bind`** (mundo simulado, `--host tcp`, runtime Python): os runtimes não atribuem rótulo; os
  rótulos são só estáticos. Não há contrato de retorno executado, e portanto não há contradição.
- **ARX com MCP (`bind`)**: o ARX usa o rótulo declarado, com o padrão `Trusted`/`Public` para o
  retorno sem rótulo (`crates/arx/src/bind.rs`, `int_label`/`conf_label`). Se o servidor marca o
  resultado `untrusted` e a declaração é confiável, o valor não entra (R0649); se o servidor diz que é
  mais secreto do que o declarado, também não (R0648). Depois do reparo, o compilador trata um retorno
  sem rótulo como "herda os argumentos", e o ARX como "Trusted/Public". As hipóteses diferem, mas na
  direção segura: o rótulo estático é sempre menor ou igual ao que o ARX espera, então o ARX só pode
  recusar mais (por exemplo, um resultado que o servidor marca `untrusted` numa chamada com
  argumento não confiável, que o compilador já trata como Untrusted). Recusa espúria, não aceitação
  indevida. Não mudei o protocolo; alinhar R0648/R0649 ao rótulo estático de cada chamada fica como
  recomendação.
- **Python e `bind`**: o runtime Python recusa programas com `bind` (R0641). A conferência dinâmica do
  rótulo de retorno existe só no ARX.
- **Achado de protocolo, fora dos rótulos**: o host TCP do ARX (`RemoteHost::value`) transforma um
  objeto ou uma lista JSON em texto; o runtime Python aceita o registro. Um retorno de registro ou de
  lista via `--host tcp` diverge (t17 antes; revisão z01).
- **Achado de execução, fora dos rótulos**: `commit pay(bank, echo(bank, …), …)` aborta com R0301 nos
  dois runtimes (o `commit` é consumido pela chamada interna), embora o compilador aceite a forma.
  Falha fechada; registrado.

## 7. Defeitos de outra natureza, achados pela revisão e não corrigidos

Violam as mesmas garantias por outras construções, não pelo resultado de ferramenta. Reproduções em
[revisao/](revisao/) (vereditos em `revisao/vereditos.json`, conferidos em teste). Não foram
corrigidos: o lote autorizou o defeito do retorno de ferramenta; cada um pede autorização própria.

| | construção | garantia | reprodução | menor correção indicada |
| --- | --- | --- | --- | --- |
| R1 | `&&`/`\|\|`: o lado direito não roda sob o contexto rebaixado pelo esquerdo, e os runtimes avaliam em curto-circuito | D15, E0440 | c01, c01b, c02, c02b (executadas: `pay` só quando `web = "sim"`) | avaliar o operando direito com `pc`, `pc_data`, `pc_conf` rebaixados pelo esquerdo, como em `if` |
| R2 | quantificador fora de política: o corpo rebaixa `pc` mas não `pc_data` | D15 | c03, c03c (executadas: `wipe` conta os elementos que satisfazem) | rebaixar `pc_data` pelo rótulo da lista, ou proibir efeito no corpo do quantificador |
| R3 | lista literal não junta a confidencialidade dos itens | E0440 | b01, b01b (executadas: `pub(s3gr3do)`) | juntar a confidencialidade em `list_lit` |
| R4 | `infer` não junta a confidencialidade dos campos do prompt, e `refine`/`keeping … as fora` a zeram | E0440 | b08, b08b, b08c, b11 (só estático: o modelo roteirizado não copia o segredo) | juntar em `infer`; levar a confidencialidade do rascunho ao resultado e a `fora` |
| R5 | o `else` de `refine` não rebaixa `pc_data` | D15 | c04 | **por desenho** (o veredito de uma política auditada); registrado como questão |
| R6 | `sample(d)` de um prompt todo confiável sai `Trusted` e vai a `^ Endorsed` sem política | ajuda da E0412 | revisão a22b | por desenho atual; contradiz o texto "só a política concede Endorsed" |

O R5 e o R6 não são violação das três garantias como escritas; os outros são.

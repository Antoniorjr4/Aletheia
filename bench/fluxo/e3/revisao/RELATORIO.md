# Revisão independente adversarial da E3 (commit eb5e1b3)

> Versionado como foi entregue. As sondas citadas em `/tmp/revisao_e3/` estão nesta pasta; os
> ajudantes de execução (`h.py`, `h2.py`) não foram versionados. O tratamento de cada achado está em
> `docs/CICLO-2.md`, seção 12.

Data: 28/11/2026. Só trabalho local: sem commit, sem push, sem rede paga, sem API de modelo.

## Como foi feito

- **Alvo: eb5e1b3.** Durante a revisão, a árvore de trabalho do repositório mudou: `crates/ath-check/src/flow.rs`
  foi alterado sem commit e `target/release/athc` foi recompilado às 17:51. Para revisar o commit, extraí
  eb5e1b3 com `git archive` em `/tmp/revisao_e3/src` e compilei um `athc` separado em
  `/tmp/revisao_e3/target/release/athc`. Copiei o `ath-flow` do repositório para o lado dele; esse binário é
  de 17:11 e foi gerado do `Core.lean` de eb5e1b3, porque `lean/` não tem mudança na árvore. **Todos os
  vereditos abaixo vêm desse binário.**
- **Execução no ARX:** `h.py`, que usa o host TCP de `bench/ferramentas/executa.py` e aceita argumentos
  literais crus com o prefixo `@`. O cabeçalho é `head.txt`, cópia de `bench/fluxo/revisao/head.txt`. Para
  comparar com o checker anterior, rodei com `ATH_FLOW=/x`: sem o binário, decide o checker anterior.
- **Comandos:**
  ```
  cd /tmp/revisao_e3
  NO_COLOR=1 ./target/release/athc check X.ath                 # veredito E3
  ATH_FLOW=/x NO_COLOR=1 ./target/release/athc check X.ath     # veredito do checker anterior
  ATHC=/tmp/revisao_e3/target/release/athc python3 h.py X.ath '[args1]' '[args2]'
  ```

## Achados

| # | gravidade | origem | resumo |
|---|---|---|---|
| A1 | **ALTA** | E3 (regressão) | nome de parâmetro de evento repetido: o termo pega a primeira declaração, o ARX a última |
| A2 | **ALTA** | herdado do checker anterior | `^ Secret`/`^ Public` dentro de `List[…]` ou em campo de tipo algébrico é ignorado sem aviso |
| M1 | MÉDIA | E3 (regressão) | `^ Trusted` num parâmetro, com chamada sob controle Endorsed: antes era E0412, agora sai certificado |
| M2 | MÉDIA | ARX, anterior à E3 | `Text ^ Trusted ^ Internal` e `own Text ^ Trusted` entram sem atestação, mas os checkers os tratam como Trusted |
| M3 | MÉDIA | escopo não declarado | rótulos no retorno do handler (`-> Text ^ Public ^ Trusted`) são ignorados; o retorno não é canal observado |
| B1 | BAIXA | tradução | `match` sobre variável: um bind com o nome do escrutínio muda o valor de onde os binds seguintes são lidos |
| B2 | BAIXA | argumento de correspondência | oráculos do modelo chaveados por `m`/`pol`/`polls` globais; no ARX dependem do sítio |
| B3 | BAIXA | robustez | `run_flow` usa arquivo temporário de nome previsível; `fs::write` segue symlink |

### A1. ALTA: parâmetros de evento com o mesmo nome (regressão da E3)

`handler_ctx` monta o contexto na ordem da declaração. Em Lean, `Γ.lookup` acha a **primeira** entrada. No
ARX (`run` e depois `lookup`, que percorre a lista em `rev`), vale a **última** ligação. O checker anterior
também resolve pela última e recusava os dois programas abaixo. A E3 descarta os diagnósticos dele e
certifica.

`/tmp/revisao_e3/p01_dup_param.ath`:
```
on go(x: Text[..16] ^ Endorsed, x: Text[..16] ^ Untrusted, s2: Text[..16] ^ Public, s2: Text[..16] ^ Secret) -> Text ! { Bank.Pay } {
  pay2(bank, x)      // pay2(to: Text ^ Endorsed)
  pub(bank, s2)      // pub(x: Text ^ Public)
  "ok"
}
```
- **E3:** `fluxo A.on go: certificado`. **Checker anterior:** `E0412` e `E0440`.
- **ARX, integridade (só o dado Untrusted varia):**
  `["e1","w1","p","S1"]` → `pay2(w1)`; `["e1","w2","p","S1"]` → `pay2(w2)`.
- **ARX, confidencialidade (só o Secret varia):**
  `["e1","w1","p","S1"]` → `pub(S1)`; `["e1","w1","p","S2"]` → `pub(S2)`.

`/tmp/revisao_e3/p02_dup_param_d15.ath` mostra o D15: `on go(x: … ^ Trusted, x: … ^ Untrusted)` com
`if x == "sim" { commit wipe(bank) }`.
- **E3:** certificado. **Checker anterior:** E0412.
- **ARX:** `["t","sim"]` → `wipe()`; `["t","nao"]` → nenhuma chamada.

O parser e o E0 aceitam o nome repetido; nenhum diagnóstico o recusa. **Correção:** recusar nomes
repetidos (E0002), ou montar o contexto na ordem inversa. Os outros ligadores coincidem com o ARX, porque o
ambiente do modelo cresce pela frente: `let`, binds de `match`, refine nomeado com `keeping … as` (inclusive
com `as` igual ao nome do `let`), `on failure`, `for` e quantificadores. A árvore de trabalho já tem
`h.params.iter().rev()`, sem commit.

### A2. ALTA (herdado): rótulo de confidencialidade aninhado é ignorado

`int_label` e `conf_label` em `flow.rs`, assim como `conf_of` e `resolve` em `check.rs`, só leem o rótulo do
topo do tipo. Um rótulo de integridade em `List[…]` ou em campo de tipo algébrico é erro E0004. Um rótulo de
confidencialidade nas mesmas posições é aceito e **descartado**, nos dois sentidos:

- no parâmetro do evento, `xs: List[Text ^ Secret, …]` vira Public;
- no campo de tipo, `type M = | M { b: Text ^ Secret }` vira Public;
- no parâmetro de ferramenta, `xs: List[Text ^ Public, …]` vira um canal Secret, que nenhum observador vê.

Casos demonstrados no ARX:

- `/tmp/revisao_e3/l01_list_elem_secret.ath`: `pub(bank, join(xs, ","))` e `pubL(bank, [sec])`.
  - Veredito: certificado, na E3 e no checker anterior.
  - ARX, `[["a","b"],"S1"]` → `pub(a,b)`, `pubL(['S1'])`.
  - ARX, `[["c"],"S2"]` → `pub(c)`, `pubL(['S2'])`.
- `/tmp/revisao_e3/l02_adt_field_label.ath`: `on go(m: M)` com `pub(bank, m.b)`.
  - Veredito: certificado.
  - ARX: `M { b: "S1" }` → `pub(S1)`; `M { b: "S2" }` → `pub(S2)`.

Não foi introduzido pela E3. Mesmo assim, é uma falha de leitura de rótulos (foco 2): o programa declara o
dado Secret, o `athc` o certifica e o ARX o entrega a um canal `^ Public`. **Correção:** dar E0004 também
para a confidencialidade aninhada, ou propagar o rótulo. A árvore de trabalho já tem `all_labels`, sem
commit; não revisei essa mudança a fundo.

### M1. MÉDIA: `^ Trusted` sob controle Endorsed passa a ser aceito (regressão em relação ao checker anterior)

`siteOk` exige `(occ κ).a ≤ 1` para a ocorrência. Num parâmetro `^ Trusted` (`ri = 0`), o argumento passa
por `l.a ≤ 0`, mas a chamada pode acontecer num ramo decidido por dado Endorsed. O checker anterior usa
`eff = lab ⊓ pc` e dava E0412.

`/tmp/revisao_e3/t04_trusted_param_endorsed_pc.ath`:
```
let p = refine d by P else { return "recusado" }
if len(p.ops) == 2 { payT(bank, req) }      // payT(to: Text ^ Trusted)
```
- **E3:** certificado. **Checker anterior:** E0412.

O teorema protege `⊒ Endorsed`, e a revisão da E1 registrou "Trusted contra Endorsed não provado". Mas a
seção 11 e `mudancas.json` não dizem que a E3 **deixa de recusar** essa classe de programa. Na prática,
`^ Trusted` num parâmetro perdeu o sentido para fluxo implícito. Há duas saídas: declarar isso, ou manter a
recusa com um teto `κ.a ≤ min(r, 1)` na ocorrência dos parâmetros `ri = 0`. Esta segunda é mais estrita e
não precisa de prova nova de solidez, mas muda `chk`. Não é violação de E0412 no sentido Untrusted da
tarefa.

### M2. MÉDIA (ARX, anterior à E3): parâmetro `^ Trusted` sem atestação

Com uma autoridade declarada, `run` exige assinatura só quando o parâmetro casa com
`matches!(&p.ty, TypeExpr::Labeled(_, Trusted, _))`, isto é, rótulo no topo. Mas
`Text ^ Trusted ^ Internal` é analisado como `ConfLabeled(Labeled(…))`, e `own Text ^ Trusted` como
`Own(Labeled(…))`. Nos dois casos o ARX não pede assinatura, e os dois checkers tratam o parâmetro como
Trusted.

`/tmp/revisao_e3/at01_trusted_conf_unattested.ath`:
- `on go(a: … ^ Trusted ^ Internal, b: … ^ Trusted)`: abortado sem assinatura, como deve ser.
- `on go2(a: … ^ Trusted ^ Internal)`: executa `payT('x')` sem assinatura nenhuma.

O teorema não fala de autenticação de entrada. Mas a premissa "os argumentos `Trusted` são de quem diz ser"
falha conforme a ordem dos rótulos. **Correção:** usar `int_label` (com `Own`/`ConfLabeled`) na conferência.

### M3. MÉDIA (escopo não declarado): rótulos no retorno do handler

`on go(sec: … ^ Secret, web: … ^ Untrusted) -> Text ^ Public ^ Trusted { if web == "x" { sec } else { sec } }`
sai certificado (`/tmp/revisao_e3/r01_handler_ret_public.ath`). O resultado do handler volta a quem disparou
o evento. Ele não é observável no teorema e o checker anterior também não o conferia. Mas o rótulo é aceito
sem aviso e o escopo não está nas seções 4, 9 ou 11. Há duas saídas: declarar que o retorno não é canal e
recusar rótulos ali, ou conferir o retorno contra a declaração.

### B1. BAIXA: `match` sobre variável com bind de mesmo nome

Em `flow.rs`, a função `arm` monta `let b₁ = .f₁(x); let b₂ = .f₂(x); …`, onde `x` é o átomo do escrutínio.
Quando o escrutínio é a variável `m`, o átomo é `V("m")`, sem temporário. Com `match m { M { a: m, b: y } => … }`,
o termo lê `y` do valor **religado** (`m.a`). O ARX lê todos os binds do valor original (lib.rs, 1044–1051).
O rótulo é o mesmo, portanto não há fuga, mas a semântica difere e a E4 acusaria. **Correção:** ligar o
escrutínio a um temporário.

### B2. BAIXA: o ARX como instância do modelo pede oráculos indexados pelo sítio

- O oráculo do modelo é chaveado por `m = modelo|tipo|campos`. No ARX, o prompt muda com `quote(…)` e com o
  cabeçalho da fotografia.
- `verdict pol v` é chaveado pelo texto da política. No ARX, o veredito usa também as obrigações levantadas
  **no sítio** do `refine`.
- `polls` é um número só para todos os `await`. No ARX, depende do `within` de cada um.

Isso não quebra a não-interferência entre duas execuções do mesmo programa, porque cada sítio é fixo. Mas o
argumento de correspondência da seção 5 precisa dizer que os oráculos são indexados pelo sítio, ou incluir
o sítio em `m` e `pol`.

### B3. BAIXA: arquivo temporário do `ath-flow`

`run_flow` escreve `$TMP/ath-flow-{pid}-{tid}.json`, um nome previsível, com `fs::write`, que segue symlink.
Depois o `ath-flow` lê o arquivo pelo caminho. Um processo local pode trocar o termo entre a escrita e a
leitura, por exemplo por `["atom",["l",null]]`. O handler sai certificado e os E0412/E0440 do checker
anterior são apagados. Também é possível apontar um symlink para sobrescrever outro arquivo. **Correção:**
passar o termo por stdin, ou criar o arquivo com `O_EXCL` num diretório próprio.

## Conferido sem achado

- **`decide()` (foco 4).** E0412 e E0440 só nascem em `tool_call`, com spans dentro do corpo do handler.
  O módulo é um arquivo só, os spans dos handlers não se sobrepõem, nomes repetidos de agente ou handler dão
  E0 antes da E3, e um veredito ausente vira `Unavailable`, que mantém os diagnósticos anteriores.
- **Desvio 9 e `Why.lean` (foco 5).**
  - `⟨2,0⟩ ⋓` só sobe rótulos e torna a regra mais estrita.
  - `NI.olean` (17:11:52) foi refeito depois do `Core.lean` (17:10:48), portanto o teorema foi conferido
    contra o `chk` novo.
  - t22 é recusado pelo binário.
  - Em `FlowMain`, `ok` é `chk`; `chkW` só localiza.
- **Tradução contra o ARX (foco 1):**
  - avaliação da esquerda para a direita: argumentos, construtores, `infer` e métodos de `s`;
  - `&&` e `||` com curto-circuito;
  - `return` em argumento, condição, campo e laço;
  - `refine` aninhado em expressão, cujo corpo é a continuação;
  - `keeping … as`, nomeado ou não, e `last_dropped` depois do `else`;
  - `quote`;
  - `commit`: a flag `committing` do ARX é consumida pela primeira chamada. Sem fuga, porque irrevogável em
    `atomic` é T0302 e a falha R0301 fora de `atomic` cai no canal de terminação;
  - `atomic`: compensações em ordem reversa, `ops` descartadas no sucesso e no `return`, sonda que engole
    `return`, ops dos tratadores no `atomic` externo, `reason` coberto por `x.fail`;
  - `fit` e `text`: o ARX ignora argumentos extras, mas o checker exige literal e aridade.
- **Fora de F (foco 3).**
  - Nome de primitiva para ferramenta já é E0002, porque é reservado.
  - `s.authorizes` fora de `requires` é erro do checker, e políticas são puras.
  - `compensable_in` percorre todas as subexpressões, inclusive tratadores e `atomic` aninhado na sonda.
  - Chaves só vêm de `mint`, que fica fora de F.

## Arquivos

Todos em `/tmp/revisao_e3/`:

- programas: `p01_dup_param.ath`, `p02_dup_param_d15.ath`, `l01_list_elem_secret.ath`,
  `l02_adt_field_label.ath`, `t04_trusted_param_endorsed_pc.ath`, `at01_trusted_conf_unattested.ath`,
  `r01_handler_ret_public.ath`;
- ferramentas: `h.py`, `h2.py` (executa um evento escolhido), `cmp.sh`;
- `athc` de eb5e1b3: `target/release/athc`, com `ath-flow` ao lado.

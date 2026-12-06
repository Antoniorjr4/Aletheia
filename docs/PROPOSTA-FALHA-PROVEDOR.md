# Proposta semântica: decisão da política, erro de validação e falha do provedor no `refine`

Ciclo 2, Decisão 1 (28/11/2026). **Proposta. Nada disto foi implementado.** O teorema, o `chk`, o
`ath-flow` e os runtimes continuam como no ramo publicado. O verificador conservador de 569e040
continua em vigor, agora com as correções do modelo da E4. Essas correções são de correspondência e
não tocam o tratamento do `refine` (`docs/CICLO-2.md`, §17). A tentativa E3b continua rejeitada.

**Atualização de 29/11 (2): a formulação corrigida da seção 5.2 também é falsa para o `chk`
publicado.** O alvo passou a ser "a falha só suprime", com a hipótese "sem `return` dentro de
`atomic`" (seção 6). A medição da seção 5.2 não cobria o caso decisivo.

**Atualização de 29/11: a prova da seção 3.1 foi tentada, e a propriedade proposta é falsa.** Há
um contraexemplo verificado em Lean: um termo certificado pelo `chk` publicado em que o próprio
evento de decisão difere. Não há verificador útil que a satisfaça. A seção 5 propõe a formulação
corrigida, "`err` só no evento", com medição. Nada no teorema nem no verificador mudou.

Revisada depois da revisão independente da E4 (`docs/CICLO-2.md`, seção 20). Na versão anterior,
cada tentativa era um evento auditado, o que admitia divergência que hoje é proibida (M6). A
versão anterior também afirmava que 65 das 95 recusas passariam a ser corretas em relação ao
teorema, o que é falso (M7). E a tabela da seção 1 omitia `contract_breach` e a reserva R0801.

## 1. O que existe hoje

| desfecho de uma tentativa | modelo (`Core.lean`) | ARX (journal) | Python (journal) | conta como decisão admitida no teorema? |
| --- | --- | --- | --- | --- |
| a política aceita | `verdict = some` → `Dec.acc v` | `endorse` | `endorse` | sim |
| a política recusa | `verdict = none` → nova tentativa; esgotou → `Dec.exh` | `policy_reject`, depois `refine_exhausted` | idem | sim (`exh`) |
| obrigação levantada violada (contrato `requires` de uma ferramenta) | dentro de `verdict` (indistinguível da política) | `obligation_reject`, depois `refine_exhausted` | idem | sim (`exh`) |
| saída fora do tipo declarado | `model = some none` → nova tentativa; esgotou → `Dec.exh` | `decode_reject`, depois `refine_exhausted` | idem | sim (`exh`) |
| falha do provedor ou do transporte (R0621) | `model = none` → `Dec.err`, e o `refine` **falha** | **nada no journal**: o erro sobe como R0621 | idem | **sim** (`EDiv` aceita qualquer `endorse`) |
| contrato do modelo violado (R0702–R0705: tokens, latência, modelo servido, entrada) | idem (`model = none`) | `contract_breach` com `attempt`, e o erro sobe | idem | sim, como acima |
| reserva do orçamento para a amostra recusada (R0801) | não modelado (hipótese do orçamento) | o erro sobe antes da chamada | idem | fora do teorema |

Dois problemas, os dois já apontados na revisão do E3b:

1. **No teorema, `Dec.err` é decisão admitida.** `EDiv` (`Flow/Lemmas.lean`) admite que os traços
   divirjam em qualquer evento `endorse`, inclusive `err`. Uma falha operacional abre a mesma exceção
   que uma decisão da política. O `chk` publicado é mais estrito do que o teorema exige: rotula a
   falha do `refine` como não confiável (`⟨2, ld.b⟩ ⋓ κ`). Por isso se espera que a exceção não seja usada na prática; isso não está demonstrado (seção 3.1).
   Mas a propriedade demonstrada não diz isso.
2. **`exh` mistura três causas:** recusa da política, obrigação violada e saída fora do tipo. O
   journal do ARX distingue as três; o modelo não.

## 2. A proposta

### 2.1 Três classes, formalmente separadas

| classe | o que é | quem decide | autoridade |
| --- | --- | --- | --- |
| **(a) decisão da política** | `P(v)` sobre um valor `v` do tipo declarado: aprova ou recusa. `keeping` faz parte da política (poda pela política nomeada) | a política declarada no programa, auditada | **é** a exceção de endosso robusto |
| **(c) erro de validação do resultado** | o texto do modelo não decodifica no tipo declarado (`decode_reject`), ou o valor decodificado viola uma obrigação levantada de um contrato `requires` (`obligation_reject`) | funções determinísticas do programa (o tipo e os contratos), aplicadas à saída do modelo | ver 2.3 |
| **(b) falha do modelo, do transporte ou do provedor** | nenhuma saída utilizável: erro HTTP, recusa do provedor, tempo esgotado, contrato do modelo violado (tokens, latência, modelo servido, entrada) | ninguém do programa: é um desfecho operacional | **nenhuma**: não integra a exceção |

### 2.2 O modelo

O oráculo do modelo passa a devolver a **saída crua**, e não um valor já decodificado. A decodificação
e a validação passam a ser funções fixas do programa:

```
Orc.model : String → List V → Nat → Option Raw        -- none: classe (b)
decode    : Ty → Raw → Option V                       -- none: classe (c), fora do tipo
oblig     : Site → V → Bool                           -- false: classe (c), obrigação violada
verdict   : Pol → V → Option (V × V)                  -- classe (a)
```

O evento do traço continua sendo **o desfecho final** do `refine`, como hoje (revisão da E4, M6):

```
Dec := acc v | exh | err        -- exh: só recusas (a) ou (c) nas n tentativas; segue para o `else`
```

O `refine` termina com `acc`, com `exh` ou com `err` (falha; **não** segue para o `else`, como hoje).
As tentativas ficam no journal (seção 3.4), mas **fora do observável**. Se cada tentativa fosse um
evento auditado, uma execução com `rej y, acc x` e outra com `acc x` passariam a divergir já no
primeiro evento, e tudo depois ficaria livre. Hoje as duas têm o mesmo `acc x` e o resto precisa
coincidir. Isso seria enfraquecer a propriedade.

### 2.3 A propriedade

`EDiv` passa a admitir divergência só num evento de **decisão auditada**, com os dois lados nela:

```
isAudited : SEv → Prop
  | .endorse (.acc _) | .endorse .exh => True      -- (a), e (c) na opção V1
  | .endorse .err                     => False     -- (b): nunca
  | _                                 => False

EDiv O t₁ t₂ := O = .int ∧ ∃ p e₁ e₂ s₁ s₂,
  t₁ = p ++ e₁ :: s₁ ∧ t₂ = p ++ e₂ :: s₂ ∧ isAudited e₁ ∧ isAudited e₂ ∧ e₁ ≠ e₂
```

Na opção V2, `exh` se divide em `exhP` (só recusas da política) e `exhV` (alguma recusa de
validação), e só `exhP` é auditado. O par (`exhP`, `exhV`) **não** é admitido. Assim, a divisão não
cria divergência admitida que hoje não existe.

Com isso, `acc` numa execução e `err` na outra **não** é divergência admitida. A partir da falha, a
propriedade exige o mesmo traço observável, ou uma das saídas do invariante que já existem hoje: a
execução não termina normalmente, ou tudo que é observado depois é calado.

**Opções para a classe (c), a decidir:**

- **V1, recomendada: a validação integra a decisão auditada.** O tipo declarado e os contratos estão
  no texto do programa e são aplicados de forma determinística à mesma saída do modelo. Um adversário
  que controla a saída do modelo consegue `inv`, mas consegue também `rej`, com uma saída que a
  política recusa. Os dois levam ao mesmo lugar, o `else`. Com V1, `inv` não abre caminho que a
  política já não abrisse.
- **V2: a validação não integra a decisão.** O `else` passa a ser alcançável por um evento não
  auditado. Para manter a propriedade, o `chk` teria de rotular o `else` e a continuação de todo
  `refine` com `else` como não confiáveis, e não só o que está dentro do `else`. Isso recusa,
  por exemplo, `examples/remediate.ath`.

## 3. Efeitos

### 3.1 Sobre a propriedade demonstrada

- **Fica estritamente mais forte.** Os eventos são os mesmos de hoje, e a nova `EDiv` admite um
  subconjunto dos pares que a atual admite: todos menos os que envolvem `err`. Em V2, também saem os
  pares com `exhV`. Isso só vale com as tentativas fora do observável (seção 2.2).
- **Refutado em 29/11 (seção 5):** não há `chk` útil que satisfaça a propriedade desta seção.
- **O `chk` publicado não muda.** A expectativa era que ele satisfizesse a nova propriedade, porque já
  rotula a falha do `refine` como não confiável. Isso é **expectativa, não prova**. A obrigação está
  em `ni_refine`, no caso em que uma execução tem `err` e a outra não:
  - capturada por `atomic`, a falha leva o rótulo `⟨2,·⟩` ao tratador e às compensações, e o `chk`
    exige que o que se observa ali seja calado;
  - não capturada, a execução não termina normalmente e sai do enunciado.

  O ponto de risco é o mesmo da revisão do E3b. Hoje a mensagem da falha pode diferir entre as duas
  execuções só porque `EDiv` absorve a divergência. Sem isso, pode ser preciso relacionar as
  mensagens em `RelR`, que é a forma do invariante. Estimativa: o refazer da prova de `ni_refine` e
  `Agree`, mais o enunciado de `flow_integrity`, com revisão independente. Se a prova não fechar
  sem mudar o `chk`, o resultado volta ao Antonio antes de qualquer mudança no verificador.
- **Confidencialidade:** sem efeito. `flow_confidentiality` não tem exceção de endosso.
- **Hipóteses:** "saída do modelo e falha do provedor não confiáveis" (§4 de `CICLO-2.md`) deixa de
  ser só escolha de desenho do `chk` e passa a ser exigida pelo enunciado, para a falha. "Provedor
  sem estado" continua necessária para a classe (a): uma resposta que depende de chamadas anteriores
  quebra a função `Orc.model`.

### 3.2 Sobre c09 (efeitos no `else` do `refine`)

- **c09 é sobre a classe (a):** a política recusa e o `else` executa um efeito. Com V1, a proposta não
  muda c09. O `else` continua alcançável só por decisão auditada (recusa da política ou validação), e
  o teorema continua admitindo a divergência nesse ponto. A questão de desenho de c09 continua aberta
  e continua sendo do Antonio.
- **A proposta tira de c09 a parte que não é de política.** Hoje, a divergência em `err` é admitida
  pelo mesmo `EDiv` que sustenta c09. Com a proposta, uma falha do provedor nunca leva ao `else` (no
  modelo e nos runtimes já não leva) e nunca é decisão admitida. Uma eventual decisão futura a favor
  de c09 não carrega consigo a falha operacional.
- **Com V2,** c09 seria resolvido pelo lado conservador: o `else` não rebaixa o contexto de dados.
  O custo é recusar `examples/remediate.ath` e todo programa com efeito `⊒ Endorsed` depois de um
  `refine` com `else`.

### 3.3 Sobre a precisão

- **Números de recusa: nenhuma mudança.** O `chk` não muda. As recusas dos gerados continuam 55, 9 e
  31, e o corpus continua igual.
- **A classificação das 95 recusas dos gerados não muda** (revisão da E4, M7).
  - Os gerados não têm entrada protegida. Com o oráculo fixo nas duas execuções, a propriedade
    proposta também vale por determinismo, e as 95 continuam **falsos positivos em relação ao
    teorema**.
  - As **65 com testemunha na leitura estrita** do O2 continuam recusas corretas só em relação a um
    modelo adversário, que varia entre as execuções. A proposta não torna o modelo uma entrada
    adversária.
  - As 28 sem testemunha e as 2 sem pares normais também continuam como estão.
- **Na validação adversarial, muda.** Lá há entrada protegida (`web`, `sec`). A classe 2 das recusas
  sem testemunha é "a falha do provedor depende do rascunho com `web`; o `err` vem antes no traço, e o
  teorema admite tudo depois". Com a nova `EDiv`, o par (`err`, `acc`) não é admitido, e essas recusas
  deixam de ser falso positivo por argumento. Passam a ser recusas exigidas pela propriedade, ainda
  sem testemunha.
- **O O2 fica menos circular.** A leitura do teorema deixa de contar a falha do provedor como
  decisão admitida, que era o problema apontado em M2 na revisão do E3b. Mas o O2 varia o modelo
  entre as execuções, e o teorema, não: as duas leituras continuam diferentes.
- **O caminho do E3b fica fechado por definição:** tratar a falha como decisão nunca é admitido. A
  precisão perdida nessa classe só volta com um programa que não deixe a falha do provedor decidir
  efeito observado. Exemplos: um tratador de falha sem efeito `⊒ Endorsed`, ou o `refine` fora do
  `atomic`.

### 3.4 Sobre o journal (ARX e Python)

| evento | hoje | proposta | é decisão? |
| --- | --- | --- | --- |
| a política aceita | `endorse` | `endorse` | sim (a) |
| a política recusa | `policy_reject` | `policy_reject` | sim (a) |
| obrigação violada | `obligation_reject` | `obligation_reject` | V1: sim (c); V2: não |
| fora do tipo | `decode_reject` | `decode_reject` | V1: sim (c); V2: não |
| esgotou | `refine_exhausted` | `refine_exhausted` (só com `rej`/`inv`) | desfecho do `refine` |
| falha do provedor ou do modelo | nada para R0621; `contract_breach` para R0702–R0705 (o erro sobe) | **`provider_error {policy, attempt, code}`**, depois **`refine_failed {policy, code}`** | **não** |

Regras:

- `provider_error` e `refine_failed` nunca contam como decisão. Nenhum leitor do journal pode tratá-los
  como `endorse` ou `policy_reject`.
- A vista do núcleo λ_Ath (`core_view`) os exclui, como já exclui `decode_reject`. Em particular,
  `refine_failed` não vira `endorse {accepted: false}`, como `refine_exhausted` vira hoje.
- Registrar uma falha não a transforma em autorização.
- O journal muda só em execuções com falha do provedor dentro de `refine`. Isso altera o hash dessas
  execuções. Antes de implementar, é preciso conferir se algum resultado fixado do Ciclo 1 tem uma
  execução assim, para preservar a régua do Ciclo 1.

## 4. O que fica para decisão

1. Adotar a separação (a)/(b)/(c) no modelo e o `EDiv` restrito, e refazer a prova com o `chk` atual.
2. V1 ou V2 para a classe (c).
3. Os eventos `provider_error`/`refine_failed` no journal do ARX e do Python, depois da conferência da
   régua do Ciclo 1.

Nada disso começa sem autorização.

## 5. Tentativa de prova (29/11) e formulação corrigida

### 5.1 A propriedade da seção 2.3 é falsa

`lean/Aletheia/Flow/Decisao1.lean` (compilado com a biblioteca; axiomas auditados em
`Aletheia/Axioms.lean`) verifica um contraexemplo:

```
atomic recover true {
  let d = infer m { w }                 -- w não confiável
  let x = refine d by P retry 1 else { "e" }
  "ok"
} on failure(e) { "f" } on compensation_failed(cf) { "cf" }
```

- `certificado`: o `chk` publicado aceita (`decide`).
- O provedor falha no prompt com `w = "a"` e responde nos outros; a política aceita tudo.
- As duas execuções terminam normalmente:
  - com `w = "a"`, a falha é capturada pelo `atomic` e o tratador devolve `"f"`;
  - com `w = "b"`, a política aceita `"v"`.
- Os traços observáveis são `[endorse err]` e `[endorse (acc "v")]`. Diferem **só** no evento de
  decisão, e não há nada observável depois dele.
- `proposta_falsa`: a conclusão da seção 2.3 (traços iguais, ou divergência entre decisões
  auditadas) **não vale** neste par. O teorema publicado continua valendo nele.

O motivo é estrutural. O evento de decisão é observável para a integridade, e o `chk` exige
contexto confiável num `refine`. Com rascunho não confiável dentro de `atomic`, o provedor pode
falhar numa execução e não na outra, e o próprio evento difere. Para satisfazer a proposta, o
verificador teria de recusar todo `refine` com rascunho não confiável que possa ser capturado. Isso
elimina o uso para o qual o endosso robusto existe.

### 5.2 Formulação corrigida: `err` só no evento

O que "registrar uma falha não a transforma em autorização" exige não é que o evento seja igual. A
exigência é que **nada observável depois dele dependa da falha**. A relação proposta, sobre os
traços projetados:

```
Rel t₁ t₂ :=
  | nil      : Rel [] []
  | igual    : Rel s₁ s₂ → Rel (e :: s₁) (e :: s₂)
  | auditado : e₁ ≠ e₂, os dois em {acc, exh} → Rel (e₁ :: s₁) (e₂ :: s₂)   -- o resto, livre
  | falha    : e₁ ≠ e₂, os dois decisões, um deles err, Rel s₁ s₂
               → Rel (e₁ :: s₁) (e₂ :: s₂)                                  -- o resto, relacionado
```

`flow_integrity'` seria: `Rel (projT …₁) (projT …₂)`, nas mesmas hipóteses.

- **É mais forte que o teorema publicado.** Toda `Rel` é igualdade ou `EDiv`. A recíproca falha: com
  `err`, `EDiv` deixa o resto livre, e `Rel` não.
- **É mais fraca que a seção 2.3**, e por isso não cai no contraexemplo.
- **Medição** (`crates/athc/tests/ciclo2_adversarial.rs`, leitura `agree_int_err_no_evento`, com
  `ATH_ADV_N=1000`; resultado em `bench/fluxo/decisao1/adversarial_1000.json`):
  - 1.504 programas, 439 certificados;
  - **nenhum certificado viola a leitura corrigida**, contra 24 a 48 execuções adversariais por
    programa;
  - 3 não certificados a violam (sem violar a leitura do teorema publicado);
  - os demais números são iguais à medição publicada.

  Isso é evidência, não prova.
- **Custo da prova.** O invariante de `ni` usa igualdade de traços (`Lock.tr`) e `EDiv` como
  disjunção. Seria preciso trocar a igualdade por `Rel` e mostrar que `Rel` é congruente com a
  concatenação. O ponto delicado é `atomic`: o lado que falhou percorre tratador e compensações, e o
  outro, o resto do corpo. A relação vem dos rótulos de falha `⟨2,·⟩`, que o `chk` já impõe; só
  com eles o sufixo de cada lado fica calado. É uma reescrita de boa parte de `NI.lean`, sem mudança
  prevista no `chk`. Se a prova exigir mudança no `chk`, volta ao Antonio antes.
- **V1/V2:** sem mudança. Com V1, a validação entra em `auditado`; com V2, iria para `falha`.
- **Journal:** `refine_failed` marca o evento `err`, que continua no traço como evento de falha
  e não de autorização. Nenhum resultado fixado do repositório tem R0621 (busca em todos os
  `.json`/`.jsonl` versionados). Os eventos podem entrar sem mudar a régua do Ciclo 1. Não foram
  implementados.

**A decidir:** adotar a formulação corrigida e fazer a reescrita da prova.

## 6. Segundo e terceiro contraexemplos; o alvo "a falha só suprime" (29/11)

### 6.1 "`err` só no evento" é falsa

`corrigida_falsa`, em `lean/Aletheia/Flow/Decisao1.lean`:

```
atomic { let x = refine (infer m { w }) by P else { "e" }; pay2(c, x); "ok" } …
```

- É certificado.
- Os traços são `[err]` contra `[acc v, pay2 v]`: o lado que aceitou executa o efeito, e o que
  falhou não.
- A falha **suprime** o efeito; não o causa.

A medição da seção 5.2 não via isso. A família `a` do gerador sempre tinha uma operação
compensável antes do `refine`, e aí a falha decide compensação e o `chk` recusa. Com a família `s`
(sem compensável antes do `refine`, com efeitos depois dele), `ATH_ADV_N=1000`, 1.754 programas
(`bench/fluxo/decisao1/adversarial_1000.json`):

| leitura | certificados que a violam |
| --- | --- |
| teorema publicado (`EDiv`) | 0 de 664 |
| "`err` só no evento" (5.2) | **116** de 664 |
| "a falha só suprime" (6.2) | **0** de 664 |

Na leitura de supressão, 3 não certificados a violam.

### 6.2 O alvo: a falha só suprime

`Sup` (`lean/Aletheia/Flow/Lemmas.lean`):

- numa divergência em que um lado tem `err` e o outro uma decisão `d`, o lado que falhou **não faz
  nada observável que o outro não faça**;
- o outro pode ter um bloco a mais (o resto do trecho que a falha interrompeu);
- depois, os dois seguem relacionados.

Entre `acc` e `exh`, a divergência continua livre, como no teorema publicado. `Sup` implica o
teorema publicado (`Sup.eq_or_ediv`) e, para a confidencialidade, a igualdade
(`Sup.eq_of_noEnd`).

### 6.3 Em F, a falha pode até causar efeito: a hipótese "sem `return` dentro de `atomic`"

`term₃`, em `Decisao1.lean`:

- `return` no corpo do `atomic`, depois do `refine`;
- o lado que aceitou sai por `return`;
- o lado que falhou continua depois do `atomic` e executa `pay2`: traços `[err, pay2 k]` contra
  `[acc v]`.

A superfície já proíbe isso (E0602), e a tradução nunca produz esse termo. Mas o teorema vale para
todo termo de F. A propriedade de supressão é enunciada com a hipótese "nenhum `ret` no corpo de
um `atomic`", conferível no termo.

### 6.4 Estado (29/11): provada

- `Aletheia.Flow.S.flow_integrity_sup` prova `Sup` para todo termo certificado pelo `chk`
  publicado, sem `return` no corpo de um `atomic` (`atomicNoRet`), sob as demais hipóteses do
  teorema publicado. Não tem `sorry`, e os axiomas são os mesmos.
- O limite está em `docs/CICLO-2.md`, seção 23: sem decisão depois do `err`, a cauda do lado que
  falhou é sufixo literal da do outro (`Sup.err_suffix`); com decisões depois, o pareamento é
  existencial.
- A hipótese é necessária (`Decisao1.necessaria`), e as hipóteses são satisfazíveis juntas
  (`Decisao1.term₂_pelo_teorema`).
- Nada no teorema publicado nem no `chk` mudou. A falha do provedor **não** é tratada como
  decisão auditada de endosso: o publicado continua deixando o traço livre depois dela; o teorema
  novo a restringe.

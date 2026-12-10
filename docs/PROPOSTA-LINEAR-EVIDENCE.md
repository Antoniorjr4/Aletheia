# Proposta arquitetural: LINEAR-EVIDENCE

10/12/2026. **Proposta. Nada disto foi implementado.** O checker, o `chk`, o `ath-flow`, os
teoremas e os runtimes continuam como no ramo publicado. Esta nota registra o problema, a
distinção que a proposta exige e as obrigações de uma implementação futura.

## 1. A lacuna concreta

No Contraprova (`ath/curate.ath`, PR #1 do Contraprova, main `6b74758`), a publicação depende de
uma auditoria de identificabilidade:

```
tool audit_verdict(c: Cap[Audit], branch: Int[0..1]) -> Int[-1..128] ! { Audit } …
tool publish(c: Cap[Catalog], branch: Int[0..1], k: own IdemKey) -> Unit
  ! { Catalog } irrevocable provider queryable latency 1.0
  requires s.member("identified", branch)
```

O que garante que a série só sai auditada é um **monitor em execução**: o ARX avalia o `requires`
antes da chamada e recusa com R0630. Três consequências:

1. **Nada é estático.** O resultado de `audit_verdict` é um `Int`. Um programa que esquece o
   `if found > 0` e chama `publish` passa no `athc check`. Só o monitor o detém, e só se o host
   preencheu o inventário.
2. **A evidência não está vinculada ao objeto.** O inventário `identified` guarda o número do ramo
   (`"0"` ou `"1"`), não o lote. Um "identificado" de um lote serve para outro lote com o mesmo
   ramo, se o inventário não for refeito.
3. **A evidência não está vinculada ao contexto nem ao domínio.** O inventário não diz qual
   execução o produziu, nem qual verificador, versão, receitas ou hipóteses (Z3, conjunto de
   receitas alternativas) sustentam o "identificado". Ele pode ser lido quantas vezes se quiser.

## 2. Autoridade operacional × evidência de propriedade

A linguagem já tem **autoridade operacional**: `Cap[Catalog]` diz que o agente *pode* executar o
efeito. A proposta acrescenta uma segunda coisa, de natureza diferente.

| | autoridade (`Cap[E]`, existe) | evidência (`Ev[…]`, proposta) |
| --- | --- | --- |
| responde a | "este agente pode fazer E?" | "a propriedade P vale para este objeto?" |
| quem emite | quem configura o agente (manifesto, concessão) | só um verificador declarado, ao concluir |
| sobre o quê | um efeito, uma classe de operações | um objeto concreto (por hash), num contexto |
| uso | reutilizável enquanto estiver em escopo | **linear**: consumida exatamente uma vez |
| validade | a do escopo e da política | a do objeto, do contexto e do domínio em que foi verificada |
| falta dela | E0xxx (efeito sem capacidade) | o efeito dependente não tipa |

As duas são exigidas juntas e uma não substitui a outra. Ter `Cap[Catalog]` não prova que o lote
foi auditado. Ter a evidência de auditoria não dá permissão de publicar.

## 3. Esboço

Uma testemunha `Ev[P](o, κ, d)`:

* **P**, a propriedade (por exemplo `Identified`);
* **o**, o objeto: o hash Codex (BLAKE3) do valor verificado, não um rótulo como o número do ramo;
* **κ**, o contexto: agente, evento e execução (o identificador do WAL);
* **d**, o domínio da verificação: identidade e versão do verificador, e as hipóteses dele
  (por exemplo, solucionador e conjunto de receitas).

Regras pretendidas:

1. **Não forjável.** Não há construtor na superfície. A única fonte é a saída de uma ferramenta
   declarada como verificador, e o runtime cunha a testemunha a partir da resposta. Valor vindo
   de modelo, de dado não confiável ou de desserialização não vira `Ev`.
2. **Linear.** Reaproveita a multiplicidade da E1 (a mesma de `IdemKey` e `Pending`): consumida
   exatamente uma vez, sem cópia, sem descarte silencioso.
3. **Consumida pelo efeito.** O efeito dependente pede a testemunha no tipo, por exemplo
   `publish(c: Cap[Catalog], b: Batch, e: own Ev[Identified](b), k: own IdemKey)`. O checker
   confere que o objeto de `e` é o argumento `b`. O `requires` passa a ser descarregado
   estaticamente; o monitor pode continuar como segunda barreira.
4. **Verificador com recusa tipada.** `audit(…) -> | Ok(own Ev[Identified](b)) | Alt { idx: Int } | Inconclusive`.
   Só o ramo `Ok` carrega a testemunha. O programa que não examina o resultado não tem o que
   passar a `publish`.
5. **Sagas e `TimeoutUnknown`.** A testemunha é consumida quando o efeito é aplicado. Se a
   chamada falha antes de aplicar, ela volta, como a chave. Se o desfecho é desconhecido, ela
   acompanha a obrigação `Pending` e é transferida com ela.

## 4. O que a proposta não faz

* Não prova a propriedade P. A testemunha diz que um verificador declarado concluiu P sob as
  hipóteses de `d`. A confiança no verificador continua sendo uma hipótese explícita.
* Não substitui capacidades, políticas nem o fluxo de informação.
* Não trata revogação depois da emissão (por exemplo, receita nova descoberta depois). Isso fica
  em aberto.

## 5. Nota científica e arquitetural: σ~p

Autorizada apenas como investigação, sem implementação. A mesma forma serviria a afirmações
probabilísticas: `Ev[P ~ p](o, κ, d)`, em que `p` vem do verificador ou de um certificado (por
exemplo, um limite de Clopper-Pearson sobre amostras independentes do domínio `d`) e nunca do
próprio modelo. Questões abertas: composição de duas testemunhas com `p₁` e `p₂` (independência
não é dada); se a linearidade faz sentido para uma propriedade estatística, que pode ser
reutilizada para objetos da mesma distribuição; e como `d` registra a distribuição de referência.

## 6. Obrigações para uma implementação futura

1. Tipo `Ev` e regra de cunhagem no checker, com negativos: forjar, copiar, descartar, passar a
   testemunha de outro objeto, de outro evento e de outro domínio.
2. Descarga estática do `requires` quando a testemunha está na assinatura, e medição no
   Contraprova (o mesmo diferencial de 128 lotes, com decisões iguais).
3. No modelo Lean, a testemunha como recurso linear no estado de capacidades. Exige mexer no
   núcleo provado (`chk`, teoremas), o que precisa de autorização própria.
4. Runtime: cunhagem pelo ARX a partir da resposta do verificador, registro no WAL com `o`, `κ`
   e `d`, e retomada sem reemissão.

Orçamento externo para qualquer etapa desta proposta: US$ 0,00.

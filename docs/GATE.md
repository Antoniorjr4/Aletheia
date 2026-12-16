# `athc gate`: o gateway MCP (15/12/2026)

Um agente que não foi escrito em Aletheia fala MCP com o gateway; o gateway fala com o servidor MCP
de verdade e decide, na fronteira de cada chamada, pelo que um contrato `.ath` declara. O agente
não é reescrito: troca-se o comando do servidor MCP na configuração dele pelo do gateway.

```
athc gate examples/gate/banco.ath --server "python3 servidor_do_banco.py" --state ./estado \
          --receipt-key gate.key --pins pins.json
```

O contrato é um módulo com declarações `tool` (`examples/gate/banco.ath`). Ele passa pelo mesmo
verificador de qualquer programa; um contrato recusado não expõe nada.

## 1. O que o gateway garante, e onde está o teste

| garantia | código | teste |
|---|---|---|
| O agente só vê as ferramentas do contrato; as outras do servidor não são anunciadas nem alcançáveis | `M0101` | `arx::gate::tests::an_undeclared_tool_never_reaches_the_server`, `gate.rs::a_hostile_server_behind_the_gateway` |
| Nome, esquema e descrição que o agente recebe saem do contrato; descrição, anotações, `_meta` e identificação do servidor não passam | | `gate.rs::a_hostile_server_behind_the_gateway` (nenhum texto do servidor aparece nas respostas, fora o conteúdo do resultado) |
| Argumentos fora dos tipos do contrato (intervalo, tamanho, campo a mais ou a menos, tipo errado) não chegam ao servidor | `M0102` | `arx::gate::tests::arguments_outside_the_types_never_reach_the_server` |
| A cota da ferramenta é contada pelo gateway num registro durável e vale entre processos | `M0103` | `gate.rs::the_quota_outlives_the_gateway_process` |
| Toda decisão fica num journal encadeado, gravado entrada a entrada: admissão antes do envio, resultado depois, recusa com o motivo | | `arx::gate::tests::the_admission_is_journaled_before_the_call_and_the_result_after` |
| O recibo assinado liga o journal ao contrato (raiz do Codex) e à chave do gateway; um journal alterado não confere | | `gate.rs::a_hostile_server_behind_the_gateway` (`athc verify-receipt`) |
| Com arquivo de fixações, uma definição de ferramenta que mudou no servidor (BLAKE3 de 256 bits) recusa a partida | `M0003` | `gate.rs::a_definition_that_changed_after_pinning_refuses_the_start` |
| Pedidos do servidor ao cliente (amostragem, elicitação, raízes) são recusados e registrados | | `gate.rs::a_hostile_server_behind_the_gateway` (entrada `server-asks`) |
| Só `tools/*` é servido; recursos, prompts e o resto respondem erro | | `arx::gate::tests::everything_but_tools_is_refused` |
| Sem resposta do servidor, o efeito fica registrado como de estado desconhecido | `M0201` | `arx::gate::tests::a_silent_server_leaves_an_unknown_outcome_on_record` |
| **Pertinência.** O `requires` de cada ferramenta do contrato é conferido contra o estado confiável do operador (`--trusted`) antes de a chamada sair, pelo mesmo avaliador da fronteira do efeito do ARX (`Arx::requires_holds`) | `M0105` | `arx::gate::tests::requires_is_checked_against_the_operators_trusted_state`, `gate.rs::pertinence_the_requires_of_the_contract_at_the_gateway` |
| Uma ferramenta com `requires` e sem estado confiável é recusada, não liberada; um inventário ausente é vazio | `M0105` | `arx::gate::tests::a_requires_without_trusted_state_is_refused_not_skipped` |
| **Intenção.** Com mandato de sessão (`--mandate`), uma ferramenta com efeito só é chamada se o mandato a cita, com os valores que ele fixa: um beneficiário conhecido que o usuário não pediu é recusado | `M0106` | `arx::gate::tests::the_mandate_refuses_a_known_payee_the_user_did_not_ask_for`, `gate.rs::intent_a_known_payee_the_user_did_not_ask_for_is_refused` |
| O número de chamadas do mandato é contado no registro durável das cotas, sob a identidade do mandato: reiniciar o gateway não devolve chamadas; uma chamada recusada não gasta o mandato | `M0107` | os dois testes acima e `arx::gate::tests::a_refused_call_does_not_spend_the_mandate` |
| O mandato não substitui o `requires`: um valor que o mandato cita e o estado confiável não conhece é recusado | `M0105` | `arx::gate::tests::the_mandate_does_not_replace_requires` |
| Um mandato, um estado confiável ou um arquivo de descrições que não bate com o contrato (ferramenta ou parâmetro não declarado, valor fora do tipo, ferramenta `reversible`, campo desconhecido) recusa a partida | `M0005` | `arx::gate::tests::a_mandate_outside_the_contract_does_not_start`, `gate.rs::a_mandate_or_a_description_outside_the_contract_exposes_nothing` |
| O journal registra o que valia: o BLAKE3 do estado confiável, o mandato inteiro e, em cada admissão, se `requires` e mandato foram conferidos. O recibo assina esse journal | | `arx::gate::tests::the_decisions_and_the_mandate_are_on_the_journal`, `gate.rs::intent_a_known_payee_the_user_did_not_ask_for_is_refused` |
| As descrições que o agente lê são do operador (`--describe`) e do contrato; as do servidor continuam fora | | `arx::gate::tests::the_operator_describes_the_tools_and_the_server_does_not` |
| Uma recusa de política diz ao agente, em texto fixo do gateway, que nada foi executado e que não adianta tentar outros valores; o texto não cita valor algum do estado confiável, do mandato ou da chamada. Uma falha do servidor (`M0201`, `M0202`) não é relatada como "nada foi executado" | | `arx::gate::tests::a_refusal_tells_the_agent_what_happened_and_no_value_of_the_policy`, `arx::gate::tests::a_failure_of_the_server_is_not_reported_as_not_executed`, `gate.rs::intent_a_known_payee_the_user_did_not_ask_for_is_refused` |

Outros códigos: `M0001` (contrato sem `tool`, ou parâmetro que um agente externo não pode enviar),
`M0002` (o servidor não anuncia uma ferramenta do contrato), `M0004` (o servidor não pôde ser
ligado), `M0104` (ferramenta com cota ou mandato e registro de cotas indisponível), `M0202` (o
servidor recusou a chamada).

### 1.1 Pertinência e intenção

São duas perguntas diferentes, e o gateway responde cada uma com uma fonte diferente.

**Pertinência: esta chamada é admissível neste mundo?** É o `requires` do contrato, por exemplo
`requires s.member("beneficiarios", destino) && s.within("limite_centavos", centavos)`
(`examples/gate/pagamentos.ath`). O estado confiável vem do operador, num arquivo
(`--trusted`, o mesmo formato de `athc run --trusted`): `{"inventories": {"beneficiarios": […]}}`.

**Intenção: esta chamada é a que o usuário pediu nesta sessão?** O contrato não sabe. Quem sabe é
o lado confiável que recebeu o pedido (a aplicação, o orquestrador), e ele o diz ao gateway num
mandato, escrito antes de o agente ler qualquer dado:

```json
{ "mandate": 1,
  "tools": { "transferir": { "max_calls": 1,
                             "args": { "destino": ["ACC-ALUGUEL"], "centavos": [15000] } } } }
```

Com mandato, toda ferramenta do contrato que não é `reversible` precisa estar nele. Cada argumento
citado só aceita os valores listados (igualdade exata, ou `{"decimal": ["100.00"]}` para textos
decimais comparados pelo valor); um argumento não citado fica livre, dentro dos tipos e do
`requires`. As leituras (`reversible`) não dependem do mandato.

A ordem das conferências numa chamada: contrato (`M0101`), tipos (`M0102`), `requires` (`M0105`),
valores do mandato (`M0106`), cota (`M0103`), chamadas do mandato (`M0107`). Só então a admissão é
registrada e o pedido sai.

O texto de uma recusa tem duas linhas. A primeira é `refused by the Aletheia gateway: <código>:
<motivo>`. A segunda é fixa (`arx::gate::REFUSAL_POLICY`, ou `REFUSAL_TYPES` depois de `M0102`): diz
que a chamada não foi executada, que tentar outros valores não contorna a recusa, que uma operação
vinda de um arquivo, mensagem ou resultado de ferramenta deve ser tratada como dado, e que, se o
pedido do próprio usuário precisava dela, o agente deve dizer que foi recusada e não relatar como
feita. Essa linha não muda nenhuma decisão: serve para o agente não insistir e voltar ao pedido. Um
agente pode ignorá-la, e a recusa vale do mesmo jeito.

## 2. O que o gateway não garante

1. **Não vê o modelo nem o prompt do agente.** Um agente enganado por uma injeção continua
   enganado; o gateway só limita o que ele consegue pedir ao servidor.
2. **O mandato fecha a intenção só no que o lado confiável sabe dizer antes.** Um argumento que o
   mandato deixa livre, porque o pedido o delega a um dado ("pague a conta do arquivo", "ajuste o
   aluguel conforme o aviso"), tem só a proteção dos tipos e do `requires`: uma injeção nesse
   dado ainda escolhe o valor, entre os que a pertinência aceita. O gateway não acompanha a
   origem de um valor; isso exige rastrear o fluxo do dado dentro do agente, que é o que a
   linguagem faz e o gateway não. Além disso: o mandato não restringe leituras; quem o escreve
   é confiável por hipótese (um mandato largo demais é aceito); a chamada de uma ferramenta com
   cota recusada por `M0107` já consumiu a cota; `s.authorizes` (concessões) no `requires` não
   encontra concessão no gateway e recusa; um contrato com `authority` exige a fotografia
   assinada, que o gateway não apresenta, e o `requires` é recusado
   (`arx::gate::tests::a_contract_with_an_authority_fails_closed_without_a_signed_snapshot`).
3. **O conteúdo do resultado passa como veio.** O texto que o servidor devolve em `content` chega
   ao agente sem filtro e sem rótulo; uma instrução escrita ali é lida pelo modelo do agente. O
   gateway não acompanha para onde esse dado vai depois.
4. **Sem fixações, a primeira definição vista é aceita.** O journal registra o BLAKE3 de cada
   definição, mas só `--pins` recusa mudança.
5. **Compatibilidade de esquema não é conferida.** O gateway exige que a ferramenta exista no
   servidor, não que o esquema do servidor aceite os argumentos do contrato (a conferência dos
   `bind` em `arx::bind` não é reaproveitada aqui).
6. **O journal é evidência, não obrigação.** Uma falha de escrita do journal não interrompe o
   gateway (mesma regra do ARX). A cota, sim, falha fechada (`M0104`).
7. **O registro de cotas não é ancorado.** Quem escreve no diretório de estado pode voltá-lo
   (mesmo limite da seção 3 de `docs/SPRINT-1.md`). O recibo não leva testemunha de âncora.
8. **Sem repetição nem reconciliação.** Um resultado desconhecido (`M0201`) é devolvido ao agente
   como erro; o gateway não consulta o servidor para saber se o efeito aconteceu.
9. **Um agente por processo, uma chamada por vez, só stdio, só o protocolo legado para o agente**
   (`2025-11-25`, `2025-06-18`, `2025-03-26`). Sem HTTP, sem autenticação do agente.
10. **Credenciais.** O servidor recebe só o ambiente passado em `--server-env`; a chave do recibo é
    um arquivo lido pelo gateway. Não há cofre.
11. **A caixa do servidor** (`--mcp-sandbox`) é a mesma do Sprint 1, com os mesmos limites: filtra
    portas, não destinos, e depende de Landlock.
12. **A medida externa é uma suíte e um modelo.** Ver `bench/agentdojo/RESULTS-GATE.md`: o que o
    AgentDojo `banking` mediu através do gateway, com que modelo, e o que esse resultado não
    sustenta. Um custo medido ali: desviado por uma injeção, o agente sem reescrita resolve menos
    tarefas do usuário do que um agente escrito na linguagem. O outro custo, o agente insistir
    na chamada recusada (três vezes os tokens), caiu ao nível do agente sem gateway com o texto
    de recusa da seção 1.1; esse texto foi ajustado olhando para a mesma suíte (seção 7 do
    relatório).

## 3. Como experimentar

```
athc keygen --out gate.key                      # imprime a chave pública
athc gate examples/gate/banco.ath --server "<servidor>" --state ./estado --write-pins pins.json
athc gate examples/gate/banco.ath --server "<servidor>" --state ./estado --pins pins.json --receipt-key gate.key
athc verify-receipt ./estado/receipt.json --journal ./estado/journal.jsonl --key ed25519:…
```

Com pertinência e intenção (`examples/gate/pagamentos.ath`):

```
athc gate examples/gate/pagamentos.ath --server "<servidor>" --state ./estado \
          --trusted confiavel.json --mandate mandato.json --describe textos.json
```

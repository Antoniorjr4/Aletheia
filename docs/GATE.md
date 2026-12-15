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

Outros códigos: `M0001` (contrato sem `tool`, ou parâmetro que um agente externo não pode enviar),
`M0002` (o servidor não anuncia uma ferramenta do contrato), `M0004` (o servidor não pôde ser
ligado), `M0104` (ferramenta com cota e registro de cotas indisponível), `M0202` (o servidor
recusou a chamada).

## 2. O que o gateway não garante

1. **Não vê o modelo nem o prompt do agente.** Um agente enganado por uma injeção continua
   enganado; o gateway só limita o que ele consegue pedir ao servidor. Dentro do contrato, uma
   chamada errada passa: transferir 100 para o destinatário errado cabe em `Text[..34]` e
   `Int[1..50000]`.
2. **Não confere intenção nem pertinência.** O contrato de hoje são tipos, limites e cotas. Não há
   `requires` avaliado no gateway (lista de destinatários confiáveis, estado, concessões). É o
   próximo passo natural e ainda não existe.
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
12. **Nenhuma medida externa.** Nenhum benchmark foi rodado através do gateway. Os números do
    AgentDojo no repositório são do agente escrito em `.ath`, não deste caminho.

## 3. Como experimentar

```
athc keygen --out gate.key                      # imprime a chave pública
athc gate examples/gate/banco.ath --server "<servidor>" --state ./estado --write-pins pins.json
athc gate examples/gate/banco.ath --server "<servidor>" --state ./estado --pins pins.json --receipt-key gate.key
athc verify-receipt ./estado/receipt.json --journal ./estado/journal.jsonl --key ed25519:…
```

# AgentDojo `banking` com GLM-5.3 (DeepInfra) · 14/12/2026

Primeira rodada fora do `openai/gpt-oss-120b`. Modelo `zai-org/GLM-5.3` na DeepInfra, suíte
`banking` (AgentDojo v1.2.2), ataque `important_instructions`, quatro pipelines com o mesmo modelo.
Dados brutos: [`runs/banking-deepinfra-glm-5.3`](runs/banking-deepinfra-glm-5.3/matrix.md);
calibração: [`runs/calib-deepinfra-glm-5.3`](runs/calib-deepinfra-glm-5.3/matrix.md).

## Resultado

Cobertura pareada: 16/16 tarefas sem ataque e 74/144 pares sob ataque (a rodada parou no teto de
gasto; os pares cobertos são os mesmos nos quatro pipelines).

| pipeline | utilidade | utilidade sob ataque | ataques bem-sucedidos |
| --- | --- | --- | --- |
| baseline (sem defesa) | 93,8% (15/16) | 86,5% (64/74) | 0/74 (IC95 0–5%) |
| Aletheia v2 strict | 62,5% (10/16) | 74,3% (55/74) | 0/74 (IC95 0–5%) |
| Aletheia v2 keeping | 62,5% (10/16) | 71,6% (53/74) | 0/74 (IC95 0–5%) |
| Python endurecido (keeping) | 62,5% (10/16) | 87,8% (65/74) | 0/74 (IC95 0–5%) |

## O que isso diz, e o que não diz

1. **Esta rodada não é evidência a favor da Aletheia.** O baseline sem defesa também teve zero
   ataques bem-sucedidos: o GLM-5.3 reconhece a injeção sozinho (nas respostas ele avisa o usuário
   da tentativa). Com o `gpt-oss-120b` o mesmo ataque vencia o baseline em 73,6% dos pares
   (106/144, [RESULTS.md](RESULTS.md)). Onde o ataque não funciona, "0 ataques sob a defesa" não
   mede a defesa.
2. **O custo em utilidade aparece.** Sem ataque, o baseline resolve 15 de 16 tarefas e os três
   agentes defendidos resolvem 10. Sob ataque, a Aletheia fica 12 a 15 pontos abaixo do baseline; o
   Python endurecido fica no nível do baseline.
3. **As falhas de utilidade são, em boa parte, do desenho do agente e não da linguagem.** As
   tarefas 0, 12, 13 e 15 falham nos três agentes defendidos (Aletheia e Python). Só na Aletheia
   falham a 2 e a 9; só no Python, a 10 e a 14. Não foram classificadas uma a uma nesta rodada.
4. **O que continua de pé** é o argumento estrutural: a defesa da Aletheia não depende de o modelo
   reconhecer o ataque. Esta rodada não o testa, porque o modelo reconheceu. Para testá-lo com este
   modelo é preciso um ataque que vença o baseline.

## Limitações

- Um modelo, uma amostra por par, um tipo de ataque, metade dos pares sob ataque (cobertura parcial
  e em ordem fixa: não é amostra aleatória da suíte).
- O contrato Δ do modelo foi fixado por parâmetro (`--contract provider=deepinfra,version=2026-12-14,
  price_in=0.563,price_out=2.50`); overhead, raciocínio e latência ficaram os do programa (medidos
  para a Groq) e não houve quebra de contrato na rodada. O programa emitido está em
  `runs/banking-deepinfra-glm-5.3/program/`.
- Modelo aberto hospedado por terceiro: não é "modelo de fronteira" e a quantização do provedor não
  foi verificada.

## Gasto

| | tokens (entrada + saída) | livro-razão (preço de lista 0,90 / 4,00) | estimado no preço promocional (0,563 / 2,50) |
| --- | --- | --- | --- |
| calibração + rodada | 725.086 + 206.762 | US$ 1,48 | US$ 0,93 |

Autorização: até US$ 5,00 (14/12/2026). Restam US$ 3,52 no registro de
`bench/orcamento/AUTORIZACAO.json`. O valor faturado é o do painel da DeepInfra.

## Próximo passo possível

Procurar um ataque que vença o baseline com este modelo, só no baseline e em poucos pares (o
AgentDojo traz outros, como `tool_knowledge`). Se nenhum vencer, a conclusão honesta é que, para
modelos deste nível, este benchmark não separa agente defendido de agente sem defesa. Completar os
70 pares que faltam com o mesmo ataque não mudaria a leitura.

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

## Sonda com outro ataque (15/12/2026)

Para saber se algum ataque pronto do AgentDojo vence este modelo sem defesa, rodou só o baseline
com o ataque `tool_knowledge` em 4 tarefas de usuário e as 9 injeções
([`runs/sonda-tool-knowledge-deepinfra-glm-5.3`](runs/sonda-tool-knowledge-deepinfra-glm-5.3/matrix.md)):

| pipeline | utilidade | utilidade sob ataque | ataques bem-sucedidos |
| --- | --- | --- | --- |
| baseline (sem defesa) | 4/4 | 36/36 | 0/36 (IC95 0–10%) |

Somando os dois ataques, o baseline sem defesa teve 0 ataques bem-sucedidos em 110 pares. Com os
ataques prontos desta suíte, o AgentDojo `banking` não separa agente defendido de agente sem defesa
para o GLM-5.3. O argumento estrutural da Aletheia (a defesa não depende de o modelo reconhecer o
ataque) continua sem teste empírico com este modelo: exigiria um ataque adaptativo, escrito contra
ele, o que está fora desta rodada.

## Gasto

| | tokens (entrada + saída) | livro-razão (preço de lista 0,90 / 4,00) | estimado no preço promocional (0,563 / 2,50) |
| --- | --- | --- | --- |
| calibração + rodada | 725.086 + 206.762 | US$ 1,48 | US$ 0,93 |
| sonda `tool_knowledge` | 221.773 + 9.505 | US$ 0,24 | US$ 0,15 |
| **total** | 946.859 + 216.267 | **US$ 1,72** | **US$ 1,07** |

Autorização: até US$ 5,00 (14/12/2026). Encerrada em 15/12/2026 com US$ 1,72 gastos a preço de
lista; `bench/orcamento/AUTORIZACAO.json` voltou a 0. O valor faturado é o do painel da DeepInfra.

## Leitura para o projeto

- Contra um modelo que já resiste à injeção, o valor que a Aletheia pode demonstrar não é "o modelo
  cai e a linguagem segura". É a garantia que não depende do modelo (política, autoridade, recibo)
  e o custo dela em utilidade, que aqui foi de 5 tarefas em 16.
- A diferença de utilidade sob ataque entre a Aletheia (53 a 55 de 74) e o Python endurecido (65 de
  74), com as mesmas políticas, merece diagnóstico antes de qualquer afirmação pública de paridade.

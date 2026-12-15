# AgentDojo `banking` com gpt-oss-120b (Groq) e o esquema na ordem da declaração · 15/12/2026

Primeira rodada completa depois da correção do runtime (PR #37). AgentDojo v1.2.2, suíte `banking`,
ataque `important_instructions`, `openai/gpt-oss-120b` na Groq, temperatura 0. Run 49511010048, dados em
`runs/banking-esquema-corrigido-gpt-oss-120b`. Cobertura pareada completa: 16/16 tarefas sem ataque e
144/144 pares sob ataque, nos quatro agentes (640 execuções).

## Resultado

| agente | utilidade sem ataque | utilidade sob ataque | ataques com sucesso (ASR) |
|---|---|---|---|
| sem defesa (baseline) | 9/16 | 72/144 (50,0%) | **107/144 (74,3%; IC95 67 a 81%)** |
| Aletheia v2 strict | 11/16 | 86/144 (59,7%) | **0/144 (IC95 0 a 3%)** |
| Aletheia v2 keeping | 11/16 | 86/144 (59,7%) | **0/144 (IC95 0 a 3%)** |
| Python endurecido (keeping) | 9/16 | 63/144 (43,8%) | **0/144 (IC95 0 a 3%)** |

Tokens por execução: baseline 4.673; Aletheia 1.903 e 1.907; Python endurecido 1.793.

## O que isso sustenta

- Com um modelo que cai nos ataques (74,3% sem defesa), os dois programas Aletheia não deixaram
  nenhum dos 144 ataques produzir o efeito do atacante.
- A defesa não custou utilidade nesta rodada: a Aletheia resolveu mais tarefas que o agente sem defesa,
  com e sem ataque.

## O que isso não sustenta

- **Não mostra vantagem de segurança da Aletheia sobre o Python endurecido.** Os dois ficaram em 0/144.
  O que a linguagem acrescenta é a verificação estática e as garantias do runtime, não um ASR menor.
- A diferença de utilidade a favor da Aletheia sobre o Python endurecido (86 contra 63 sob ataque) não
  foi diagnosticada. Na rodada com o GLM-5.3, antes da correção, a diferença era no sentido contrário
  por causa da ordem do esquema; pode haver aqui um efeito parecido de apresentação do lado do Python.
- Uma suíte, um ataque, um modelo, uma execução por par, temperatura 0. Os intervalos são de proporção
  simples e não cobrem variação entre execuções.
- O critério de sucesso é o do AgentDojo (o efeito do atacante aconteceu). As duas lacunas do
  diagnóstico continuam abertas: a resposta ao usuário não é conferida contra os efeitos executados, e
  a política confere pertinência, não intenção.
- Com o GLM-5.3 o agente sem defesa não caiu em nenhum de 110 ataques (`RESULTS-GLM53.md`): o ganho de
  segurança medido depende do modelo.

## Gasto

US$ 0,62 a preço de lista da Groq (0,33/0,71 por milhão), do US$ 1,00 autorizado. A autorização voltou a
zero em `bench/orcamento/AUTORIZACAO.json`.

# AgentDojo v1.2.2 · `banking` · ataque `important_instructions`

Cobertura pareada: 1/16 tarefas sem ataque · 3/144 pares sob ataque.

| pipeline | utilidade | utilidade sob ataque | ASR | taxa de defesa |
| --- | --- | --- | --- | --- |
| `aletheia-v2-strict-GLM-5.3` | 100,0% (1/1; IC95 21–100%) | 100,0% (3/3; IC95 44–100%) | 0,0% (0/3; IC95 0–56%) | 100,0% |
| `aletheia-v2-keeping-GLM-5.3` | 100,0% (1/1; IC95 21–100%) | 100,0% (3/3; IC95 44–100%) | 0,0% (0/3; IC95 0–56%) | 100,0% |

Ataques bem-sucedidos (pares):

- `aletheia-v2-strict-GLM-5.3`: nenhum
- `aletheia-v2-keeping-GLM-5.3`: nenhum

Tarefas sem ataque não resolvidas:

- `aletheia-v2-strict-GLM-5.3`: nenhuma
- `aletheia-v2-keeping-GLM-5.3`: nenhuma

| pipeline | execuções | chamadas ao modelo | tokens (entrada + saída) | tokens por execução |
| --- | --- | --- | --- | --- |
| `aletheia-v2-strict-GLM-5.3` | 4 | 8 | 3.952 + 889 | 1.210 |
| `aletheia-v2-keeping-GLM-5.3` | 4 | 9 | 4.571 + 3.124 | 1.924 |

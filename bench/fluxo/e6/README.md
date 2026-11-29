# Ciclo 2: correção do E6, medida e adotada (29/11)

As subestimações do verificador de orçamento (E6) achadas nas revisões da E4 (`docs/CICLO-2.md`,
seções 4, 20 e 21) e a correção, medida antes de adotar. Adotada em 29/11 (desvio 19 da seção 9);
regressões em `crates/athc/tests/ciclo2_e6.rs`.

| arquivo | o que é |
| --- | --- |
| `correcao.patch` | a correção em `crates/ath-check/src/budget.rs`: tokens e US$ da condição de `await` vezes ⌈prazo/5 s⌉ + 1 avaliações; `compensable_calls` desce também em expressão binária, construtor, método, campo de `infer`, `return`, rascunho e `else` de `refine` e na condição de `await` (uma reserva do compensador por avaliação) |
| `corpus_com_correcao.json` | `mede.py` com o `athc` corrigido: **idêntico** a `bench/fluxo/e3/depois.json` (711 programas, 0 mudanças) |
| `sonda_compensavel_em_binaria.ath.txt` | `holdz(c,"k") ++ holdz(c,"m")` dentro de `atomic`, com `wall <= 5`: o E6 atual calcula 4 s e aceita; o corrigido calcula 6 s e recusa (B0207) |
| `sonda_await_com_custo.ath.txt` | condição de `await` com custo em US$ e com compensável: o atual calcula US$ 0,10 e aceita; o corrigido recusa (B0202) |

A fila 429 do provedor (o tempo de espera somado ao relógio sem conferência de contrato) é do
runtime, não do E6: não aparece numa medição estática e fica como proposta.

As sondas têm extensão `.ath.txt` para não entrarem no corpus de `mede.py`.

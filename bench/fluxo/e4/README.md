# Ciclo 2, E4: correspondência Lean × ARX × Python

Resultado e limites em [`docs/CICLO-2.md`](../../../docs/CICLO-2.md), seção 17.

| arquivo | o que é |
| --- | --- |
| `mundo.py` | o mundo e o modelo "e4" no runtime Python, com o observável completo (chamadas no host, decisões de `refine`, desfecho) |
| `mutacoes.py` | desfaz cada correção da E4, uma por vez, e exige que o caso hostil correspondente falhe |
| `mutacoes.json` | resultado de `mutacoes.py`: as 20 mutações detectadas pelo caso que as expõe |
| `gerados_1500.json` | contagem de `e4_tripe_lean_arx_python_nos_gerados` com `ATH_E4_N=1500`: 8.424 execuções de 1.404 programas que compilam, 0 discordâncias |

O mesmo mundo está em Lean (`lean/Aletheia/Flow/Run.lean`, `ath-flow run`) e em Rust para o ARX
(`crates/athc/tests/ciclo2_e4.rs`). As três cópias precisam ser mudadas juntas.

Reproduzir:

```
cd lean && lake build ath-flow && cd ..
cargo test -p athc --test ciclo2_e4                      # 150 gerados, casos hostis, monitor, orçamento
ATH_E4_N=1500 ATH_E4_OUT=bench/fluxo/e4/gerados_1500.json \
  cargo test --release -p athc --test ciclo2_e4 e4_tripe -- --nocapture
python3 bench/fluxo/e4/mutacoes.py --out bench/fluxo/e4/mutacoes.json   # precisa de `lake` no PATH
```

Nada aqui chama modelo, rede ou API paga.

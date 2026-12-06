# Ciclo 2, E3: o veredito do compilador antes e depois do `ath-flow`

O resultado está em [`docs/CICLO-2.md`](../../../docs/CICLO-2.md), seção 11.

| arquivo | conteúdo |
| --- | --- |
| `mede.py` | roda `athc check` em todo `.ath` do repositório e registra se compila, os códigos e o estado do fluxo de cada handler; separa P0 (casos conhecidos) e P2 (corpus real) |
| `antes.json` | o veredito com o compilador de ae87f2c (checker anterior) |
| `depois.json` | o veredito com o compilador da E3; o job `rust` do CI confere que o compilador atual o reproduz |
| `vereditos.py` | acrescenta a chave `ciclo2_e3` aos registros de veredito das sondas, sem mudar as chaves anteriores |
| `mudancas.json` | a justificativa de cada sonda cujo veredito mudou do Ciclo 1 para a E3 |
| `revisao/` | o relatório da revisão independente da E3 e as sondas dele |
| `gerados.json` | a precisão do `ath-flow` nos programas gerados do núcleo (200 por gerador) |

Reproduzir (sem rede, sem API):

```
(cd lean && lake build ath-flow)
cargo build --release --bin athc
python3 bench/fluxo/e3/mede.py --athc target/release/athc --out /tmp/depois.json
ATH_E3_OUT=/tmp/gerados.json cargo test -p athc --test differential e3_precisao -- --nocapture
```

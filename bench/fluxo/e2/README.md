# Ciclo 2, E2: o corpus com a chamada com chave em F (F₂)

Medição da E2b (`docs/CICLO-2.md`, seção 24). Gasto com API: US$ 0,00; nada chama modelo nem rede.

## Arquivos

| arquivo | o que é |
| --- | --- |
| `estrita.json` | `mede.py` com F₂ ligado (`ATH_FLOW_F2=1`) e o `chk` provado, que usa a hipótese **estrita** da falha de transporte |
| `fraca.json` | o mesmo, com o `chk` da hipótese **mais fraca**, aplicada por `fraca.patch` sobre `lean/`. **Não está provada**: serve só para a decisão |
| `fraca.patch` | a mudança do `chk` (e do `chkW`) para a hipótese mais fraca |
| `mudancas.json` | os 28 handlers cujo veredito muda em alguma das duas, com o estado de antes (`bench/fluxo/e3/depois.json`), o da estrita e o da fraca |

Sem `ATH_FLOW_F2`, a tradução é a da E3 e o `mede.py` reproduz `bench/fluxo/e3/depois.json`
exatamente (o CI confere).

## Como reproduzir

```
cd lean && lake build ath-flow && cd ..
cargo build --release --bin athc
ATH_FLOW_F2=1 ATH_FLOW=lean/.lake/build/bin/ath-flow \
  python3 bench/fluxo/e3/mede.py --athc target/release/athc --out /tmp/estrita.json

# a hipótese mais fraca, numa cópia de lean/
cp -r lean /tmp/leanb && patch -p2 -d /tmp/leanb < bench/fluxo/e2/fraca.patch
(cd /tmp/leanb && lake build ath-flow)
ATH_FLOW_F2=1 ATH_FLOW=/tmp/leanb/.lake/build/bin/ath-flow \
  python3 bench/fluxo/e3/mede.py --athc target/release/athc --out /tmp/fraca.json
```

## As duas hipóteses

- **Estrita (a provada):** se a chamada termina em `TimeoutUnknown` e o desfecho de cada tentativa
  da reconciliação dependem de todos os argumentos. Então o reenvio, a consulta, a transferência
  e o encerramento pelo tratador também dependem; o `chk` confere a chamada também sob
  `κ ⋓ argumentos` e põe `κ ⋓ argumentos` na dependência de saída.
- **Mais fraca (medida, não provada):** se a chamada termina em `TimeoutUnknown`, e se cada
  tentativa é conclusiva, dependem só da ferramenta e da tentativa; o valor e a recusa continuam
  dependendo dos argumentos. O que segue o timeout fica sob `κ`, como a própria chamada.

## Resultado

Corpus real (P2), 15 handlers com chamada com chave:

| | certificado | recusado | não certificado | compilava e deixa de compilar |
| --- | --- | --- | --- | --- |
| antes (E3) | 0 | 0 | 15 | — |
| estrita | 2 | 3 | 10 | **2** (`examples/remediate.ath` e `bench/m1/aletheia/agent.ath`, o mesmo agente) |
| fraca | 4 | 1 | 10 | 0 |

Os 10 que continuam fora: 5 tesourarias (`s.authorizes`, fora do escopo do Ciclo 2) e 5 triagens
(a chave viaja num parâmetro do corpo, `comment.key`). O recusado nas duas é
`bench/m1/aletheia/naive_port.ath`, o porte ingênuo que já não compilava.

Por que a estrita recusa a remediação: o `page` final recebe `deploy ++ " · " ++ r`, e `r` contém a
mensagem de falha do provedor (`on failure(e)`, não confiável) num parâmetro sem rótulo. Sem chave,
isso é aceito: o argumento não decide se o `page` acontece. Com chave, sob a hipótese estrita, esse
texto pode decidir se a chamada termina em `TimeoutUnknown`, e daí se há reenvio e transferência da
operação irrevogável. O teorema vê esses eventos; a recusa é verdadeira **no modelo**. Se ela é
relevante na prática (o reenvio é da mesma operação, com a mesma chave) é a decisão em aberto.

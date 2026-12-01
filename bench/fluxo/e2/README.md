# Ciclo 2, E2: o corpus com a chamada com chave em F (F₂)

Medição da E2b (`docs/CICLO-2.md`, seção 24) e correspondência da E2c (seção 25). Gasto com API:
US$ 0,00; nada chama modelo nem rede. **Decisão de 30/11:** a hipótese estrita é o fundamento de F₂;
F₂ continua desligado por padrão (`ATH_FLOW_F2=1` liga) até nova autorização.

## Arquivos

| arquivo | o que é |
| --- | --- |
| `estrita.json` | `mede.py` com F₂ ligado (`ATH_FLOW_F2=1`) e o `chk` provado, que usa a hipótese **estrita** da falha de transporte |
| `fraca.json` | o mesmo, com o `chk` da hipótese **mais fraca**, aplicada por `fraca.patch` sobre `lean/`. **Não está provada**: serve só para a decisão |
| `fraca.patch` | a mudança do `chk` (e do `chkW`) para a hipótese mais fraca |
| `mudancas.json` | os 28 handlers cujo veredito muda em alguma das duas, com o estado de antes (`bench/fluxo/e3/depois.json`), o da estrita e o da fraca |
| `padrao.json` | `mede.py` com F₂ desligado, depois das versões Ciclo 2 dos dois agentes: 713 programas; restrito aos 711 da E3, é `bench/fluxo/e3/depois.json` |
| `confere_padrao.py` | a conferência do CI: a medição é `padrao.json`, e restrita aos programas da E3 é `depois.json` |
| `agentes.json` | o harness da M1 (offline, modelo roteirizado) com o agente original (F₂ desligado) e o adaptado (F₂ ligado) |
| `mundo.py` | o mundo "e2" no runtime Python, para o tripé da E2c (`crates/athc/tests/ciclo2_e2c.rs`) |
| `mutacoes.py`, `mutacoes.json` | as mutações das escolhas de F₂ no modelo, no ARX e no Python, e se os casos hostis as detectam |
| `gerados.json` | a contagem do tripé Lean × ARX × Python em 1500 programas gerados |
| `blame.json` | `St.blame`, Lean × ARX: hostis e 1500 gerados nas entradas em que a reconciliação devolve um valor fora do tipo (`ATH_E2C_BLAME_N=1500 ATH_E2C_BLAME_OUT=…`, teste `e2c_blame_e_o_mesmo_do_modelo`) |
| `mutacoes_e4_30-11.json` | as 28 mutações de `bench/fluxo/e4/mutacoes.py`, rodadas de novo depois das mudanças no mundo de teste |
| `mutacoes_chaves.py`, `mutacoes_chaves.json` | as mutações do endurecimento das chaves (`--key-ids hmac`, `docs/CICLO-2.md` seções 26 e 27) e se os testes as detectam |
| `papel.py` | por onde o compensador chega ao host no runtime Python (`call` ou `compensate`), na saga e na recuperação |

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

## E2c: correspondência Lean × ARX × Python

O mundo com chaves está igual nos três (`lean/Aletheia/Flow/Run.lean`, `crates/athc/tests/ciclo2_e2c.rs`,
`mundo.py`) e satisfaz a hipótese estrita: `TimeoutUnknown` se o primeiro argumento contém `to`; o
desfecho da `k`-ésima tentativa depende da ferramenta, dos argumentos e de `k`.

```
cd lean && lake build ath-flow && cd ..
ATH_FLOW=$PWD/lean/.lake/build/bin/ath-flow cargo test --release -p athc --test ciclo2_e2c -- --nocapture
ATH_FLOW=$PWD/lean/.lake/build/bin/ath-flow ATH_E2C_N=1500 ATH_E2C_OUT=$PWD/bench/fluxo/e2/gerados.json \
  cargo test --release -p athc --test ciclo2_e2c e2c_tripe_nos_gerados -- --nocapture
ATH_FLOW=$PWD/lean/.lake/build/bin/ath-flow python3 bench/fluxo/e2/mutacoes.py --out bench/fluxo/e2/mutacoes.json
```

O traço compara as chamadas, as consultas, as transferências e as decisões do provedor; o
desfecho compara o valor, o encerramento pelo tratador e, entre o ARX e o Python, o código da
falha. A transferência vem do runtime (no Python, registrada quando é executada) e o journal tem de
mostrá-la imediatamente depois de uma tentativa daquela chave, sem tentativa dela depois. A
consulta registra os argumentos que o runtime entrega ao host (no Python, os da obrigação em
reconciliação, com a chave e a ferramenta conferidas). O tratador varia em combustível e no tipo
do literal.

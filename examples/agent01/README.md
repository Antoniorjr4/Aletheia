# Λgent-01

Agente de cobrança com estorno explícito, escrito contra o contrato documentado da Stripe API v1,
e a conciliação que confere a missão de negócio depois de uma execução. **Offline:** o provedor é
local (`crates/athc/tests/agent01/stripe_sim.rs`) e o modelo é roteirizado. Nada aqui fala com a
Stripe, usa credencial ou paga inferência.

O relatório, as lacunas (L1 a L7), os riscos residuais e o que não é afirmado estão em
`docs/AGENT-01.md` (seções 1 a 8: A1; seção 9: A2; seção 10: A3). **Nenhuma versão da API foi
validada: não aponte estes programas para a Stripe, nem em sandbox, antes da fase A4.**

| arquivo | o que é |
| --- | --- |
| `cobranca.ath` | o agente: cobra e, sem estoque, estorna. Certificado com `ATH_FLOW_F2=1`; o `bind` declara o contrato do provedor (A2) |
| `conciliacao.ath` | (A3) a conciliação: lê a cobrança, o estorno e o estoque pelo identificador, confere o vínculo com a relação `payments` e classifica a missão. **Só lê**: o agente não tem capacidade de escrita, e não estorna |
| `estado.py` | a **execução** terminou? Lê o WAL, a fita ao lado dele (`<wal>.tape`, exigida quando há operação com chave) e o journal do último `run`/`resume`; confere as cadeias de hashes e a corrente WAL → fita → journal (execução; a identidade do passo, `run`, número e `nonce`, que o `athc` grava no `start` do journal e na marca do passo na fita; chaves, argumentos, resultados, evidência dos fechamentos). Diz `ligacao`: `conferida`, ou `nao_conferida` para registros anteriores à A3. 0 concluída, 1 falhou sem efeito, 3 não concluída, 2 erro (ilegível, de outra execução, chaves divergentes, WAL incompleto). `athc run` sai com 0 também quando transfere uma obrigação |
| `relacao.py` | (A3) monta a linha de `payments` (cliente, pedido, valor, moeda, identificador) a partir dos registros da execução original (WAL, fita, journals) |
| `missao.py` | (A3) os dois eixos: as **obrigações** (o juízo de `estado.py`) e a **missão** (a última conciliação de `conciliacao.ath`, conferida contra os registros). 0 missão concluída (nunca com a execução interrompida, com uma conciliação feita antes do estado atual dos registros, nem sem a ligação conferida dos journals; dentro dos limites declarados em `estado.py`), 3 não concluída, 2 erro. **Dê um `--run-id` diferente a cada execução** (ou deixe o `athc` sortear): com o mesmo, a troca de todos os registros (ou só do WAL) pelos de outra execução não é detectada, e o efeito pode ser não conservador (`docs/AGENT-01.md` §10.11) |
| `fixtures/trusted.json` | a fotografia confiável do agente: clientes, limite, pedidos em aberto |
| `fixtures/seed.json` | o cadastro do provedor local |
| `fixtures/models-*.json` | os roteiros do modelo: o legítimo e as propostas não autorizadas |
| `evidence/a3-matriz.json` | (A3) a matriz recuperação × missão de 20 casos, conferida por teste |
| `evidence/a2-cenarios.json` | o resumo determinístico dos 43 cenários com o contrato declarado, conferido por teste |
| `evidence/a1-cenarios.json` | o dos 31 cenários da A1 (a ligação sem o contrato), ainda reproduzido por `agent01_legado.rs` |

Depois de uma execução (diretório `d`, journals de cada passo; a fita `d/r.wal.tape` tem de estar ao lado do WAL):

```
python3 examples/agent01/estado.py d/r.wal d/r.run0.jsonl            # a execução
python3 examples/agent01/relacao.py --moeda brl --saida d/payments.json d/r.wal d/r.run0.jsonl
athc run examples/agent01/conciliacao.ath --on settle --arg '"pi_…"' \
    --trusted d/payments.json --wal d/c.wal --journal d/c.jsonl        # com STRIPE_URL, STRIPE_KEY, SHOP_URL
python3 examples/agent01/missao.py --execucao d/r.wal d/r.run0.jsonl --conciliacao d/c.wal d/c.jsonl
```

Se a missão não foi concluída (por exemplo, cobrado sem estoque), a decisão de estornar é de um
humano: a conciliação não tem como estornar (decisão de 01/12/2026, opção C).

```
ATH_FLOW_F2=1 athc check examples/agent01/cobranca.ath
ATH_FLOW_F2=1 athc check examples/agent01/conciliacao.ath
cargo test -p athc --test agent01 --test agent01_legado --test agent01_janela --test agent01_provedor --test agent01_conciliacao
python3 -m unittest discover -s bench/agent01/tests
```

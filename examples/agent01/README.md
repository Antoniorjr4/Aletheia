# Λgent-01

Agente de cobrança com estorno explícito, escrito contra o contrato documentado da Stripe API v1.
**Offline:** o provedor é local (`crates/athc/tests/agent01/stripe_sim.rs`) e o modelo é
roteirizado. Nada aqui fala com a Stripe, usa credencial ou paga inferência.

O relatório, as lacunas (L1 a L7), os riscos residuais e o que não é afirmado estão em
`docs/AGENT-01.md`. **Nenhuma versão da API foi validada: não aponte este programa para a Stripe,
nem em sandbox, antes da fase A4.**

| arquivo | o que é |
| --- | --- |
| `cobranca.ath` | o programa, certificado com `ATH_FLOW_F2=1`; o `bind` declara o contrato do provedor (A2) |
| `estado.py` | lê o WAL e diz se a execução terminou ou deixou obrigação para um humano (0 ou 3). `athc run` sai com 0 nos dois casos |
| `fixtures/trusted.json` | a fotografia confiável: clientes, limite, pedidos em aberto |
| `fixtures/seed.json` | o cadastro do provedor local |
| `fixtures/models-*.json` | os roteiros do modelo: o legítimo e as propostas não autorizadas |
| `evidence/a2-cenarios.json` | o resumo determinístico dos 41 cenários com o contrato declarado, conferido por teste |
| `evidence/a1-cenarios.json` | o dos 31 cenários da A1 (a ligação sem o contrato), ainda reproduzido por `agent01_legado.rs` |

```
ATH_FLOW_F2=1 athc check examples/agent01/cobranca.ath
cargo test -p athc --test agent01 --test agent01_legado --test agent01_janela --test agent01_provedor
```

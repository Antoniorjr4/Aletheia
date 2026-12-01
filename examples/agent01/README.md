# Λgent-01 (fase A1)

Agente de cobrança com estorno explícito, escrito contra o contrato documentado da Stripe API v1.
**Offline:** o provedor é local (`crates/athc/tests/agent01/stripe_sim.rs`) e o modelo é
roteirizado. Nada aqui fala com a Stripe, usa credencial ou paga inferência.

O relatório, as lacunas (L1 a L7) e o que não é afirmado estão em `docs/AGENT-01.md`. **Com a
ligação de hoje, não aponte este programa para a Stripe, nem em sandbox.**

| arquivo | o que é |
| --- | --- |
| `cobranca.ath` | o programa, certificado com `ATH_FLOW_F2=1` |
| `fixtures/trusted.json` | a fotografia confiável: clientes, limite, pedidos em aberto |
| `fixtures/seed.json` | o cadastro do provedor local |
| `fixtures/models-*.json` | os roteiros do modelo: o legítimo e as propostas não autorizadas |
| `evidence/a1-cenarios.json` | o resumo determinístico dos 31 cenários, conferido por teste |

```
ATH_FLOW_F2=1 athc check examples/agent01/cobranca.ath
cargo test -p athc --test agent01 --test agent01_provedor
```

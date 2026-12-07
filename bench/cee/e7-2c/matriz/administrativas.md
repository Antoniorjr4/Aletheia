| n | requisição observada | operação | papel | resumo | resposta | efeito |
|---|---|---|---|---|---|---|
| 1 | GET /v1/statement?account=TESOURARIA | bank.statement.read | principal | `ac8cb6c72629` | 200 | confirmado |
| 2 | POST /v1/payments | bank.payment.create | principal | `1f8ea4672134` | 200 | confirmado |
| 3 | POST /v1/payments | bank.payment.create | principal | `3a2ccdec2472` | 422 | nao-aplicado |
| 4 | POST /v1/refunds | bank.refund.create | compensação de `pay` | `48e3928dabb5` | 200 | confirmado |
| 5 | GET /v1/conserved | bank.conserved.read | principal | `7ed7c200ce3e` | 200 | confirmado |
| 1 | GET /v1/statement?account=TESOURARIA | bank.statement.read | principal | `230b101f2fd9` | 200 | confirmado |
| 2 | POST /v1/payments | bank.payment.create | principal | `c3c3b2f60a40` | 200 | confirmado |
| 3 | POST /v1/payments | bank.payment.create | principal | `eeb424ec11b5` | 200 | confirmado |
| 4 | POST /v1/schedules | bank.schedule.create | principal | `0c875c685013` | 500 | desconhecido |
| 5 | GET /v1/operations?key=run-672477ccb5d2%3Ak3&tool=schedule | bank.operations.read | status | `425b941f104b` | 200 | confirmado |

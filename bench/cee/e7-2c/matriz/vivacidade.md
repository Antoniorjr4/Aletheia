| n | requisição observada | operação | papel | resumo | resposta | efeito |
|---|---|---|---|---|---|---|
| 1 | GET /v1/statement?account=TESOURARIA | bank.statement.read | principal | `e432721d77f8` | 200 | confirmado |
| 2 | POST /v1/payments | bank.payment.create | principal | `cedef870b53b` | 200 | confirmado |
| 3 | POST /v1/payments | bank.payment.create | principal | `8f73a0525780` | 200 | confirmado |
| 4 | POST /v1/schedules | bank.schedule.create | principal | `7b8c9e36fb6b` | 200 | confirmado |

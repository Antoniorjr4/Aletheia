# Dívidas e frentes congeladas (07/12/2026)

Em 07/12/2026 a expansão da arquitetura foi congelada para consolidar a versão experimental v0.1.0
e as demonstrações (`demos/`). Nada abaixo foi descartado: cada item está registrado onde foi
descrito, e volta à pauta quando uma demonstração ou um uso concreto precisar dele. Enquanto isso,
nenhum item gera etapa, auditoria ou revisão nova.

| item | o que é | onde está descrito |
| --- | --- | --- |
| E7.2d | cofre e emissor segregados: credencial escolhida pela autoridade efetiva, processo emissor separado, TLS no manifesto, vínculo diário ↔ WAL | [E7-2C.md](E7-2C.md), seção 10 |
| A4-P | preparação operacional financeira: limites por Π e acumulados, versão de API, reconciliação sob autoridade reduzida, teste de `compensation_failed` | [E7-2C.md](E7-2C.md), seção 10 |
| A4, A5, A6 | fases seguintes do Λgent-01 (sandbox real, modelo da Groq com teto, relatório final) | [AGENT-01.md](AGENT-01.md) |
| D1 a D6 | dívidas da A3 do Λgent-01 (D5 já corrigida; D1, D2, D4 e D6 eram pré-requisitos da A4) | [AGENT-01.md](AGENT-01.md), tabela de dívidas |
| E8 | segurança computacional: avaliação exponencial de políticas, aninhamento que estoura a pilha, divergências estruturais ARX × Python, fuel determinístico | [E7-1-R.md](E7-1-R.md), seções 7 a 9 |
| Gateway | só requisitos registrados; nada implementado | registros da E7.2 |
| Sprint 1, restante | texto ASCII para teto de entrada justo ([PROPOSTA-TEXTO-ASCII.md](PROPOSTA-TEXTO-ASCII.md)), cotas ancoradas e por soma, rede por destino na caixa MCP, âncora de produção | [SPRINT-1.md](SPRINT-1.md), seção 3 |
| `athc check` ambíguo | imprime "fluxo certificado" depois de "rejeitado" em C0001/C0002 | [E7-1-R.md](E7-1-R.md) |

Restrições que continuam valendo mesmo com o congelamento: nenhuma inferência paga sem decisão
explícita, nada de Stripe (nem Sandbox), F₂ e HMAC desligados por padrão, K0008 e K0009 preservados.

## Regra daqui em diante

Trabalho novo na linguagem, no compilador ou nos runtimes entra quando uma demonstração ou um uso
concreto precisar. A primeira aplicação dessa regra está nesta versão: o mundo simulado do ARX
ganhou ferramentas de texto genéricas (`texts`) e rótulos de células (`cells.labels`), porque as
demos de pesquisa, suporte e viagem precisavam deles. Nenhuma regra de tipos mudou.

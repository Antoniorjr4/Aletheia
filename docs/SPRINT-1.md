# Sprint 1: endurecimento do núcleo (14/12/2026)

Primeira etapa da tese C′ ("kernel de efeitos") decidida em 14/12/2026: antes de pôr um agente
externo atrás do ARX, o que o ARX afirma tem de resistir a quem controla o disco, a rede até a
âncora, o servidor MCP e o tamanho da entrada. Este documento diz o que entrou, como se confere e,
com o mesmo peso, o que **não** entrou.

Base: `main` em `545ce0b`. Nenhum teorema, axioma ou hipótese existente foi alterado; `chk` não foi
tocado. O perfil padrão (`dev`) se comporta como antes; tudo o que recusa execução nova está atrás
de `--profile prod` ou de uma declaração nova no programa. Gasto de inferência: US$ 0,00.

## 1. O que entrou

| # | mudança | onde | como se vê |
| --- | --- | --- | --- |
| 1 | **Resposta da âncora selada.** Cada pedido leva um nonce novo; a resposta vem assinada (Ed25519, domínio `anchor-reply`) sobre pedido + resposta. Sem selo, com selo de outra chave ou com resposta repetida: `L0011`. | `arx::anchor` (`seal`, `sealed_call`, `witness`), `arx::lifecycle`, `ath-world` (`--sign-key`) | `--anchor-key <pública>` |
| 2 | **Perfil `prod`.** Com `--grants`, exige âncora e a chave dela (`L0010`); exige recibo (`L0012`); liga a reserva sólida da entrada (item 5); exige a caixa dos servidores MCP (item 7). As recusas acontecem antes de qualquer efeito. | `athc run` | `--profile prod` |
| 3 | **Registro de consumo durável.** A criação do `.spent` sincroniza arquivo e diretório; a linha final incompleta deixa de ser descartada em silêncio: é copiada para `<registro>.torn` antes do corte. | `arx::grant::lock_ledger`, `sync_dir` | arquivo `.spent.torn` |
| 4 | **Recibo da execução.** Programa (raiz do Codex), execução, cabeça e tamanho do journal, cabeça do WAL e resumo dos efeitos, assinados pelo executor (domínio `exec-receipt`). Com âncora, leva a testemunha dela para um nonce que é o resumo do próprio recibo. `athc verify-receipt` confere assinatura, journal e testemunha. | `arx::receipt`, `athc verify-receipt` | `--receipt`, `--receipt-key` |
| 5 | **Reserva sólida da entrada.** Sob `prod`, a reserva de tokens de entrada é o maior entre a estimativa e o tamanho do prompt em bytes mais a moldura, e `R0705` fica sempre ligado. Um prompt que não cabe é recusado (`R0801`) antes de pagar. | `arx::Arx::infer` (`strict_input`) | `examples/sprint1/entrada.ath` |
| 6 | **Cota de efeito.** `tool … quota N [per S]`: no máximo N chamadas, no total ou em janela deslizante de S segundos. A recusa é `R0660`, registrada no journal (`quota_refused`). Com `--quotas <arquivo>`, a contagem atravessa execuções e executores concorrentes (trava, cadeia de resumos, `fsync` antes do efeito; `Q0001` a `Q0003`). A cota entra no Codex só quando declarada: as raízes dos 713 programas do inventário não mudaram. | `ath-syntax`, `ath-codex`, `ath-emit`, `arx::quota`, runtime Python | `examples/sprint1/cota.ath` |
| 7 | **Combustível das políticas.** O compilador calcula o pior caso de chamadas de política e recusa acima de 1.000.000 (`C0003`); os dois runtimes contam e param em `R0113`. Fecha o item "avaliação exponencial de políticas" da E8. | `ath_codex::policy_graph`, `Arx::apply_policy`, runtime Python | `crates/athc/tests/sprint1.rs` |
| 8 | **Caixa dos servidores MCP.** O processo filho sobe sob Landlock: leitura só do sistema e do que `--mcp-read` der, escrita só no diretório de trabalho dele e no que `--mcp-write` der, rede TCP negada com `--mcp-net deny`. Falha ao montar a caixa: `R0654` (não sobe sem ela). | `arx::sandbox`, `arx::mcp::Conn::open_in`, `arx::bind::attach_in` | `--mcp-sandbox` |
| 9 | **Modelo das cotas em Lean.** `Aletheia/Quota.lean`: admissão preserva o registro, e o total e a janela nunca passam de N (`total_bounded`, `window_bounded`). Sem `sorry`; axiomas fixados em `Axioms.lean` (`propext`, `Quot.sound`). | `lean/Aletheia/Quota.lean` | `lake build` |

## 2. Como se confere

- `scripts/sprint1-smoke.sh` (job `rc-smoke` da CI): a matriz adversarial de ponta a ponta, com
  `ath-world` de verdade. Cobre: perfil `prod` sem recibo, sem âncora e sem chave da âncora; âncora
  sem selo e âncora com chave errada; execução legítima com recibo e testemunha; recibo conferido com
  chaves erradas; journal reescrito e recadeado (passa em `verify-journal`, é recusado em
  `verify-receipt`); registro de consumo truncado (`L0002`) e cauda rasgada preservada; cota dentro
  da execução, entre execuções e com executores concorrentes; registro de cotas adulterado; grafo
  exponencial de políticas; entrada maior que o teto com zero inferências pagas; servidor MCP que
  tenta escrever fora da caixa.
- `crates/athc/tests/sprint1.rs`: cota e combustível nos dois runtimes, com o journal do ARX e o do
  Python iguais byte a byte.
- Testes de unidade em `arx` (`anchor`, `grant`, `receipt`, `quota`, `sandbox`). Os da caixa sobem
  processos reais e são pulados onde o núcleo não tem Landlock.

## 3. O que não entrou e o que continua aberto

Em relação ao que o plano do Sprint 1 descrevia:

1. **Teto estático de entrada em bytes: não feito.** O que existe é a reserva em tempo de execução
   sob `prod`. O pior caso estático da E6 continua podendo ser otimista; a execução é recusada antes
   de pagar, mas o certificado de custo não ficou mais forte.
2. **Achado novo, corrigido depois deste sprint.** Em `examples/sprint1/entrada.ath`, o pior caso
   estático da E6 (74 tokens) ficava abaixo da estimativa do próprio runtime (87): a moldura do
   prompt não era coberta pela regra de "8 de cabeçalho e 4 por campo". Corrigido em
   [E6-ENTRADA.md](E6-ENTRADA.md).
3. **Cotas.** O registro de cotas não é ancorado: quem escreve no disco pode voltá-lo a um estado
   anterior válido. Chamadas refeitas por retomada não entram na contagem em memória. O runtime
   Python só tem a contagem em memória. A cota é por ferramenta; não há cota por soma de valores nem
   a forma de política `quota … within` esboçada no plano.
4. **Caixa MCP.** Landlock não separa usuário e filtra portas, não destinos: "rede só para os hosts
   declarados" não foi entregue, só o corte total. Sem Landlock no núcleo, `prod` recusa subir o
   servidor; `dev` segue sem caixa, como antes.
5. **Âncora.** Continua sendo o serviço de teste (`ath-world`); não há âncora em SQLite ou S3, nem
   época na fotografia, nem recusa de fotografia v1 sob `prod`. A chave do executor continua em
   arquivo.
6. **E8, restante.** O aninhamento de expressões que estoura a pilha não foi tratado.
7. **Journal.** Continua uma cadeia sem chave; quem o liga ao executor é o recibo. Um journal sem
   recibo vale o que valia antes.

Correção ao relatório da auditoria (achado T-4): `lock_ledger` só descartava uma última linha
**incompleta**. Uma linha completa corrompida já falhava fechada (`L0001`). O problema real era a
perda silenciosa da cauda e a falta de sincronização do diretório, e foi isso o que mudou.

## 4. Códigos novos

`C0003` políticas grandes demais · `L0010` perfil `prod` sem âncora ou sem a chave dela · `L0011`
resposta da âncora sem selo válido · `L0012` perfil `prod` sem recibo · `Q0001` registro de cotas
adulterado · `Q0002` falha de escrita no registro de cotas · `Q0003` programa com cota sem
`--quotas` sob `prod` · `R0113` combustível das políticas esgotado · `R0654` caixa do servidor MCP
não pôde ser montada · `R0660` cota excedida · `R0661` registro de cotas indisponível.

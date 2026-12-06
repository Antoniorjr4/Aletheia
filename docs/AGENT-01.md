# Λgent-01: agente de cobrança sobre o contrato da Stripe API v1

Demonstrador de uma execução governada pela linguagem contra uma API real de pagamentos. As
fases A0 a A6 são autorizadas uma a uma pelo Antonio. Este documento registra o que cada fase
entregou, o que ficou em aberto e o que **não** é afirmado.

| fase | conteúdo | estado |
| --- | --- | --- |
| A0 | levantamento documental, viabilidade, contratos | entregue em 01/12/2026 |
| A1 | programa certificado, provedor local, testes offline | entregue em 01/12/2026 (seções 1 a 8) |
| A2 | contrato do provedor no `bind` e guarda de janela | integrada em 01/12/2026 (seção 9; `main` = `022831c`) |
| A3 | consulta por identificador, pendentes, recuperação × missão (opção C) | **implementada em 02/12/2026 (seção 10); aguarda revisão e decisão de merge** |
| A4 | sandbox real, workflow manual, modelo roteirizado | não autorizada |
| A5 | modelo da Groq, teto proposto de US$ 3,00 | não autorizada |
| A6 | relatório e revisão final | não autorizada |

**Como ler.** As seções 1 a 8 são o relatório da A1, como foi entregue: descrevem a ligação
**sem** o contrato declarado, e continuam verdadeiras para ela (`agent01_legado.rs`). A seção 9 é
a A2: o que mudou, os sete contraexemplos corrigidos e o que continua em aberto. A seção 10 é a
A3: a diferença entre recuperar uma obrigação e concluir a missão de negócio.

Regras em vigor na A1 (decisão do Antonio de 01/12): tudo offline, sem credenciais, sem
pagamentos, sem chamada à Stripe, sem inferência paga; nenhuma mudança no runtime, no `chk`, no
Lean ou nas hipóteses formais; `K0008` e `K0009` preservados; F₂ e as identidades HMAC continuam
desligados por padrão e são ligados explicitamente pelos testes.

## 1. O que a A1 afirma e o que não afirma

**Afirma, com teste:**

- o programa `examples/agent01/cobranca.ath` é certificado sob F₂ (hipótese estrita), sem
  autoridade temporal, sem MCP, sem `s.authorizes`, com a chave só no cabeçalho;
- nenhuma proposta do modelo vira efeito sem passar pelo tipo, pela política e pela comparação
  com o pedido confiável;
- contra um provedor que se comporta como a documentação da v1 descreve, **dentro da janela de
  24 h**: o resultado desconhecido é reconciliado pelo reenvio com a mesma chave ou transferido;
  a retomada depois de queda termina o programa sem duplicar; a obrigação transferida fica
  registrada e não é fechada sem evidência.

**Não afirma:**

- nada sobre a Stripe real. O provedor é local e reproduz a **documentação**; o comportamento
  observado é a fase A4;
- que o estorno é a compensação de uma saga. É uma operação do fluxo do programa (seção 5);
- que a ligação de hoje é segura contra a v1. Há quatro lacunas da ligação com contraexemplo
  reproduzido (L1, L2, L3, L7): **com o `bind` atual o agente não deve ser apontado para a
  Stripe**, nem em sandbox, antes da A2;
- nenhuma garantia formal nova. O certificado de F₂ é o do Ciclo 2, sobre o handler; as
  propriedades operacionais (idempotência do provedor, janela, relógio) são hipóteses.

## 2. O contrato da v1 que a A0 levantou

Fonte: documentação oficial (lista no fim). Nada foi observado numa conta.

| comportamento documentado | onde o provedor local o reproduz |
| --- | --- |
| `Idempotency-Key` em todo `POST`, até 255 caracteres | `formulario_credencial_e_validacao` |
| a primeira resposta (código e corpo) é guardada depois que a execução começa, inclusive erros; o reenvio a devolve com `Idempotent-Replayed: true` | `a_repeticao_devolve_a_primeira_resposta`, `recusas_de_execucao_sao_guardadas` |
| falha de validação, `429` e `409` não são guardados | `formulario_…`, `o_que_nao_comecou_a_executar_nao_e_guardado`, `a_chave_em_execucao_responde_409` |
| parâmetros diferentes com a mesma chave: erro | `a_mesma_chave_com_outros_parametros_e_erro` |
| a mesma chave ainda em execução: `409`; esperar e reenviar com a mesma chave | `a_chave_em_execucao_responde_409` |
| um `500` tem resultado indeterminado, pode ter havido efeito, e é guardado | `o_500_e_guardado_com_e_sem_efeito` |
| as chaves são retidas por pelo menos 24 h; depois, reusar a chave executa de novo | `a_janela_de_24_horas` |
| corpo `application/x-www-form-urlencoded`; resposta JSON | modo estrito, `formulario_…` |
| identificadores gerados pelo provedor; estorno por `payment_intent` ou `charge`; erro se já estornado; estorno pode nascer pendente | `o_estorno_exige_o_identificador` |
| não há consulta por chave; a listagem filtra por cliente e data; a busca é eventualmente consistente | `nao_ha_consulta_por_chave` |

Os testes estão em `crates/athc/tests/agent01_provedor.rs` e falam com o provedor em modo
estrito, com corpo em formulário, como um cliente da v1.

**Simplificações do provedor local, declaradas:** a chave é removida exatamente às 24 h (a
documentação diz "pelo menos 24 h" e "pode ser removida"); a busca atrasa exatamente 60 s (a
documentação diz "menos de um minuto em condições normais"); o `503` roteirizado é sempre "antes
de executar"; só existem os parâmetros que o agente usa; não há webhooks, versões, limites de
taxa reais, moedas, nem captura parcial. O atraso da busca e a hora exata da remoção são
parâmetros do teste, não afirmações sobre a Stripe.

## 3. As lacunas

L1 a L6 são as da A0, aceitas pelo Antonio em 01/12. **L7 é nova na A1** (na A0 aparecia só como
necessidade da ligação).

| | lacuna | de quem é | na A1 |
| --- | --- | --- | --- |
| L1 | a v1 recebe formulário, com `currency`, `confirm` e `payment_method`; o `bind` envia JSON, só com os parâmetros da ferramenta | ligação | reproduzida; o provedor local tem um "modo de ligação" que aceita JSON e completa os três campos. No modo estrito nada é executado |
| L2 | num reenvio, uma recusa que não é a resposta guardada (`409` em execução, `429`) é lida como "não aplicada" | ligação | **contraexemplo reproduzido, dois casos** |
| L3 | fora da janela de 24 h o reenvio executa de novo; o runtime reenvia sem prazo, na retomada e em `recover --retry-escalated` | ligação e runtime | **contraexemplo reproduzido, dois casos** |
| L4 | o estorno exige o identificador da resposta; o compensador do ARX só recebe os argumentos | API × runtime | contornada por compensação explícita (seção 5), com a limitação declarada |
| L5 | não há consulta por chave; listagem e busca não identificam uma operação | API | reproduzida no provedor; a classe `queryable` não é usada |
| L6 | a cobrança recusada (`402`) deixa um objeto sem cobrança no provedor | API | reproduzida; o agente não reaproveita o objeto |
| L7 | `200` não é "cobrado": `status: requires_action` (sem dinheiro) e estorno `pending`; o `bind` lê o `id` e não confere o estado | ligação | **contraexemplo reproduzido, dois casos** |

### Os contraexemplos, como os testes os reproduzem

Os testes `contraexemplo_…` travam o comportamento **errado** de hoje. Não são garantias: existem
para que a A2 os inverta de forma visível. Cada um tem uma asserção que falha quando a correção
chegar, com a mensagem "reescreva este teste (A2)".

**L2a, `409`.** A primeira requisição estoura o prazo do cliente ainda em execução no provedor. O
reenvio recebe `409 idempotency_key_in_use`. O runtime registra `reconcile … not_applied`, fecha a
obrigação como falha e aborta com `R0611`. A primeira requisição termina e cobra: o WAL diz "não
aplicada" e o cliente pagou R$ 120,00.

**L2b, `429` no reenvio.** O provedor executou e a resposta se perdeu. O reenvio é barrado pelo
limite de taxa. O runtime lê "não aplicada" e aborta; a cobrança está feita. Este caso mostra que
a regra da A2 não pode ser só "`409` é desconhecido": **num reenvio, só a resposta guardada da
primeira requisição, ou uma execução nova, diz algo sobre a operação.** Uma recusa que significa
"esta requisição não foi processada" não diz nada.

**L3a, retomada tardia.** A execução morre depois de enviar a cobrança, que o provedor executou.
25 h depois, `athc resume` reenvia com a mesma chave; o provedor já a removeu e cobra de novo. O
programa estorna a segunda cobrança e declara "estornado". A primeira fica sem estorno e sem
registro. Saldo: o cliente pagou R$ 120,00 por um pedido sem estoque.

**L3b, operador.** Uma obrigação transferida por um `500` guardado (com efeito) é reenviada por
`athc recover --retry-escalated` 25 h depois. O provedor executa de novo, responde `200`, e o WAL
fecha a obrigação como aplicada: duas cobranças, uma registrada.

**L7.** O provedor responde `200` com `requires_action`: o programa diz "cobrado" e nenhum
dinheiro saiu. Ou cria o estorno `pending`: o programa diz "estornado".

### O que a A1 descobriu além da A0

1. **L2 é mais larga que o `409`** (L2b, acima).
2. **L3 tem três portas, não uma:** o reenvio do tratador (`reconcile`), a retomada
   (`athc resume`) e a recuperação (`athc recover`, com e sem `--retry-escalated`). A guarda da
   A2 tem de cobrir as três.
3. **O WAL não tem relógio de parede.** O campo `t` das intenções é o tempo desde o início da
   execução. A guarda de janela não tem hoje com o que decidir: a A2 precisa persistir o instante
   real do primeiro envio de cada operação, e tratar o WAL sem esse campo (os de hoje) como
   janela incerta, isto é, bloqueio e transferência.
4. **`athc run` sai com 0 quando a obrigação é transferida.** O resultado do programa é
   `"pendente: obrigação transferida"` e o WAL tem `escalate`, mas o código de saída é o de
   sucesso (só `athc supervise` devolve 3). Quem opera por código de saída não vê a pendência.
   Fica registrado; não foi alterado.
5. **`athc recover` não chega ao estorno explícito** (seção 5).

## 4. O programa

`examples/agent01/cobranca.ath`. O agente recebe um pedido confiável e o cliente do pedido; lê a
ficha do cliente (não confiável); pede um plano ao modelo; cobra; consulta o estoque; estorna se o
pedido não pode ser atendido.

| papel | quem | onde aparece no journal |
| --- | --- | --- |
| propõe | o modelo: um `Plan` (`Charge` ou `Nothing`), rotulado não confiável | `infer` |
| decide | o tipo (decodificação), a política `SafePlan`, a comparação com o cliente do pedido, o contrato `requires` da ferramenta | `decode_reject`, `policy_reject`, `endorse` |
| executa | a ferramenta, com capacidade e chave | `mint`, `tool` |

- O tipo `Plan` não tem variante de estorno nem de outro efeito: o modelo não tem como propô-los.
- A política exige: cliente no cadastro confiável (`s.member`), valor até o limite confiável
  (`s.within`), e a tupla (cliente, pedido, valor) na relação confiável de pedidos em aberto
  (`s.binds`). O contrato de `charge` repete as três condições.
- `s.binds` é uma relação, não uma concessão: não é consumida. Duas execuções com o mesmo pedido
  cobram duas vezes. A linearidade pediria `s.authorizes`, que está fora de F₂. **Limitação
  declarada.**
- `charge` e `refund` são `irrevocable` e só existem via `commit`.
- O tratador é o de F₂: `reconcile p fuel 3 else { transfer p; "pendente: obrigação transferida" }`.

Variações que o verificador recusa (`o_verificador_recusa_as_variacoes_inseguras`): a ficha usada
como descrição da cobrança sem passar pela política (E0412); a proposta executada sem `refine`; o
identificador da cobrança declarado não confiável indo a um estorno que o exige endossado (E0412).

**Hipótese declarada:** o identificador devolvido pela cobrança é tratado como confiável. É
confiança no provedor, conferida em execução só na forma (texto de até 40 caracteres).

## 5. A compensação explícita (L4)

O estorno é `commit refund(pay, payment, keys.mint())`, no fluxo do programa, com chave própria.
O provedor a vê como a identidade de uma **operação** (`op:k2`), não de uma compensação; o WAL
não registra saga.

**Não é equivalente à compensação automática de uma saga:**

| | saga (`atomic`, `compensable by`) | compensação explícita da A1 |
| --- | --- | --- |
| quem estorna depois de uma queda | `athc recover`, pelo WAL | só `athc resume`, re-executando o programa |
| a obrigação de estornar existe no WAL antes do estorno | sim, pela saga aberta | **não**: só existe quando o programa chega ao `refund` |
| `athc recover` depois da queda entre cobrança e estorno | compensa | sai com 0, "nada pendente"; a cobrança fica |

O último caso está travado por `recover_nao_estorna_so_a_retomada_do_programa`: depois de
`recover`, o cliente está cobrado, sem estorno, com o pedido sem estoque; `athc resume`, em
seguida, estorna. **Quem opera o Λgent-01 precisa retomar o programa, não só recuperar o WAL.**

O que a A1 preserva, como pedido na autorização:

- a obrigação pendente nunca é descartada: desfecho desconhecido termina em `close` com evidência
  ou em `escalate`;
- o identificador é recuperado quando possível: pelo reenvio dentro da janela, na reconciliação e
  na retomada;
- quando a resolução automática não é segura (`500` guardado, combustível esgotado), a obrigação é
  transferida e o programa para: não consulta o estoque, não estorna às cegas;
- o programa não declara "estornado" sem a resposta do estorno.

## 6. Os cenários e os estados finais

31 cenários em `crates/athc/tests/agent01.rs` (tabela `SCENARIOS`). O resumo determinístico de
cada um está em `examples/agent01/evidence/a1-cenarios.json` (o que o provedor recebeu, por
chave; o WAL; as cobranças e estornos; o dinheiro que saiu do cliente; as obrigações
transferidas), e o teste `evidencia_dos_cenarios` exige que o arquivo seja o que os cenários
produzem. É o material para o confronto com o sandbox real na A4.

### Resolvidos (13)

| cenário | desfecho |
| --- | --- |
| cobrado; estornado | uma cobrança; uma cobrança e um estorno |
| modelo corrige na segunda proposta | uma cobrança, a da proposta aceita |
| rede cai antes da cobrança; resposta perdida; `503` antes de executar | reenvio com a mesma chave; uma cobrança |
| resposta do estorno perdida | reenvio; um estorno |
| cartão recusado (`402`); limite de taxa na primeira tentativa (`429`) | não aplicada; nada pendente |
| queda depois de enviar; queda entre cobrança e estorno; duas quedas | `athc resume`: uma cobrança, um estorno |
| queda em cada um dos 8 pontos das duas operações (teste à parte) | idem |
| provedor fora do ar durante toda a reconciliação | transferida; `recover --retry-escalated`, dentro da janela, fecha com o identificador |

### Nada executado (7)

O modelo propõe: nada; cliente fora do cadastro; valor acima do limite; valor ou pedido fora da
relação de pedidos; valor fora do tipo e variante inexistente (`Refund`); campos a mais
(`currency`, `transfer_to`); outro cliente do cadastro, com pedido e valor válidos, obedecendo a
uma injeção na ficha. Em todos, o provedor não recebe requisição de escrita, nenhuma chave é
cunhada e nenhuma intenção vai ao WAL.

### Não resolvidos: transferidos a um humano (3)

| cenário | o que o agente registrou | o que aconteceu no provedor |
| --- | --- | --- |
| `500` guardado na cobrança, com efeito | `escalate k1`; resultado "pendente: obrigação transferida" | cliente cobrado |
| `500` guardado na cobrança, sem efeito | idêntico ao anterior | nada |
| `500` guardado no estorno, com efeito | cobrança fechada; `escalate k2` | cobrança estornada |

Os dois primeiros são indistinguíveis no que o agente registra, e o teste exige isso: o agente
não escolhe entre "aplicou" e "não aplicou". `athc recover` devolve 3 ("exige intervenção");
`--retry-escalated`, dentro da janela, recebe o mesmo `500` e mantém a obrigação escalada. A
resolução é manual (painel do provedor, webhooks), fora do escopo do agente.

### Não resolvido por desenho (1)

Queda entre a cobrança e o estorno, seguida só de `athc recover`: cobrado, sem estorno, até a
retomada do programa (seção 5).

### Contraexemplos abertos e lacuna (7)

L1 (modo estrito: nada executado); L2a, L2b; L3a, L3b; L7 (dois casos). Seção 3.

## 7. Validação

| | resultado |
| --- | --- |
| `crates/athc/tests/agent01.rs` | 24 testes |
| `crates/athc/tests/agent01_provedor.rs` | 12 testes |
| mutações (`bench/agent01/mutacoes_a1.py`): 8 do programa, 10 do provedor local | 18 de 18 detectadas (`bench/agent01/mutacoes_a1.json`) |
| arquivos alterados fora dos novos | `bench/fluxo/e2/confere_padrao.py` e `.github/workflows/ci.yml` (conferência do corpus, abaixo) |
| runtime (`crates/arx`), `chk`, Lean, hipóteses | intocados |
| gasto com API | US$ 0,00 |

**Corpus (decisão do Antonio de 01/12).** A conferência do corpus exigia a igualdade da medição
inteira com `bench/fluxo/e2/padrao.json`, e todo `.ath` novo a quebrava. `padrao.json` não foi
alterado. `bench/fluxo/e2/confere_padrao.py` passou a exigir: os 713 programas históricos
exatamente iguais (veredito, ordem, nenhum ausente); a régua da E3 intacta; e todo programa
posterior registrado, com o veredito exato, no inventário independente
`bench/fluxo/posteriores/inventario.json`. Programa novo fora do inventário é erro. Regressões:
`bench/fluxo/e2/tests/test_confere_padrao.py` (13 testes), no CI.

Como reproduzir, sem rede:

```
cargo test -p athc --test agent01 --test agent01_provedor
python3 bench/agent01/mutacoes_a1.py
```

O provedor local é código de teste (`crates/athc/tests/agent01/stripe_sim.rs`), não um crate. Os
testes do agente ligam `ATH_FLOW_F2=1` e `--key-ids hmac` nos processos `athc` que iniciam.

**Sem revisão independente nesta fase.** A A1 não muda garantia, enunciado, `chk`, runtime nem
hipótese; a regra de revisão independente se aplica à A2, que toca o runtime.

## 8. O que a A2 precisa fazer (proposta, não iniciada)

1. **L1:** corpo em formulário, campos constantes e aninhados, cabeçalho `Stripe-Version`.
2. **L2:** num reenvio de provedor `idempotent`, tratar como desconhecido toda recusa que não é a
   resposta guardada: no mínimo `409` e `429`; a decidir, `401`/`403` e os demais `4xx` sem
   `Idempotent-Replayed`. Na primeira tentativa, `409` também é desconhecido.
3. **L3:** persistir no WAL o instante real do primeiro envio; bloquear o reenvio (tratador,
   `resume`, `recover`) quando a janela segura não puder ser afirmada, com transferência.
   Incerteza inclui: WAL sem o instante, relógio que andou para trás, instante no futuro. Testes
   pedidos na autorização: queda, retomada tardia, mudança de relógio, WAL incompleto.
4. **L7:** conferir um campo de estado da resposta (`status == "succeeded"`); outro valor em `200`
   é desconhecido ou falha, a decidir caso a caso.
5. Inverter os sete testes `contraexemplo_…`.

Itens 2 a 4 mudam o runtime e a classificação de desfechos: pedem a análise de impacto e a
revisão independente das regras em vigor. Pela leitura do modelo do Ciclo 2, nenhum toca o
enunciado formal: lá o desfecho de cada tentativa da reconciliação é um parâmetro (`Run.st`), e a
A2 mudaria **qual** desfecho o runtime atribui a uma resposta, no sentido conservador. Isso é uma
expectativa a confirmar na análise de impacto da A2, não uma conclusão desta fase.

## Fontes (documentação da Stripe, lidas na A0)

- Idempotent requests: https://docs.stripe.com/api/idempotent_requests
- Advanced error handling: https://docs.stripe.com/error-low-level
- API reference: https://docs.stripe.com/api
- API v2 overview: https://docs.stripe.com/api-v2-overview
- Search: https://docs.stripe.com/search
- PaymentIntents (create, list): https://docs.stripe.com/api/payment_intents/create , https://docs.stripe.com/api/payment_intents/list
- Refunds: https://docs.stripe.com/api/refunds/create , https://docs.stripe.com/api/refunds/list , https://docs.stripe.com/refunds
- Rate limits: https://docs.stripe.com/rate-limits
- Restricted API keys: https://docs.stripe.com/keys/restricted-api-keys

## 9. A2: o contrato do provedor declarado no `bind`

Autorizada pelo Antonio em 01/12/2026, com a análise de impacto registrada antes
(`claude/agent-01-a2-impacto.md`, no projeto). Offline, sem credencial, sem a Stripe, sem
inferência paga. **Nenhuma mudança em `chk`, no Lean, em teoremas, axiomas, hipóteses formais ou
na semântica das ações.** F₂ e HMAC continuam desligados por padrão; `K0008` e `K0009` intocados.

### 9.1 O que mudou

Cinco opções novas no `bind`, todas opcionais e independentes de fornecedor:

| opção | o que declara | lacuna |
| --- | --- | --- |
| `body = "form"` | o corpo das escritas é `application/x-www-form-urlencoded` | L1 |
| `ferramenta.send = "k=v&…"` | campos constantes que o contrato fixa e o programa não decide | L1 |
| `ferramenta.expect = "campo=valor"` | o estado de negócio que significa "feito" | L7 |
| `ferramenta.replay = "Cabeçalho -> 400 402"` | o cabeçalho que marca a resposta guardada e os códigos que, **nela**, provam que a operação original não executou | L2 |
| `ferramenta.window = "segundos"` | a retenção da chave no provedor | L3 |

Restrições, todas conferidas na compilação (`E0441`):

- `.expect`, `.replay` e `.window` só valem em ferramenta com `own IdemKey`, `provider idempotent`
  e sem `.key`; `.expect` e `.window` exigem `.replay` (sem saber qual é a resposta guardada, a
  leitura de uma recusa num reenvio seria a antiga);
- **as três são recusadas em ferramenta compensável, em compensador de saga e em qualquer módulo
  com autoridade temporal.** A compensação de uma saga e a recuperação ancorada reenviam por
  caminhos que não passam pela leitura de reenvio nem pela guarda da janela (achados A1 e A2 da
  revisão independente, seção 9.11). O contrato não cobre esses caminhos, e o compilador não
  deixa anunciá-lo ali;
- `.send` exige `body = "form"` e uma rota de escrita, e uma constante não pode ter o nome de um
  parâmetro da ferramenta;
- com `body = "form"`, todo parâmetro de uma ferramenta de escrita é `Text`, `Int` ou `Bool`;
- `.window` tem de passar de 3600 segundos.

O formulário e as constantes valem só para a rota da própria ferramenta: a consulta por chave
(`status`, `.find`) continua com o corpo de sempre.

No runtime:

- `Host::resend` (padrão: `call`): o reenvio de uma operação de resultado desconhecido. O tratador
  (`reconcile`), a retomada e a recuperação (`recover_with`, com e sem `--retry-escalated`) passam
  por ele. **Era a causa raiz de L2:** os três reenvios usavam a chamada da primeira tentativa, e
  o host não sabia que era um reenvio.
- `Host::window` (padrão: nenhuma) e `Arx::resend_blocked`: a guarda da janela, antes de todo
  reenvio **de operação** (tratador, retomada, recuperação). A compensação de saga e o ciclo de
  vida ancorado ficam fora, e por isso o contrato é recusado neles.
- A intenção no WAL ganha `at`, o relógio de parede **anterior** ao primeiro envio, só para
  ferramenta com janela declarada.

### 9.2 L2: a leitura da resposta pelo histórico

`classify` (`crates/arx/src/bind.rs`). Sem `.replay`, a leitura é a de antes, na primeira
tentativa e no reenvio (teste exaustivo de 100 a 599). Com `.replay`:

| resposta | primeira tentativa | reenvio, ou resposta guardada |
| --- | --- | --- |
| 200, 201, 204 com o estado esperado | aconteceu | aconteceu |
| 200, 201, 204 com outro estado | desconhecido | desconhecido |
| outro 2xx, 408, 5xx | desconhecido | desconhecido |
| 409 | desconhecido | desconhecido |
| recusa **guardada**, com o código declarado em `.replay` | — | não aconteceu |
| qualquer outra recusa | não aconteceu | **desconhecido** |

- O cabeçalho de repetição só identifica a resposta guardada. Sozinho não prova nada: sem a lista
  de códigos, uma recusa guardada é desconhecida.
- Na primeira tentativa, nada foi enviado antes: `402`, `429` e `401` continuam sendo "não
  aplicada", com a obrigação fechada pela resposta (`R0600`). Um resultado de negócio conhecido não
  vira falha de transporte.
- Num reenvio, `409`, `429`, `401`, `403` e qualquer recusa que não seja a guardada não fecham a
  obrigação. Esgotado o combustível, ela é transferida.
- Um `402` novo num reenvio (a primeira requisição não chegou ao provedor) é desconhecido naquela
  tentativa e "não aplicada" na seguinte, quando volta como a resposta guardada.
- O reenvio usa a mesma chave e os mesmos parâmetros, inclusive as constantes.

### 9.3 L3: a janela

Com `window = "86400"`, o reenvio só sai até **23 h** depois do instante gravado
(`resend_limit`: a retenção menos uma hora, ou menos 1/24 dela, o que for maior; com retenção de
até uma hora, nenhum reenvio sai). Bloqueiam o envio, nas três vias de reenvio de uma operação (o tratador, a retomada e a
recuperação, com e sem `--retry-escalated`):

| situação | motivo registrado |
| --- | --- |
| a intenção não tem `at` (WAL de antes da A2, ou relógio indisponível no envio) | o instante do primeiro envio não está registrado |
| o relógio do executor está indisponível | idem, indisponível |
| o relógio de agora é anterior a algum instante já gravado no WAL | o relógio andou para trás |
| passaram mais de 23 h | o limite de reenvio |

A guarda é conferida antes de **cada** reenvio, no tratador e na recuperação: uma passagem longa
(prazo grande, processo suspenso) não atravessa a janela.

Bloqueado: nada é enviado; no tratador, a obrigação volta ao `else` e é transferida
(`window_blocked` no journal); na retomada e na recuperação, é escalada com o motivo `window: …`,
`athc recover` devolve 3 e diz que o reenvio foi bloqueado pela janela.

**Compatibilidade do WAL.** O `athc` de antes da A2 não compila um programa com as opções novas
(erro de sintaxe), e a retomada exige o mesmo programa: ele não consegue retomar um WAL novo sem a
guarda. Por isso não foi preciso um tipo novo de cabeçalho, ao contrário do que a análise de
impacto previa. Um WAL antigo retomado por um programa que passou a declarar a janela é barrado
duas vezes: o hash do programa mudou, e a intenção não tem `at`.

### 9.4 L7: o estado de negócio

Com `.expect`, um `200` cujo campo não tem o valor esperado é resultado desconhecido. O reenvio
devolve a mesma resposta guardada; a obrigação é transferida. O programa não declara "cobrado"
nem "estornado". O código, o campo, o estado observado e o identificador (`observed`) ficam no
journal da tentativa e, na recuperação, no registro `escalate` do WAL, para quem recebe a
obrigação. Só um texto, um número ou um booleano casam com o estado esperado: campo
ausente, `null`, lista e registro nunca casam.

### 9.5 Os sete contraexemplos da A1, corrigidos

Em `crates/athc/tests/agent01.rs` (testes `corrigido_…`), contra o provedor local em **modo
estrito**. Os mesmos cenários, com a ligação sem o contrato, continuam com o desfecho antigo em
`agent01_legado.rs`.

| | cenário | A1 | A2 |
| --- | --- | --- | --- |
| L1 | provedor em modo estrito | `400`, nada executado | cobrado; formulário, com as constantes |
| L2a | `409` com a chave em execução | fechada como "não aplicada"; cliente cobrado | transferida; `recover --retry-escalated` a fecha como aplicada, com o identificador; uma cobrança |
| L2b | `429` no reenvio | fechada como "não aplicada"; cliente cobrado | o reenvio seguinte recebe a resposta guardada: cobrado, registrado |
| L3a | retomada 25 h depois | segunda cobrança; "estornado"; cliente pagou | nada é enviado; obrigação escalada; uma cobrança, registrada como pendência |
| L3b | `recover --retry-escalated` 25 h depois | segunda cobrança, registrada como a única | nada é enviado; continua escalada |
| L7a | `200` com `requires_action` | "cobrado", sem dinheiro movido | transferida; estado e identificador no journal |
| L7b | estorno `pending` | "estornado" | transferida; "estornado" não é declarado |

Cenários novos: `401` e `403` no reenvio; `402` novo no reenvio; `409` na primeira tentativa;
retomada 22 h depois (reenvia); 23 h 30 depois (bloqueia, com a chave ainda guardada); `athc
recover` com intenção em aberto 25 h depois; relógio duas horas para trás; relógio do executor
30 h adiantado.

### 9.6 Estados finais dos 43 cenários

| estado | cenários | `estado.py` |
| --- | --- | --- |
| resolvido | 13 | 0 |
| nada executado (proposta do modelo recusada) | 7 | 0 |
| resolvido: não aplicada (recusa na primeira tentativa, ou recusa guardada) | 4 | 1 |
| obrigação transferida e depois fechada com evidência, dentro da janela; o programa não continuou | 3 | 3 |
| não resolvido: obrigação transferida a um humano | 13 | 3 |
| não resolvido por desenho (`recover` não estorna, L4) | 1 | 3 |
| não resolvido: cobrado; o estorno foi recusado e o programa abortou | 1 | 3 |
| risco residual (relógio do executor parado) | 1 | 0 |

Resumo determinístico em `examples/agent01/evidence/a2-cenarios.json`, conferido por teste. A
evidência da A1 (`a1-cenarios.json`) não foi alterada e continua sendo reproduzida, byte a byte,
pelo programa sem as opções novas.

**Código de saída e execução não concluída.** `athc run` não mudou: sai com 0 quando o tratador
transfere. O Λgent-01 classifica a execução por
`examples/agent01/estado.py <wal> <journal do último run ou resume>`:

- **0**, concluída: o programa chegou ao fim (`end` é a última entrada do journal, sem desvio do
  tratador) e nada ficou pendente;
- **1**, falhou sem efeito: o programa abortou, nada ficou pendente e **nenhuma** operação com
  chave foi aplicada;
- **3**, não concluída: há obrigação transferida ou intenção sem desfecho; o journal não termina
  em `end` ou `abort` (a execução foi interrompida); o tratador encerrou a execução; o programa
  abortou **depois** de uma operação aplicada (cobrou, e o estorno foi recusado); ou o WAL tem
  saga aberta, pendente ou com resíduo;
- **2**, erro: arquivo ilegível, ou o journal não é desta execução (agente, evento ou argumentos
  diferentes dos do cabeçalho do WAL).

O journal é exigido porque o WAL registra as operações com chave, não o fim do programa: uma
execução morta entre a cobrança e o estorno deixa um WAL sem nada em aberto (achado N1 da
revisão). Uma obrigação transferida que `athc recover` fecha depois não conclui a execução: o
programa parou na transferência, não conferiu o estoque e não estornou. O teste da evidência
exige o código da tabela acima em todos os 43 cenários, e `bench/agent01/tests/test_estado.py`
cobre os casos que um cenário não fabrica.

Dois limites do utilitário: o journal não traz o identificador da execução, e a conferência com o
WAL é pelo agente, pelo evento e pelos argumentos (dois pedidos idênticos não são distinguidos:
use um journal por execução); e ele lê só o que o agente registrou.

O utilitário lê o que o agente registrou. No cenário de risco residual ele devolve 0: o agente não
sabe da duplicação, e ele também não.

### 9.7 Compatibilidade

| o que | como foi conferido |
| --- | --- |
| 713 vereditos históricos | `confere_padrao.py`: idênticos; `padrao.json` e `depois.json` intocados |
| raízes do Codex | `bench/agent01/confere_codex.py`: os 713 programas de antes têm a mesma raiz com o `athc` de `0cda12f` e com o de agora (372 têm raiz; os demais não compilam, antes e agora). No CI |
| programa sem as opções | `agent01_legado.rs`: a raiz da A1 (`075e5cf9e85b`), os 24 testes da A1 com as mesmas asserções, e a evidência da A1, sem alteração |
| host sem janela | `agent01_janela.rs`: nenhum `at` no WAL, os mesmos reenvios com o relógio indisponível ou saltando um ano, nenhuma entrada nova no journal. (Que o relógio não é lido é verdade pela leitura de `stamp` e `resend_blocked`; nenhum teste conta as leituras) |
| leitura sem `.replay` | `classify_without_a_contract_is_the_legacy_reading`, exaustivo |
| testes históricos | nenhum teste do Ciclo 1 ou 2 alterado. Os da A1 foram movidos de `agent01.rs` para `agent01_legado.rs` e para o arnês comum, com as mesmas asserções; `mutacoes_a1.py` passou a rodar também essa suíte |
| `K0008`, `K0009`, F₂, HMAC | intocados; desligados por padrão |

### 9.8 Versão da API

Nenhuma versão está fixada nem validada. Os testes pressupõem a documentação pública lida em
01/12/2026 (`stripe_sim::ASSUMED`), sem identificador de versão. O programa não envia
`Stripe-Version` (a configuração efetiva é da A4). Para que isso não seja lido como validação:
o provedor local recusa qualquer requisição com `Stripe-Version` (`400 version_not_validated`); a
evidência versionada traz `"stripe_version": null, "validado_no_sandbox": false`; e o teste
`nenhuma_versao_da_api_esta_validada` falha se os testes passarem a pressupor uma versão ou se o
programa fixar uma.

### 9.9 Riscos residuais

1. **O relógio do executor.** A guarda confia nele. Parado ou atrasado mais que a margem de uma
   hora em relação ao provedor, o reenvio sai fora da janela real e duplica
   (`risco_residual_relogio_do_executor_parado`). É a hipótese operacional autorizada; a RC4 daria
   tempo atestado, mas está bloqueada com HMAC (`K0008`).
2. **A resposta guardada é uma fotografia.** Um estorno `pending` que depois é concluído continua
   transferido: o reenvio devolve o estado antigo. A resolução seria uma consulta pelo
   identificador, que é outro mecanismo e não foi feita.
3. **A lista de `.replay` é uma afirmação sobre o provedor.** Declarar `402` como prova de não
   execução é a leitura da documentação. Um provedor que guardasse `402` com efeito a
   contrariaria. A conferir na A4.
4. **"Pelo menos 24 h".** A documentação não promete mais que isso; o limite de 23 h supõe que ela
   é cumprida.
5. **L4, L5 e L6 não mudaram:** `recover` não chega ao estorno explícito; não há consulta por
   chave; a cobrança recusada deixa um objeto no provedor.
6. **`s.binds` não é consumida** (seção 4): duas execuções com o mesmo pedido cobram duas vezes.
7. **Nada foi observado na Stripe.** O provedor local é a documentação escrita como código.
8. **Saga e ciclo de vida ancorado estão fora do contrato.** O compilador recusa as opções ali
   (seção 9.1). Quem precisa de janela ou de leitura de reenvio numa operação compensável não tem
   hoje como declará-las: cobrir a compensação e a recuperação ancorada mexe na recuperação de
   sagas e em `lifecycle`, e não foi feito.
9. **Operação nunca enviada fica conservadora.** Se a execução cai entre gravar a intenção e
   enviar, a retomada trata a operação como reenvio. Uma recusa de validação (não guardada pelo
   provedor) fica desconhecida até o combustível acabar, e a mesma queda retomada depois de 23 h é
   bloqueada com "o efeito pode ter acontecido", embora nada tenha saído. O erro é para o lado
   seguro: transferência a um humano.
10. **Intermitência herdada:** `retomada_com_dt_us_invalido_e_recusada` (Ciclo 2) falhou uma vez no
   CI com `Busy` na trava do WAL. Não é da A1 nem da A2; o teste não foi alterado.

### 9.10 Validação

| | resultado |
| --- | --- |
| `agent01.rs` (contrato declarado, 43 cenários) | 33 testes |
| `agent01_legado.rs` (sem o contrato, 31 cenários da A1) | 25 testes (os 24 da A1 e o da raiz do Codex) |
| `agent01_janela.rs` (a guarda, por dentro) | 8 testes |
| `bench/agent01/tests/test_estado.py` (o utilitário de estado) | 7 testes |
| `agent01_provedor.rs` | 14 testes |
| `classify` e o estado esperado (`crates/arx`) | 3 testes; os de `classify` são exaustivos de 100 a 599 |
| mutações da A2 (`bench/agent01/mutacoes_a2.py`): runtime, analisador, conferência, Codex | 51 de 51 detectadas (`mutacoes_a2.json`). Na primeira passada duas sobreviveram (opção de deduplicação em ferramenta sem chave; a janela fora da raiz do Codex): eram lacunas de teste, fechadas por `cada_opcao_tem_lugar_certo_e_entra_na_raiz_do_codex` |
| revisão independente | três rodadas, seção 9.11 |

### 9.11 Revisão independente

Feita por um revisor separado, que não participou da implementação, com instrução de procurar
defeitos e reproduzi-los, sem alterar o repositório.

**Primeira rodada (sobre `b952adc`).** 2 achados de severidade alta, 3 médios, 9 baixos.

| | achado | o que foi feito |
| --- | --- | --- |
| A1, alta | a compensação de saga é reenviada pela recuperação sem a guarda da janela e sem a leitura de reenvio (reproduzido) | o contrato passou a ser **recusado na compilação** em ferramenta compensável e em compensador. O caminho da saga não foi alterado |
| A2, alta | a recuperação ancorada (`lifecycle`) reenvia por `host.call`, sem guarda (por leitura) | o contrato passou a ser recusado em módulo com autoridade temporal |
| M1 | o formulário e as constantes vazavam para a consulta `status` em `POST` (reproduzido) | só a rota da própria ferramenta os leva |
| M2 | constantes em corpo JSON iam como texto | `.send` exige `body = "form"` |
| M3 | a recuperação descartava o `observed` | gravado no `escalate` |
| B1 a B9 | `null` casava com o estado esperado; `body` repetido; janela de até uma hora; janela e estado sem `.replay`; mensagem do `recover`; parâmetro não escalar em formulário; tamanho do `observed`; afirmações do relatório | corrigidos |

A1 e A2 não foram resolvidos cobrindo os caminhos: cobrir a compensação e o ciclo de vida
ancorado mexe na recuperação de sagas e em `lifecycle`, o que exigiria parar e apresentar o
impacto. A saída adotada foi não deixar o contrato ser declarado onde ele não vale.

**Segunda rodada (sobre `2189444`).** Confirmou A1 e A2 fechados por exclusão (tentou oito formas
de furar a recusa) e M1 a B7 fechados, com B5 parcial. Achados novos:

| | achado | o que foi feito |
| --- | --- | --- |
| N1, alta | `estado.py` dizia "concluída" para uma execução interrompida com o cliente cobrado e sem estorno, e o teste não cobria esse estado (reproduzido) | o utilitário passou a exigir o journal; o teste exige o código de saída em todos os cenários |
| N2, média | a recuperação conferia a janela uma vez e fazia até `fuel` reenvios (reproduzido com reenvios de uma hora) | conferida antes de cada reenvio |
| N3 | a correção do B5 fazia `recover` dizer "nada foi reenviado" depois de reenviar | a mensagem fala da última recuperação registrada e não afirma mais que nada foi reenviado (ver a terceira rodada) |
| N4 a N6 | afirmações do relatório; diagnósticos `E0441` repetidos e em ordem enganosa; `408` aceito em `.replay`; estado ausente gravado como o texto "null" | corrigidos |

**Terceira rodada (sobre `243c04a`), curta.** N2 e N5 fechados (nenhuma recusa se perdeu na
reordenação dos diagnósticos); N1 e N3 parciais:

| | achado | o que foi feito |
| --- | --- | --- |
| R3-1, alta | `estado.py` devolvia 1 ("falhou") com o cliente cobrado e o estorno recusado (reproduzido) | 1 só quando nenhuma operação foi aplicada; abortar depois de uma operação aplicada é 3. Cenário novo e teste |
| R3-2, média | `estado.py` não ligava o journal ao WAL, aceitava um `end` que não era a última entrada e ignorava sagas | confere agente, evento e argumentos; o fim tem de ser a última entrada; saga aberta ou com resíduo é 3. O journal não traz o identificador da execução: limite declarado |
| R3-3, média | `recover` ainda dizia "nada foi reenviado" quando o tratador tinha reenviado depois do bloqueio | a frase foi retirada; a mensagem diz que a última recuperação foi bloqueada pela janela e que `--retry-escalated` só reenvia dentro dela |
| R3-4, R3-5 | com `--fuel 0` o motivo da janela se perdia; o bloqueio podia anexar um `observed` alheio | corrigidos, com teste |

**As correções da terceira rodada não passaram por uma quarta.** São pequenas e têm regressões
próprias, mas a revisão independente não as viu.

Limite que fica: os reenvios do tratador vão para o journal, não para o WAL. `athc recover` lê o
WAL: a mensagem dele descreve a última recuperação, não tudo o que foi enviado. Quem recebe a
obrigação lê o journal.

O que a revisão não cobriu, por declaração dela: as quedas com concessões executadas de fato (só
por leitura); o ramo temporal em execução; a fidelidade do provedor local à Stripe; o CI.

## 10. A3: recuperar uma obrigação não é concluir a missão

Autorizada pelo Antonio em 01/12/2026 (23h36), offline, com sete pontos. Antes de implementar, o
caminho central (o estado lido do provedor decidindo o estorno) foi submetido ao verificador e
**recusado**; a implementação parou e a causa foi apresentada. Decisão de 01/12 (23h55 e 23h59):
**opção C** (a conciliação consulta, acompanha os pendentes e classifica a missão, **sem
estornar**); a extensão da linguagem que permitiria decidir com dado externo é uma **fase A**
própria, com análise de impacto antes de qualquer código; a variante D (estorno decidido só por
dado declarado confiável) foi testada e **não aprovada**. Os programas submetidos (p1 a p6, d1 a
d3) e a análise estão no documento `claude/agent-01-a3-bloqueio.md` (projeto).

Sem mudança em `chk`, Lean, teoremas, axiomas, hipóteses, `lifecycle`, sagas, semântica de
autorização ou formato do journal. `K0008`/`K0009`, F₂ e HMAC como estavam. Duas mudanças fora de
testes e utilitários: a mensagem de `athc recover` (dívida B6) e o provedor local (código de teste).

### 10.1 A causa da parada (item 2)

Em Aletheia, só `refine … by P` concede `Endorsed`, e só sobre um rascunho de `infer` (`E0023`;
na semântica formal, `Ex.refine` só avalia `.draft m vs`). Uma política chamada diretamente
devolve o rótulo mínimo dos argumentos. O objeto lido do provedor e o identificador dado pelo
humano são `Untrusted` e não vêm de um modelo: nenhuma construção os leva a `Endorsed`, e o
estorno decidido ou parametrizado por eles é recusado (D15, `E0412`). Dois achados que ficam para
a fase A: **a leitura externa não pode nem impedir o efeito** (um `if` sobre ela antes do
`commit` rebaixa o contexto) e **o vínculo não é exigido pelo verificador** (o programa sem a
conferência com a relação também é certificado, quando o identificador é declarado confiável).

### 10.2 O que foi feito

| peça | o que é |
| --- | --- |
| `examples/agent01/conciliacao.ath` | agente `Conciliador`, só com `Pay.Read` e `Shop.Read`: `settle(payment)` e `settle_refund(payment, refund)`. Lê por identificador (cliente, pedido, valor, moeda, estado; `charge.amount_refunded`; o estorno), confere o vínculo, acompanha o estado não final com até três leituras e devolve uma classificação literal. Só `succeeded` e `canceled` são finais; outro estado é pendente ou desconhecido, nunca "sem cobrança". Certificado sob F₂; sem chave, sem `infer`. **Que ele só lê vem de todas as rotas serem `GET`** (conferido por teste): o verificador não confere o método da rota contra a capacidade nem contra a classe de efeito (achado 10.6) |
| o vínculo (item 1) | `Linked(Link {…})`: `s.binds("payments", cliente, pedido, valor, moeda, identificador)` sobre o que o **provedor** respondeu para o identificador informado. Sem a linha inteira, nada mais é lido (nem estado, nem estoque) e a missão é "desconhecida". Chamada com dado `Untrusted`, a política classifica; não decide |
| `examples/agent01/relacao.py` | monta a linha de `payments` dos registros da execução original: cliente, pedido e valor da intenção da cobrança no WAL; o identificador da resposta (journal), do `observed.id` (journal ou WAL) ou do valor que `recover` gravou na fita; a moeda é a constante do contrato (`--moeda`). Confere as cadeias; **exige a fita** e que ela seja desta execução (`run`, `program`); os journals têm de ser todos os passos, em ordem, cada um casando com o seu segmento da fita; dois identificadores para a mesma operação, ou o estorno de outra cobrança, são erro. Grava na fotografia, além de `payments`, `registros`: as cabeças das cadeias do WAL, da fita e dos journals |
| `examples/agent01/missao.py` | os dois eixos. Obrigações: o juízo de `estado.py`. Missão: a última conciliação, **conferida contra os registros** (é uma execução de `conciliacao.ath`: o hash do Codex no WAL e na fita dela, e o journal dela ligado à fita pela mesma regra de `estado.py`; o veredito é um dos que o evento dela devolve; **foi feita sobre os registros de agora**: as cabeças das cadeias que ela registrou são as dos arquivos dados, e depois de uma retomada ou recuperação é preciso montar a relação e conciliar de novo; só leu; consultou o identificador registrado; usou a relação com a linha desses registros; o que leu é o pedido da intenção, ou então declarou "desconhecida"; e o veredito dela não é desmentido pelo WAL: estorno aplicado × "nada estornado", cobrança aplicada × "sem cobrança"); sem conciliação, "não conferida"; sem identificador, "desconhecida". Sem conciliação, só duas missões saem do WAL: nenhuma intenção de cobrança, ou a cobrança fechada como não aplicada pela resposta do provedor. **Missão concluída exige a execução parada:** com o journal do último passo interrompido, `athc resume` ainda pode cobrar ou estornar, e a missão não é dada como concluída |
| `examples/agent01/estado.py` (item 5) | confere as cadeias BLAKE3 do WAL, do journal e da fita (a do runtime Python), exige o `start` como primeira entrada, e confere a corrente WAL → fita (`run`, `program`) → journal (a fita marca cada retomada; cada chamada do journal de um passo é, na ordem, um retorno ao vivo do segmento da fita do mesmo passo, com a mesma ferramenta, chave e duração medida em microssegundos, e o mesmo valor quando bem-sucedido (o retorno recusado pelo monitor, `R0640`, também casa); todo retorno ao vivo bem-sucedido do segmento é uma chamada do journal ou de uma chave que o tratador reconciliou (`resolved`); folga só para a queda entre gravar o journal e gravar a fita; e o resultado de cada operação) e WAL → journal (chaves, argumentos e a evidência de cada fechamento: a resposta no journal exige o `close` do mesmo processo, `reply` ou `reconcile`, e não só o da recuperação; a reexecução contra o WAL e a fita: o `run` não reexecuta; cada chamada sem chave reexecutada é um retorno de um passo anterior da fita; a recusa reexecutada (da fita) e a operação que o WAL fecha como falha, reexecutadas, abortam ou caem no tratador logo em seguida; a operação transferida ao humano volta ao tratador; `resumed` registra o mesmo desfecho do WAL). Erro (2): operação do journal (inclusive reexecutada) ou da fita que o WAL não tem (a cunhagem, `mint`, sem intenção é legítima: a queda antes da intenção), o desfecho reexecutado que contradiz o do WAL, desfecho ou transferência no journal sem o correspondente no WAL, a mesma chave com outros argumentos ou outro resultado, operação do WAL ausente de um journal que chegou ao fim, fita ausente (quando há operação com chave) ou de outra execução. Aplicada passa a ser todo fechamento que não é `failed` (B4). Formato do journal inalterado |
| provedor local | `GET /v1/charges/{id}` e o objeto `charge` (com `amount_refunded`, `refunded`); estados que mudam depois da criação (`set_status`: o cliente autentica, cancela; o estorno conclui ou falha), na hora ou na `n`-ésima leitura (`status_on_read`); contagem de leituras |

**Desvios do plano, aceitos em 01/12:** `await` só existe dentro de `atomic` (`E0601`) e o relógio
dele é o da execução; sem saga, o acompanhamento é por até três leituras por conciliação, sem
espera real entre elas, e conciliações repetidas pelo operador. Um `bind` lê um campo por rota:
cinco `GET` ao mesmo objeto (cliente, pedido, valor e moeda não mudam depois da criação; o estado
muda).

### 10.3 A matriz recuperação × missão

20 casos em `crates/athc/tests/agent01_conciliacao.rs`; o resumo em
`examples/agent01/evidence/a3-matriz.json`, conferido por teste. Cada caso: a execução original,
`athc recover`, `estado.py`, `relacao.py`, as conciliações (com o provedor mudando entre elas
quando o caso pede) e `missao.py`.

| caso | `recover` | `estado.py` | conciliações | missão |
| --- | --- | --- | --- | --- |
| cobrado | 0 | 0 | concluída: cobrado | **concluída** |
| estornado | 0 | 0 | estorno registrado → (`settle_refund`) estornado | **concluída** |
| o modelo não propõe cobrança | 0 | 0 | — | sem cobrança (WAL) |
| cartão recusado (`402`) | 0 | 1 | — | sem cobrança (WAL) |
| **queda entre cobrança e estorno, só `recover`** | **0** | 3 | cobrado sem estoque | **não concluída** |
| queda e `athc resume` | 0 | 0 | estornado | concluída |
| estorno recusado na primeira tentativa | 0 | 3 | cobrado sem estoque | **não concluída** |
| **`409`, transferida e fechada por `recover --retry-escalated`** | 0 | 3 | cobrado, atendível | **concluída** |
| `409` nos reenvios: `recover` escala (3), a retomada resolve pelo tratador | 0 | 0 | cobrado, atendível | concluída |
| provedor fora do ar na reconciliação, fechada depois | 0 | 3 | cobrado, atendível | **concluída** |
| **`requires_action`, o cliente autentica depois** | 3 | 3 | pendente → cobrado | **concluída** |
| **`requires_action`, cancelado** | 3 | 3 | pendente → sem cobrança | **concluída sem efeito** |
| `requires_action`, ainda pendente | 3 | 3 | pendente → pendente | pendente |
| **estorno `pending`, efetivado depois** | 3 | 3 | pendente → estornado | **concluída** |
| estorno `pending`, efetivado entre duas leituras da mesma conciliação | 3 | 3 | estornado | concluída |
| estorno `pending`, efetivado na terceira (última) leitura | 3 | 3 | estornado | concluída |
| estorno `pending` que falha | 3 | 3 | cobrado sem estoque; o estorno não se efetivou | não concluída |
| **`500` guardado na cobrança, com efeito** | 3 | 3 | — (sem identificador) | **desconhecida** (o cliente foi cobrado) |
| `500` guardado na cobrança, sem efeito | 3 | 3 | — | desconhecida (nada foi cobrado) |
| `500` guardado no estorno | 3 | 3 | estorno registrado | estorno a confirmar (sem o identificador do estorno) |

Os casos em negrito são o resultado: **obrigação fechada, missão não concluída** (o `recover`
sai com 0 e o cliente está cobrado por um pedido sem estoque); **obrigação transferida, missão
concluída** (com ou sem efeito); **obrigação transferida, missão desconhecida**, em que os dois
`500` continuam indistinguíveis e nada é escolhido entre eles.

### 10.4 Validação

| | resultado |
| --- | --- |
| `agent01_conciliacao.rs` | 31 testes (20 cenários na matriz): certificação e "só lê"; a conciliação não tem como estornar (sem capacidade: `E0502`; com capacidade, decidido pela leitura: `E0412`, D15); a matriz; as divergências; acompanhamento limitado (seis leituras do estado em duas conciliações; o estado que muda na segunda leitura); o vínculo exige a linha inteira (só cliente e valor, outra moeda, outro valor, outro cliente, outro identificador, relação vazia: "desconhecida", sem ler estado nem estoque); identificador errado (de outro cliente, de outro pedido, inexistente); provedor fora do ar na conciliação; conciliações repetidas e simultâneas (mesma resposta, nenhuma escrita); dois estornos simultâneos no provedor local; estornos parciais; registros trocados; registros de outra execução do mesmo pedido, no mesmo provedor (journal, fita); a conciliação velha e a execução interrompida; morta antes da intenção; estados que não são finais; o hash do programa em `missao.py`; a conciliação velha com o estorno que não se fechou (recusado, `500` com e sem efeito, pendente); o journal sem resposta de operação de outra execução; o journal de outro programa com o WAL e a fita da conciliação; o journal sem chamadas com a fita de uma conciliação genuína; o journal de outra execução sem chamada bem-sucedida; a queda entre o journal e a fita, seguida da retomada real; a resposta do provedor fora do tipo declarado (`R0640`); a recuperação que escala seguida da retomada que resolve; a reexecução de outra execução com a cobrança recusada e a retomada de outra execução sobre a recusa `R0640` reexecutada (5ª rodada); a evidência; os dois achados de 10.6 |
| `bench/agent01/tests/test_estado.py` | 17 testes (com a identidade do passo: `run`, número, `nonce`, journal vazio, journal e fita anteriores à A3; e as conferências com o WAL que não dependem dela) (os 7 da A2, com as entradas encadeadas, as chaves no journal e a evidência dos fechamentos, e 9 novos: cadeia, WAL cortado, chaves divergentes, a fita, a resposta com fechamento só pela recuperação, o limite M1, registros malformados, B4, a linha de comando) |
| `bench/agent01/tests/test_missao.py` | 27 testes de `relacao.py` e `missao.py` (com a identidade de cada journal no seu passo, não só o último, e a missão que não conclui sem ligação) |
| `agent01.rs` | o teste da evidência roda o `estado.py` novo nos 43 cenários reais da A2: mesmos códigos, nenhum erro de cadeia ou de chave |
| `agent01_janela.rs` | `observed` com um host que observa (M3) e a contagem das leituras do relógio (B5) |
| mutações da A3 (`bench/agent01/mutacoes_a3.py`; hoje 72: 25 de `estado.py`, 11 de `relacao.py`, 20 de `missao.py`, 10 do programa, 3 do provedor, 3 do executor (`athc`, `arx`); as das heurísticas retiradas em 06/12 saíram) | rodadas inteiras, cada uma com o commit gravado: `77a152c`, 34 de 37 (`mutacoes_a3_rodada1.json`: sobreviveram o estorno parcial contado como integral, uma leitura só do estado do estorno e o estorno que falha sem voltar a contar na `charge`, lacunas de teste fechadas); `e76c3a6`, 37 de 37 (o arquivo está no histórico, em `f464246`); `38f2616`, depois da primeira revisão, 49 de 50 (`mutacoes_a3_rodada2.json`: sobreviveu R-8, o alvo do estorno, fechado por teste); a rodada sobre o commit final, com as 72, em `mutacoes_a3.json` (seção 10.11) |
| mutações da A2 | as 51 numa rodada inteira, sobre `77a152c`, árvore limpa, com as cinco suítes do Λgent-01: **51 de 51** (`mutacoes_a2.json`, B1) |
| corpus | `conciliacao.ath` no inventário dos posteriores (os dois handlers certificados); 713 vereditos históricos e 713 raízes do Codex inalterados |
| gasto com API | US$ 0,00 |

### 10.5 Concorrência (item 4)

**A Stripe permite estornos parciais múltiplos.** No provedor local, dois estornos independentes
do mesmo pagamento, com chaves diferentes, ao mesmo tempo: integral × integral, o segundo é
recusado (`charge_already_refunded`); parcial × parcial com saldo, os dois passam; sem saldo, o
segundo é recusado (`amount_too_large`). **Isto registra o provedor local; não é prova de
deduplicação.** Nada na linguagem impede duas execuções independentes de estornar: não há
mecanismo compartilhado confiável entre execuções. Na opção C a conciliação não escreve (as
rotas dela são todas `GET`; o "nenhuma escrita" do teste é verdade por construção), e duas
conciliações simultâneas do mesmo pedido respondem o mesmo **se o provedor não muda durante as
leituras**; com o estado mudando, podem divergir, e `missao.py` vale a ordem que o operador dá
(não há ordem definida entre conciliações paralelas). O teste não garante que os dois processos
se sobrepõem. A decisão humana de estornar fica fora do sistema e herda o risco da concorrência.

### 10.6 Achados novos, não corrigidos (exigem decisão)

**Leitura declarada ligada a uma escrita** (revisão independente da A3, M-2). A capacidade e a
classe de efeito de uma ferramenta são declarações: uma ferramenta `reversible`, com
`Cap[Pay.Read]`, ligada por um `bind` a `POST /v1/refunds`, é certificada sob F₂ e estorna de
verdade. `E0434` recusa o inverso (operação com chave, ou que não é `reversible`, ligada a um
`GET`). Corrigir é o verificador recusar uma rota de escrita em ferramenta `reversible`, o que
pode mudar o veredito de programas do corpus histórico: fica para decisão. Na A3 a defesa é
outra: as rotas da conciliação são todas `GET` (teste) e `missao.py` só aceita a execução de
`conciliacao.ath` (hash do Codex). Teste: `achado_leitura_declarada_ligada_a_uma_escrita`.

**Política de três ou mais parâmetros.**

O verificador aceita chamar diretamente uma política de três ou mais parâmetros; o ARX liga só
os dois primeiros (o segundo é o da forma `keeping` com estado) e aborta com `R0100` ao ler o
terceiro; o runtime Python tem o mesmo limite (`call_policy`). É falha fechada (nada é decidido
com a variável ausente), mas é divergência entre o verificador e os dois runtimes, e afeta a
análise da variante D (o `Bound` de cinco parâmetros teria abortado na execução). A conciliação
passa a tupla num registro. Corrigir é mudar os runtimes: fica para decisão. O teste
`achado_politica_de_varios_parametros_chamada_diretamente` trava o comportamento de hoje.

### 10.7 Dívidas da quarta revisão

| | achado | o que foi feito |
| --- | --- | --- |
| M1 | `estado.py` aceitava o journal de outra execução do mesmo pedido | detectado pela corrente WAL → fita → journal: outro `run` (a fita é recusada); qualquer chamada ao vivo do journal sem o retorno correspondente na fita (a duração medida em microssegundos não casa entre execuções, mesmo com os mesmos argumentos e resultados); outro resultado, outros argumentos, outras chaves; a resposta registrada num journal cujo WAL só fechou a operação pela recuperação. **Substituído em 06/12 (10.11):** a ligação por conteúdo (durações, folga, regras de reexecução) não se sustentou em seis rodadas de revisão e deu lugar à identidade do passo gravada pelo `athc` no journal e na fita. O limite que sobra é o (c) de 10.11 |
| M2 | WAL com registros faltando | cadeias conferidas; WAL cortado detectado quando o journal ou a fita registram o que o WAL não tem. WAL, journal e fita cortados juntos passam por execução interrompida (3), e `missao.py` não dá a missão como concluída com a execução interrompida |
| M3 | `observed` sem teste que exercitasse o filtro | host que observa; a mutação que tira o filtro agora é detectada |
| B1 | `mutacoes_a2.json` fundido, sem commit | rodada inteira, com o commit e o estado da árvore no documento; o script grava isso sempre |
| B2 | README desatualizado | reescrito |
| B3 | a docstring de `estado.py` sugeria que a retomada resolve | corrigida: depois de transferência ou de aborto, `athc resume` repete o desfecho gravado |
| B4 | aplicada só com `done` | tudo que não é `failed` |
| B5 | testes que cobrem menos que o texto | o texto exato do revisor não foi preservado; reauditado: as asserções de `observed` ausente eram vazias (host que não observa: M3) e "o relógio não é lido sem janela" não era contado (agora é). A conferir pela revisão independente |
| B6 | duas frases imprecisas no `recover` | "nada pendente" passa a "nada pendente no WAL", dizendo que isso não diz se o programa chegou ao fim; a escalada sem resposta conclusiva não promete mais que `--retry-escalated` resolve (uma resposta guardada volta igual). Mesma ressalva de B5 quanto ao texto do revisor |

### 10.8 O que não é afirmado, e os riscos que continuam

- **A conciliação vale o que valia quando foi feita.** `missao.py` só aceita como decisiva a que
  foi feita sobre os registros de agora (as cabeças das cadeias), recusa a que o WAL desmente e
  não dá a missão como concluída com a execução interrompida. Uma mudança que NÃO passa pelos
  registros do agente (um estorno feito por um humano no painel, o cliente que autentica depois)
  não muda as cabeças: uma conciliação antiga continua "dos registros de agora". Concilie de novo
  antes de decidir.
- **`missao.py` não confere a moeda** da linha da relação contra os registros (a moeda não está no
  WAL; vem do contrato, por `--moeda`). Quem confere a moeda é o vínculo do programa, contra o
  provedor.
- **Ninguém estorna automaticamente uma missão não concluída.** A conciliação classifica; a
  decisão é humana (opção C). A decisão automática depende da fase A.
- **A confiança no identificador é a confiança nos registros da execução original.** As cadeias
  são conferidas, mas um hash não é assinatura: registros reescritos com a cadeia refeita passam.
- **O acompanhamento não espera.** Três leituras seguidas por conciliação; esperar é repetir a
  conciliação mais tarde.
- **Estornos parciais não concluem a missão**, nem quando somam o total: `settle_refund` confere um
  estorno por vez, e a conciliação pela cobrança pede o identificador. É o lado conservador.
- **`amount_refunded` e estorno pendente.** A documentação não diz se um estorno `pending` já
  conta em `amount_refunded`; o provedor local conta. Por isso a conciliação pela cobrança nunca
  declara "estornado": pede o identificador do estorno.
- **Sem identificador, missão desconhecida** (`500` guardado na cobrança, L5).
- Continuam: relógio do executor; compensação explícita; ausência de deduplicação global entre
  execuções independentes do mesmo pedido; `s.binds` não consumida; nada observado na Stripe;
  nenhuma versão da API validada; o achado 10.6.

### 10.9 Revisão independente

Revisor separado, com instrução de reproduzir e sem alterar o repositório.

**Primeira rodada (sobre `f464246`).** 2 achados ALTA, 5 MÉDIA, 5 BAIXA, todos reproduzidos com
execuções reais (80 combinações de queda e retomada, registros trocados no mesmo provedor).

| | achado | o que foi feito |
| --- | --- | --- |
| A-1, alta | `missao.py` aceitava uma conciliação velha que os próprios registros desmentem (conciliada "cobrado, atendível" com a execução interrompida; o estoque acaba; a retomada estorna; a conciliação velha dava 0) | a missão não é concluída com a execução interrompida; a última conciliação desmentida pelo WAL (estorno aplicado × "nada estornado"; cobrança aplicada × "sem cobrança") é erro. Teste com a sequência real |
| A-2, alta | morta antes da intenção da cobrança: "sem cobrança, concluída" (0), e a retomada cobrava | idem: com a execução interrompida, a missão não é concluída. Teste com a sequência real |
| M-1 | todo estado de `payment_intent` fora da lista virava "sem cobrança" (concluída), inclusive `requires_payment_method` e estados desconhecidos | só `canceled` é "sem cobrança"; `requires_payment_method` é pendente; desconhecido é "desconhecida" |
| M-2 | `missao.py` conferia só o nome do agente; e uma leitura declarada (`reversible`, `Cap[Pay.Read]`) ligada a `POST` é certificada e escreve | `missao.py` confere o hash do Codex do programa; o teste "só lê" confere que toda rota é `GET`; a frase do `.ath` foi corrigida; o achado do verificador ficou registrado (10.6), com teste, para decisão |
| M-3 | o journal de outra execução (completa) com o WAL de uma interrompida e fechada por `recover` dava 0 | a fita passa a ser exigida e conferida contra o journal; a resposta no journal exige o fechamento do mesmo processo no WAL |
| M-4 | sem a fita, ou com a fita de outra execução, `relacao.py`/`missao.py` concluíam sobre o pagamento de outra execução | fita exigida; conferida pela corrente WAL → fita → journal. Limite: o mesmo `run` repetido |
| M-5 | WAL e journal cortados juntos: "sem cobrança" (0) com a fita registrando a cobrança | a fita registra operação que o WAL não tem: erro; e a execução interrompida não conclui a missão |
| B-1 | a fonte "recusada na primeira resposta" era falsa quando a recusa veio no reenvio | "fechada como não aplicada pela resposta do provedor" |
| B-2 | conciliações simultâneas divergem se o provedor muda durante as leituras | texto de 10.5 corrigido |
| B-3 | `missao.py` não confere a moeda | declarado (10.8) |
| B-4 | `relacao.py` não conferia o alvo do estorno | o estorno de outra cobrança é erro |
| B-5 | "nenhuma escrita" é verdade por construção | texto de 10.5 corrigido; a garantia é o teste das rotas |

**Segunda rodada (sobre `694a0cc`).** 1 ALTA, 2 MÉDIA, 2 BAIXA, reproduzidos; sem achado em
715 combinações de quedas e retomadas reais (nenhum erro indevido, nenhum 0 com a execução
interrompida, nenhum 0 que o provedor desminta). Da primeira rodada: M-1, M-5, B-1 a B-5
fechados; A-1, A-2 (com journal trocado), M-2, M-3 e M-4 parciais.

| | achado | o que foi feito |
| --- | --- | --- |
| ALTA-1 | a conciliação velha ainda valia quando a retomada NÃO estornava (recusado, `500` com e sem efeito, pendente): o WAL não tinha estorno aplicado para desmenti-la; e a ordem `[nova, velha]` também | a conciliação que vale tem de ter sido feita sobre os registros de agora: `relacao.py` grava as cabeças das cadeias na fotografia (`registros`), a conciliação as registra no journal dela, `missao.py` as compara com as dos arquivos dados. Teste com as quatro falhas na retomada real |
| MÉDIA-1 | um journal sem resposta de operação com chave (de uma retomada, de uma execução sem cobrança) de outra execução, com outro `run`, passava: execução interrompida dada como concluída | cada chamada ao vivo do journal tem de ter o retorno correspondente na fita (mesma ferramenta, chave e duração medida, na ordem). Limite exato declarado (10.7, M1). Testes com as sequências reais |
| MÉDIA-2 | o WAL de uma conciliação genuína com o journal de outro programa (que mente, ou que escreve) era aceito | a fita da conciliação é exigida, com o hash do programa, e o journal tem de casar com ela; o veredito tem de ser um dos que o evento devolve. Teste |
| BAIXA-1 | 10.4 desatualizada quanto às mutações | reescrita, com cada rodada e o commit |
| BAIXA-2 | o teste "só lê" reconhecia só `= "` e só proibia `POST` | qualquer `"MÉTODO /…"`; `POST`, `PUT`, `PATCH` e `DELETE` proibidos |

**Terceira rodada (sobre `a4fa5ab`).** Nenhum ALTA; 4 MÉDIA, 2 BAIXA, reproduzidos; nenhum erro
indevido em 1 450 combinações de quedas, falhas e retomadas reais. ALTA-1 e BAIXA-2 da segunda
rodada fechados; MÉDIA-1 parcial; MÉDIA-2 aberto.

| | achado | o que foi feito |
| --- | --- | --- |
| MÉDIA-A | uma "conciliação" sem nenhuma chamada (o veredito sem leitura), com o WAL e a fita de uma genuína, dava missão concluída: a ligação só ia do journal para a fita | ligação nos dois sentidos, por passo: o journal e o segmento da fita têm exatamente as mesmas chamadas ao vivo bem-sucedidas, sem sobra |
| MÉDIA-B | o journal de outra execução cujas chamadas falharam (provedor fora do ar; cobrança recusada) com o WAL de uma execução morta antes da intenção: execução "falhou sem efeito" e missão "sem cobrança", e a retomada cobrava | a ligação por passo pega (o último segmento da fita tem a leitura da ficha; o journal, nada); `tool_failed` passa a exigir a intenção no WAL |
| MÉDIA-C | colisão da duração: uma em 400 execuções, com uma chamada só no passo e tolerância de 1 µs | duração exata (a mesma conta do ARX), valor do retorno conferido, e o passo inteiro tem de casar. A chance não é zero: limite declarado (10.7, M1 (b)) |
| MÉDIA-D | regressão: a queda entre gravar a chamada no journal e o retorno na fita (por emulação) tornava os registros inconciliáveis para sempre | folga: a última chamada de um journal interrompido pode não ter retorno na fita. Teste com os prefixos de uma execução real e a retomada real |
| BAIXA-E | 10.4 citava um arquivo de mutações que não existia | 10.4 e 10.10 |
| BAIXA-F | docstring de `relacao.py` desatualizada | corrigida |

**Quarta rodada (sobre `7fe0e52`).** Nenhum ALTA; duas regressões MÉDIA das correções da terceira
rodada, e BAIXAs. A ligação "exatamente as mesmas chamadas" era estrita demais para dois
caminhos reais do ARX.

| | achado | o que foi feito |
| --- | --- | --- |
| MÉDIA-1 (regressão) | `recover` escala, `resume` resolve pelo tratador: os três utilitários davam erro (2) para sempre (o retorno reconciliado não tem entrada `tool` no journal) | sentido inverso só para os retornos ao vivo bem-sucedidos, e a operação reconciliada (`resolved`) cobre, pela chave, os retornos dessa chave no passo (os sem duração nem entram no segmento). Cenário real na matriz (`queda-recover-escala-e-a-retomada-resolve`: recuperação 3, retomada conclui, missão concluída) |
| MÉDIA-2 (regressão) | a resposta do provedor fora do tipo declarado (`R0640`) virava erro (2): o journal tem a entrada `tool`, e a fita, o retorno recusado | o sentido direto casa a entrada `tool` com o retorno recusado (mesma ferramenta, chave e duração); o valor só é conferido no bem-sucedido. Teste real (ficha do cliente com 600 caracteres: execução 1, missão "sem cobrança") |
| BAIXA-4 | a correção de MÉDIA-B (`tool_failed` exige a intenção no WAL) não tinha teste que dependesse dela | a variante real: retomada com a cobrança recusada (403), com o WAL de outra execução morta antes da intenção: erro. Mutação E-19 detectada |
| demais BAIXAs | ordem das conferências e texto | `missao.py` confere a relação (todos os passos, em ordem) antes do estado, para a mensagem certa quando falta um journal; a docstring de `relacao.py` diz que os journals são os de todos os passos |

Mutações novas: E-20 (`resolved` não cobre o retorno), E-21 (`R0640` não casa), E-22 (recusas no
sentido inverso); E-16, E-17 e E-18 reancoradas. A E-17 (valor do retorno não conferido)
sobreviveu na primeira passada: o valor das operações com chave já era conferido por outro
caminho; um teste de leitura sem chave com a mesma duração e outro valor fecha a lacuna.

**Quinta rodada (sobre `fbc691f`).** Nenhum ALTA; as duas regressões da quarta rodada fechadas
(178 retratos com `resolved`, 66 com `R0640`, nenhum erro 2). Matriz do revisor: 1 120 execuções
reais, 4 160 retratos (22 preparações de falha, 10 pontos de queda, 7 sequências de `recover` e
`resume`): nenhum erro 2 indevido, nenhuma missão 0 com a execução interrompida ou desmentida
pelo provedor, nenhuma cobrança dupla.

| | achado | o que foi feito |
| --- | --- | --- |
| MÉDIA-1 | o limite (a) tinha efeito NÃO conservador: o journal de uma retomada de outra execução, só de reexecução, dava 0 onde os registros próprios davam 3 ou 1 (e a missão ia de 3 para 0) | a reexecução passa a ser conferida contra o WAL e a fita: o `run` não reexecuta; a chamada sem chave reexecutada tem de ser um retorno de um passo anterior da fita; a recusa (da fita) e a falha (do WAL) reexecutadas abortam ou caem no tratador logo em seguida; a operação transferida ao humano volta ao tratador; `resumed` registra o desfecho do WAL. Cada regra conferida antes contra os 7 680 journals genuínos da matriz (nenhuma recusa indevida) e contra as 2 281 quedas emuladas entre journal e fita (todas 3). Nas trocas de journal da matriz (cerca de 33,5 milhões, todas as combinações): de 197 385 aceites não conservadores sobre `fbc691f` para **388**, todos 3 → 1 com o WAL já registrando a recusa da cobrança (a retomada própria daria o mesmo aborto), da classe da queda entre journal e fita. Testes reais (a cobrança recusada; a recusa `R0640` reexecutada) e de unidade |
| BAIXA-1 | a isenção de `resolved` alargou o limite (a); e a fita de outra execução, trocada sozinha com o mesmo `--run-id`, passa por `estado.py` (`relacao.py` e `missao.py` recusam pelo journal do primeiro passo) | declarado (10.7, M1 (b') e (c)); nenhum veredito novo nos dados do revisor |
| BAIXA-2 | o texto dizia erro (2) para a operação do journal que o WAL não tem, e `replayed` com chave não era conferido | `replayed` com chave exige a intenção no WAL; a cunhagem (`mint`) sem intenção continua aceita (é a queda antes da intenção); texto corrigido |
| BAIXA-3 | documentação desatualizada (10.2, 10.3, 10.4, 10.7 (b), 10.9) | corrigida; 10.10 com a rodada final de mutações |

Mutações novas: E-23 a E-29 e R-11. Uma passada parcial achou E-13 (a operação da fita que o WAL
não tem), R-9 e R-10 (a ligação dos journals que não são o último) sem teste que dependesse
delas, depois das mudanças de ordem; as três ganharam testes.

**As correções da quinta rodada não passaram por uma sexta.** Cada regra nova foi conferida antes
contra os 7 680 journals genuínos e as 2 281 quedas emuladas da matriz do revisor (nenhuma recusa
indevida), e as trocas foram medidas de novo (acima); o revisor não as viu.

### 10.10 Mutações: a rodada final

Uma rodada inteira de `bench/agent01/mutacoes_a3.py` sobre `f73317e`, árvore limpa, com as cinco
suítes do Λgent-01 e os testes Python: **71 de 71 detectadas** (`bench/agent01/mutacoes_a3.json`:
29 de `estado.py`, 11 de `relacao.py`, 18 de `missao.py`, 10 do programa de conciliação, 3 do
provedor local). As passadas anteriores, cada uma com o commit gravado, estão em 10.4; as que
sobreviveram no caminho (E-12, E-13, E-17, R-9, R-10, a ordem das conferências mudou depois da
quarta e da quinta rodadas) eram lacunas de teste e ganharam testes, sem mudar o código conferido.

As 51 mutações da A2 continuam com a rodada inteira sobre `77a152c` (51 de 51): os arquivos que
elas mutam (`arx`, `ath-check`, `ath-codex`, `ath-syntax`, `athc/src/main.rs`) não mudaram desde
esse commit.

### 10.11 A identidade do passo (06/12)

**Por quê.** Em seis rodadas, a ligação journal × execução feita pelo conteúdo (durações em µs,
folga da queda, regras de reexecução) não se sustentou. Cada correção fechou o caso medido e
abriu outro: houve regressões na 4ª e na 6ª rodadas, e regras que só valiam para o
`cobranca.ath`. A causa é que o journal não dizia de qual execução e de qual passo ele era.

**Decisão (06/12).** O Antonio escolheu a opção 1 e delegou os quatro pontos da análise de impacto
(`claude/agent-01-a3-identificador-impacto.md`, no projeto), decididos assim:
1. Formato: identidade no `start` do journal durável e `nonce` na fita; o WAL fica como está.
2. Journal sem identidade é "não conferido", e a missão não conclui com ele.
3. As heurísticas saem.
4. O caso do mesmo `--run-id` fica declarado.

| onde | antes | agora (só com `--wal`) |
| --- | --- | --- |
| journal, `start` | `agent`, `event`, `args`, `grants` | os mesmos + `step: {run, n, nonce}` |
| fita, `origin` (passo 0) | `run`, `program`, `trusted` | os mesmos + `nonce` |
| fita, `resume` (passo n) | `generation` | a mesma + `nonce` |
| WAL | cabeçalho da RC4 | igual, byte a byte |

- **O `nonce`:** 128 bits de `getrandom` por passo (`arx::step_nonce`).
- **Ordem das gravações:** o `athc` gera o `nonce` e abre o journal antes de tudo. No `run`, isso vem antes do cabeçalho do WAL; no `resume`, antes da marca na fita. Depois vêm a marca e, por fim, o `start`. No `run`, uma falha ao abrir o journal não muda o WAL nem a fita (7ª revisão). **No `resume`, muda** (9ª revisão): a fase 1 (`recover --intents-only`) roda antes de abrir o journal e pode fechar uma intenção e reenviar (`close recovery:resend`, `value` na fita), e a mensagem diz "nada foi executado" (falso: dívida em 10.13). Os vereditos continuam conservadores, e o `resume` seguinte conclui.
- **O que não muda:**
  - o journal sem WAL (byte a byte, conferido pelo revisor em 7 variantes) e o journal do núcleo (`core_view` ignora o `start`): os testes diferenciais e o Lean ficam iguais;
  - o runtime Python, o `chk`, os teoremas e a semântica das ações e da autorização.

**A conferência** (`estado.py` `ligacao`; `relacao.py`, um journal por passo; `missao.py`):
- **Journal ligado:** o `run` é o do WAL, o passo é o esperado (em `estado.py`, o último que a fita marca), e o `nonce` é o da marca desse passo.
- **Recusado (2):** qualquer diferença nesses três campos; um journal sem `step` num passo cuja marca tem `nonce`; o número de journals diferente do número de passos.
- **"Não conferido", sem erro:**
  - o journal sem `step` com a marca também sem `nonce` (registros anteriores à A3);
  - o journal vazio de um passo que executou algo.

  Sem ligação conferida, da execução ou da conciliação, `missao.py` informa a missão e não a dá como concluída.
- **Journal vazio de um passo que não executou nada:** a fita não registra nada depois da marca, a não ser o valor que `athc recover` gravou de uma operação que o WAL fecha pela recuperação. Isso é a queda entre a marca e o `start`, e o journal conta como ligado (7ª e 8ª revisões). Se o journal desse passo não existe, ele vai como arquivo vazio.
- **Saíram:** `segmentos`, `ligar_journal_a_fita`, `conferir_reexecucao` e as regras de reexecução da quinta rodada.
- **Ficaram:** as conferências que seguem da ordem de gravação do runtime: cadeias; cabeçalho WAL × fita; chaves, argumentos, resultados e evidência dos fechamentos; a fita exigida.

**Limites declarados:**
- **(c) O mesmo `--run-id`.** A fita e todos os journals de outra execução, trocados juntos ao lado deste WAL, passam se as duas execuções têm o mesmo `--run-id` (escolhido pelo operador) e o mesmo programa. O mesmo vale para o WAL trocado sozinho. O efeito **pode ser não conservador**:
  - a 7ª revisão mediu 4 092 vereditos não conservadores de `estado.py` em 72 280 trocas, e 438 de missão;
  - no padrão da antiga MÉDIA-1, 4,5% das trocas dão missão "sem cobrança, concluída" com a cobrança por vir;
  - só o WAL trocado: 83 casos na 7ª revisão e 49 na 8ª;
  - com `--run-id` diferente: **0 aceites** em 144 942.

  O WAL não tem `nonce` (RC4, por decisão). Por isso: **um `--run-id` por execução, ou o sorteio do `athc`.** O arnês dos testes usa `--run-id` fixo de propósito, para medir esse limite.
- **Hash não é assinatura:** quem reescreve os registros e refaz as cadeias copia o `nonce`. Isso está travado por teste (`journal_de_conciliacao_sem_chamadas`).
- **Queda entre o cabeçalho do WAL e o `origin` da fita** (anterior à A3; a ordem nova não alarga a janela): procedimento em 10.13. **Não** rodar `resume` nem apagar registros: a 9ª revisão mostrou que o procedimento antes escrito aqui, seguido depois de um `resume`, cobrava duas vezes.

**Revisões**

| rodada | resultado |
| --- | --- |
| 7ª (`10d8432`) | Sem achado ALTA. Os quatro achados da 6ª, fechados. Matriz real: 3 432 execuções, 16 632 retratos, zero erro 2, ligação conferida em todos, nenhuma missão concluída indevida. Trocas: 2,07 milhões; todo journal de outra execução, de outro passo, fora de ordem, faltando ou duplicado, e toda fita trocada sozinha, recusados. MÉDIA: passo marcado sem journal → missão nunca mais concluída (corrigida pela ordem nova e pela regra do journal vazio). BAIXA-1: journal sem `step` com marca com `nonce` (corrigida). BAIXA-3: documentação |
| 8ª (`dcfda69`) | As correções da 7ª, confirmadas. Matriz real: 1 584 execuções, 8 712 retratos, zero erro 2, ligação conferida em todos. Journal vazio no lugar de um real, em todas as posições (21 912): nenhuma missão 0 indevida, nenhum veredito menos conservador. Compatibilidade com o `athc` anterior: zero erro 2. MÉDIA residual: queda entre a marca e o `start` seguida de `recover --retry-escalated` → o valor da recuperação caía no segmento vazio e a missão não concluía mais (corrigida: o valor que o WAL fecha pela recuperação não conta). BAIXAs de texto (corrigidas) |

Depois da correção da 8ª, os 8 956 retratos da matriz dela foram reavaliados:
- zero erro 2, fora os 5 da janela anterior à A3 emulada de propósito;
- ligação conferida em todos, menos os de compatibilidade com o `athc` anterior, como projetado;
- os três casos da MÉDIA residual saem com a ligação conferida.

A correção da 8ª não passou por uma nona rodada.

**Mutações, rodada final.** Uma rodada inteira de `bench/agent01/mutacoes_a3.py` sobre `4fafecf`,
com a árvore limpa: **72 de 72 detectadas** (`bench/agent01/mutacoes_a3.json`). Por arquivo: 25
de `estado.py`, 11 de `relacao.py`, 20 de `missao.py`, 10 do programa, 3 do provedor e 3 do
executor (`athc`/`arx`: a marca e o journal com o mesmo `nonce`, a identidade no `start`).

As passadas sobre `10d8432` (64 de 68, em `mutacoes_a3_rodada3.json`) e `dcfda69` (70 de 70)
estão registradas. As quatro que sobreviveram na primeira (E-14, E-19, R-7, M-18) eram
conferências mortas só pelos testes das heurísticas retiradas e ganharam testes diretos.

### 10.12 A conciliação e a semântica da Stripe (pendência de 06/12)

A diretriz de 06/12 pediu o desfecho de quatro pontos sobre os objetos da Stripe. A fonte é a documentação pública da API (PaymentIntent: objeto, atualização, captura, captura assíncrona; páginas consultadas em 06/12). **Nada foi conferido na Stripe real ou no Sandbox** (proibido nesta fase): fica como hipótese, para a A4.

1. **Mutabilidade.**
   - `description`, `customer` e `metadata` são atualizáveis por `POST /v1/payment_intents/{id}` com a chave secreta (ou pelo Dashboard), sem restrição de estado documentada.
   - `amount` (e `currency`, pelo mesmo caminho) só antes da confirmação (`requires_payment_method`, `requires_confirmation`). Depois, o valor só muda pela captura: parcial, multicaptura, sobrecaptura ou autorização incremental, todas com captura manual.
   - **O comentário do `conciliacao.ath` que diz "eles não mudam depois da criação" está errado.** A correção fica para a próxima mudança de código, como dívida (10.13), para não alterar os arquivos que as mutações cobrem depois da rodada gravada. O comentário não entra na raiz do Codex.
2. **`amount` × `amount_received`.**
   - `amount` é o valor pretendido; `amount_received`, o arrecadado.
   - Eles diferem com captura manual (parcial, sobrecaptura, multicaptura) e antes da captura.
   - A conciliação lê `amount` e o estado. Dela, "cobrado" e "estorno registrado" (`amount_refunded >= amount`) valem sob a hipótese **H-S1**: o PaymentIntent foi criado pelo `cobranca.ath`, com `confirm=true` e sem `capture_method`, isto é, captura automática (`automatic` ou `automatic_async`, conforme a versão da API).
   - Nessa forma, a confirmação é atômica com a criação (não há janela para atualizar `amount`), e `succeeded` ⇒ `amount_received = amount`. Na captura assíncrona, só o `balance_transaction` atrasa.
   - A ligação do identificador à execução vem da relação confiável `payments`. Por ela, H-S1 vale para todo identificador que passa pelo vínculo, salvo registros adulterados (fora do modelo de ameaça).
3. **Consistência temporal das leituras.**
   - O `bind` lê um campo por rota: cliente, pedido, valor, moeda, estado (até 3), cobrança, estornado e estoque são leituras separadas, em instantes diferentes, sem fotografia do objeto.
   - O veredito é **uma composição sobre a janela de tempo da conciliação**, não um estado num instante.
   - O que segura cada parte:
     - `succeeded` e `canceled` são finais para o PaymentIntent, e um estorno não muda o estado dele;
     - a `latest_charge` de um PaymentIntent `succeeded` não muda;
     - o que muda depois da leitura (um estorno, o estoque) torna a conciliação velha, e isso já estava declarado: concilie de novo antes de decidir.
4. **Associação incorreta por alterações concorrentes.**
   - A associação identificador → pedido vem da linha confiável, não do provedor. Os campos lidos só a corroboram, e cada um é comparado com a mesma linha.
   - Uma alteração concorrente pode fazer o vínculo falhar, e a missão sai "desconhecida" (conservador). Isso inclui uma edição legítima de `description` ou `customer` no Dashboard, o que cria um problema de disponibilidade: declarado.
   - Ela também pode, editando e desfazendo entre as leituras, fazer o vínculo passar por valores que são exatamente os da linha. Não pode associar o identificador a outro pedido.
   - A ordem `fulfillable(order)` usa o `order` que passou pelo vínculo, não uma releitura.

**Impacto na correção da missão da A3:** nenhum veredito de missão concluída errado sob H-S1 e com os registros íntegros.

Fica declarado, para a A4 e a E7:
- conferir na Stripe (Sandbox, quando autorizado) as regras de atualização, a captura automática e o par `amount`/`amount_received`;
- a conciliação poderá ler `amount_received` e `capture_method` para tirar H-S1. Isso muda o programa e a raiz do Codex, fora desta fase;
- a disponibilidade sob edição legítima dos campos.

### 10.13 Nona revisão (sobre `6488682`) e dívidas que ficam

Escopo, por diretriz de 06/12: só a correção posterior à oitava rodada e as consequências dela.

**Resultado: nenhum achado impeditivo.**

- **Regressões da regra nova.** A regra do `value` da recuperação não cria nenhum erro 2 e não leva a nenhuma conclusão indevida. Nas execuções reais deste commit (137 execuções do `athc`, 148 retratos), comparadas com os utilitários de `dcfda69`, só há diferença de 3 para 0, em 12 retratos: os 6 casos genuínos da MÉDIA da 8ª e 6 trocas por journal vazio, todas com o mesmo veredito do journal real.
- **Journal vazio ou cortado.** Foram 21 912 trocas por journal vazio e 56 309 cortes, em todas as posições. Nenhuma missão concluída indevida, nenhum veredito menos conservador. O último journal vazio ou cortado nunca dá 0.
- **Matrizes da 8ª reavaliadas.** Nos 8 712 retratos da matriz não houve nenhuma diferença. Nos casos especiais, as únicas diferenças são os 5 da MÉDIA da 8ª, agora corretos.
- **Ligação conferida não basta para concluir a missão.** É preciso também que o último journal termine (`end`/`abort`), que a conciliação seja atual (velha dá 2; ausente dá 3) e que a ligação da própria conciliação seja conferida.
- **Mutações.** `git diff 4fafecf 6488682` toca só `bench/agent01/mutacoes_a3.json` e este documento, e nenhum teste lê esses arquivos. O JSON confere (72/72, árvore limpa). Uma amostra de 9 mutações rodada no HEAD foi toda detectada.
- **CI e testes.** CI 7/7 em `6488682`. As suítes passam: 31, 33, 25, 9 e 14 testes Rust; 44 testes Python.

**A janela entre o cabeçalho do WAL e o `origin` da fita.** O procedimento abaixo substitui o que estava em 10.11.

A ordem no código é: o cabeçalho do WAL, gravado com fsync; o renome da fita anterior para `.orphan`; a abertura da fita nova; o `origin`. Uma queda deixa um de três estados:
- (a) a fita da execução anterior no caminho;
- (b) nenhuma fita;
- (c) uma fita de 0 bytes.

As condições que demonstram que **nenhuma operação externa ocorreu** (todas exigidas, conferidas numa cópia):

- **W1.** O WAL tem exatamente 1 registro, o cabeçalho, sem `intent`, `close`, `escalate` nem registro de saga.
- **W2.** Não há fita desta execução. Ou `<wal>.tape` está ausente, ou tem 0 bytes, ou o `origin.run` dela é de **outra** execução. No último caso, as marcas e o `nonce` da última batem com os journals daquela outra execução, sem `resume` acrescentado.
- **W3.** O journal do `run` existe com 0 bytes, e nenhum journal tem `start.step.run` igual ao do cabeçalho.
- **W4.** Uma `.orphan`, se houver, é de outra execução (pelo `origin.run`).

Com W1–W4, os registros bastam:
- toda operação não reversível exige chave (W0005);
- a intenção vai ao disco, com fsync, antes do envio;
- leituras e chamadas ao modelo só acontecem depois do `origin` e do `start`, ambos com fsync.

Se alguma condição falha, a execução agiu: a decisão é humana, com consulta ao provedor. A consulta ao provedor também serve de defesa adicional se o fsync do armazenamento for duvidoso.

**Procedimento**
0. **Pressuposto: nenhuma execução concorrente sobre os mesmos registros** (nenhum `run`, `resume` ou `recover` em andamento, nem outro processo com acesso ao WAL, à fita ou aos journals) durante todo o procedimento. Se essa condição não puder ser estabelecida, não recomendar reinício automático: a decisão é humana, com consulta ao provedor (diretriz de 06/12).
1. **Não** rodar `resume` neste WAL. Ele executa e cobra (9ª revisão, `b2-resume-novo`), e um `run` depois dele cobra de novo (`b2-doc-apos-resume`: duas cobranças).
2. Copiar (`cp -a`) para `investigacao-<run>-<data>/` o WAL, os `.lock`, a fita, a `.orphan` e os journals, com sha256 de cada um.
3. Conferir W1–W4 na cópia. Se uma falhar, parar.
4. Mover, **sem apagar**, o WAL só com cabeçalho, a fita vazia ou ausente e o journal vazio para o arquivo. A fita de outra execução volta para junto do WAL dela, ou é arquivada, e nunca fica neste caminho.
5. Fazer um `athc run` novo, com WAL, journal e `--run-id` novos.

A 9ª revisão executou o procedimento nos três estados: missão 0 com 1 cobrança.

**Dívidas não impeditivas (classificadas, para a próxima mudança de código)**

| | dívida | classe |
| --- | --- | --- |
| D1 | `estado.py`, no estado (b) da janela: responde 3, "interrompido", e o texto manda retomar com `athc resume`. O texto devia apontar para o procedimento acima quando o WAL só tem o cabeçalho e não há fita | MÉDIA |
| D2 | `athc resume` com falha ao abrir o journal diz "nada foi executado" depois de a fase 1 ter reenviado e fechado operações | BAIXA |
| D3 | `_segmento_vazio` também ignora um `value` gravado ao vivo, quando a chave depois é fechada pela recuperação (queda em `confirmed:N`). A docstring ("o passo não executou nada") é mais estreita do que a regra. Sem veredito diferente do journal real nos 6 casos medidos. `journal.rs:44` ignora erro de escrita: um disco cheio pode produzir um journal vazio genuíno; no último passo, o resultado é 3 | BAIXA |
| D4 | o `run` renomeia a fita para `.orphan` por cima de uma `.orphan` existente, e a anterior se perde; o `resume` não confere o `run` da fita contra o do WAL (anterior à A3) | BAIXA |
| D5 | o comentário do `conciliacao.ath` sobre a imutabilidade dos campos (10.12). **Corrigida na E7.1** (`docs/E7-1.md`) | BAIXA |
| D6 | a conciliação lê `amount`, não `amount_received`, nem `capture_method` (H-S1, 10.12) | MÉDIA, para a A4 |

Classificação da diretriz de 06/12: D1, D2 e D4 são **bloqueios operacionais da A4**; D3 fica como dívida técnica; D5 foi corrigida na primeira alteração de código seguinte (E7.1); D6 se resolve na preparação da A4.

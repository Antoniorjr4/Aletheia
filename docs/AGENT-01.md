# Λgent-01: agente de cobrança sobre o contrato da Stripe API v1

Demonstrador de uma execução governada pela linguagem contra uma API real de pagamentos. As
fases A0 a A6 são autorizadas uma a uma pelo Antonio. Este documento registra o que cada fase
entregou, o que ficou em aberto e o que **não** é afirmado.

| fase | conteúdo | estado |
| --- | --- | --- |
| A0 | levantamento documental, viabilidade, contratos | entregue em 01/12/2026 |
| A1 | programa certificado, provedor local, testes offline | **entregue em 01/12/2026 (este documento)** |
| A2 | extensões da ligação (`bind`) e guarda de janela | **não autorizada** |
| A3 | quedas e retomadas com a ligação nova | não autorizada |
| A4 | sandbox real, workflow manual, modelo roteirizado | não autorizada |
| A5 | modelo da Groq, teto proposto de US$ 3,00 | não autorizada |
| A6 | relatório e revisão final | não autorizada |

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

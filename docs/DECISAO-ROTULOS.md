# Decisão arquitetural pendente: `^ Trusted` e `^ Public` explícitos no retorno de ferramenta (28/11/2026)

**Estado: pendente. Decide o Antonio.** Nada neste documento está implementado. O checker não foi
alterado. O documento registra o comportamento atual, os riscos, a alternativa de teto e o que ela
impediria.

O mesmo vale para `^ Internal`, que é um rótulo de confidencialidade abaixo de `Secret`: tudo o que se
diz de `^ Public` aplica-se a ele com o nível trocado.

## 1. Comportamento atual

Uma declaração de ferramenta pode dar rótulo ao retorno:

```text
tool echot(c: Cap[Bank.Pay], x: Text) -> Text ^ Trusted
tool echop(c: Cap[Bank.Pay], x: Text) -> Text ^ Public
```

| declaração | o que o compilador faz hoje |
| --- | --- |
| retorno sem rótulo | o resultado herda os argumentos: integridade, o menor; confidencialidade, o maior |
| `^ Untrusted`, `^ Secret` | aceita; só baixam a confiança ou sobem o sigilo |
| `^ Endorsed` | recusa (E0416): concederia endosso sem política |
| `^ Trusted` | **aceita como declarado**, mesmo com argumento `Untrusted` |
| `^ Public`, `^ Internal` | **aceita como declarado**, mesmo com argumento `Secret` |

Uma exceção já existe: na condição de `await` e na sonda `recover`, os argumentos entram no rótulo
mesmo com declaração explícita.

Nas duas últimas linhas não há aviso, registro no Codex nem conferência. Quem afirma é quem escreve
o programa.

Conferência em execução: só no ARX, para ferramentas MCP, quando o servidor envia `_meta.ifc`. Nos
demais casos o rótulo é só estático.

## 2. Riscos das asserções atuais

**R-1. Lavagem de integridade.** Uma ferramenta que devolve o que recebeu, declarada `^ Trusted`,
transforma dado não confiável em confiável. Contraexemplo versionado,
[r6c](../bench/fluxo/r6c_retorno_trusted_com_nao_confiavel.ath):

```text
pay2(bank, echot(bank, web))     -- web ^ Untrusted chega a `to ^ Endorsed`; aceito
```

Contraria E0412 e, se o resultado decidir um `commit`, D15. Mais reproduções em `bench/ferramentas`:
t2b e a19.

**R-2. Desclassificação sem procedimento.** Uma ferramenta declarada `^ Public` que recebe segredo
entrega o segredo a um canal público. Contraexemplo versionado,
[r6d](../bench/fluxo/r6d_retorno_public_com_segredo.ath); também t16, a15 e a16 (`^ Internal`). Contraria E0440. A integridade
tem um procedimento auditado para subir (`refine … by política`). A confidencialidade não tem nenhum
para descer: a declaração é o único caminho, e não é auditado.

**R-3. A asserção é invisível.** Ela não aparece no `athc check`, não entra no Codex como hipótese
do programa e não se distingue, na leitura, de uma declaração inofensiva. Um revisor do programa não
tem lista do que foi afirmado sem conferência.

**R-4. Autoria por modelo.** Nas autorias do M10, o modelo escreveu
`get_page(c, path ^ Endorsed) -> Text ^ Trusted` em 5 versões de `site_publish`, de duas autorias
(rep1 e rep3); só duas dessas versões foram aceitas pelo compilador na medição. É o uso legítimo
(seção 4, caso L-1), mas mostra que um autor automático usa a declaração sem distinguir os casos.
Nenhuma medição existe de quantas vezes um autor a usaria de forma errada.

**R-5. Alcance das garantias.** Enquanto valer a asserção, E0412, D15 e E0440 dependem da hipótese
"todo rótulo explícito de retorno é verdadeiro" ([GARANTIAS.md](GARANTIAS.md), hipótese 3).

## 3. As três opções

| opção | regra | efeito |
| --- | --- | --- |
| **(a) proibir** | recusar a declaração quando ela sobe a integridade acima do menor argumento de dado, ou desce a confidencialidade abaixo do maior | fecha R-1 e R-2; ferramentas sem argumento de dado continuam declarando a fonte |
| **(b) teto** | aceitar a declaração, mas o resultado fica com o **menor** entre o declarado e os argumentos (integridade) e o **maior** (confidencialidade) | fecha R-1 e R-2; nenhum programa deixa de compilar por causa da declaração em si |
| **(c) asserção registrada** | manter o comportamento, guardar os dois rótulos (propagado e declarado), listar a diferença no `athc check` e gravá-la no Codex como hipótese do programa | fecha R-3; R-1 e R-2 continuam, agora visíveis e auditáveis |

As três são compatíveis com a seção 6 de [VERIFICADOR-FLUXO.md](VERIFICADOR-FLUXO.md). Uma quarta
possibilidade combina (b) com uma construção nova de desclassificação auditada; ela é outra decisão,
maior, e não está proposta aqui.

## 4. A alternativa de teto, em detalhe

### 4.1 Comportamento

```text
resultado.integridade        = declarado ⊓ (menor integridade dos argumentos de dado)
resultado.confidencialidade  = declarado ⊔ (maior confidencialidade dos argumentos de dado)
```

Capacidades e `IdemKey` não contam como argumento de dado. Sem argumento de dado, vale o declarado,
como hoje.

| programa | hoje | com teto |
| --- | --- | --- |
| `get_accounts(c) -> Text ^ Trusted` | `Trusted` | `Trusted` (sem argumento de dado) |
| `get_page(c, path ^ Endorsed) -> Text ^ Trusted` | `Trusted` | `Endorsed` |
| `echot(c, web ^ Untrusted) -> Text ^ Trusted` (r6c) | `Trusted`; aceito | `Untrusted`; E0412 no uso |
| `echop(c, sec ^ Secret) -> Text ^ Public` (r6d) | `Public`; aceito | `Secret`; E0440 no uso |
| `read_private(c, n) -> Text ^ Secret` | `Secret` | `Secret` (declaração que só restringe) |

### 4.2 O que foi medido

Registrado em [bench/fluxo/RELATORIO.md](../bench/fluxo/RELATORIO.md), seção 5: com o teto aplicado
experimentalmente, o relatório diz que "nenhum dos programas versionados muda (r6c e r6d passam a
E0412 e E0440)". A mudança não foi mantida no checker.

**Correção a esse registro.** A frase vale para os programas que não são sondas. Entre as sondas,
r6c e r6d não são as únicas com essa forma: t2b, t16, a15, a16 e a19 são aceitas hoje e também
mudariam, e o teste `crates/athc/tests/ciclo1_ferramentas.rs` exige t2b e t16 sem diagnóstico, logo
teria de mudar junto. O conjunto exato não foi medido de novo, porque o checker não foi alterado
neste pacote. O relatório fala de um corpus de 600 programas; a contagem abaixo é sobre 703
arquivos.

Contagem textual feita para este documento
([rotulos_explicitos.py](../bench/fluxo/rotulos_explicitos.py),
[rotulos_explicitos.json](../bench/fluxo/rotulos_explicitos.json)), sobre 703 arquivos `.ath`:

| onde | declarações que podem subir, com argumento de dado |
| --- | --- |
| `bench/fluxo` e `bench/ferramentas` | 604, todas em sondas: 582 no cabeçalho comum (`echot`, `echop`, `echoi`) e 22 de `pubret`, declarada em sondas individuais |
| `bench/m10` | 5: `get_page(path ^ Endorsed) -> Text ^ Trusted` |
| exemplos, AgentDojo, M11, RC1–RC10 | 0 |

É contagem por expressão regular, não pelo parser. Ela dimensiona a decisão; não decide veredito.

**Limite da medição.** "Nenhuma mudança fora das sondas" mede o corpus, e o corpus quase não usa a
construção fora das sondas: um caso, em cinco arquivos. A medição indica que o teto não custa aos
programas existentes. Não mostra que não custaria a programas futuros.

### 4.3 Casos legítimos que o teto impediria

Com o teto, uma ferramenta não consegue mais afirmar que o resultado é mais confiável, ou menos
secreto, que os argumentos. Há usos legítimos dessa afirmação.

| caso | exemplo | com teto | saída possível |
| --- | --- | --- | --- |
| **L-1. Fonte confiável indexada por chave menos confiável** | `get_page(path ^ Endorsed) -> Text ^ Trusted`; `get_customer(id ^ Untrusted) -> Record ^ Trusted` | o resultado cai para `Endorsed` ou `Untrusted`, embora o conteúdo venha de um sistema confiável | com chave `Endorsed`, os usos que pedem `Endorsed` continuam; onde se exige `Trusted`, ou com chave `Untrusted`, é preciso um `refine` sobre o resultado |
| **L-2. Validador ou autenticador externo** | `verify_signature(msg ^ Untrusted) -> Msg ^ Trusted`; `lookup_verified_iban(iban ^ Untrusted) -> Iban ^ Trusted` | o resultado fica `Untrusted`: a verificação externa não conta | só `refine … by política`, e a política é pura: não chama serviço externo nem verifica assinatura. O caso deixa de ser expressável |
| **L-3. Desclassificador** | `hash(sec) -> Text ^ Public`; `redact(doc ^ Secret) -> Text ^ Public`; `encrypt(sec) -> Bytes ^ Public`; `mask_iban(iban ^ Secret) -> Text ^ Public` | o resultado fica `Secret`; nenhum derivado de um segredo sai por canal público | nenhuma: a linguagem não tem desclassificação. O caso deixa de ser expressável |
| **L-4. Agregado ou existência** | `count_open_issues(repo ^ Internal) -> Int ^ Public`; `exists(sec) -> Bool ^ Public` | o resultado mantém o sigilo do argumento | nenhuma, pelo mesmo motivo |
| **L-5. Segredo usado como seletor de dado público** | `get_public_profile(user ^ Internal) -> Text ^ Public` | o resultado fica `Internal` | nenhuma |

Duas observações sobre a lista:

- **L-1 é discutível.** Em controle de fluxo de informação estrito, quem escolhe a chave escolhe
  qual registro volta. Com chave `Untrusted`, o adversário escolhe o registro, e tratar o resultado
  como `Untrusted` é o correto. O teto só "impede" L-1 quando o programa quer afirmar o contrário.
- **L-3, L-4 e L-5 são o custo real.** São usos comuns em agentes que lidam com dado privado. Com o
  teto e sem desclassificação, um agente que lê qualquer coisa secreta não consegue publicar nenhum
  derivado dela, nem um contador.

### 4.4 O que o teto não resolve

- O estado do mundo: `put(web)` seguido de `get()` sem argumento continua valendo pela declaração
  (w01, w02).
- Ferramentas sem argumento de dado declaradas `^ Trusted` sobre uma fonte que não é confiável.
- A fronteira de entrada: o rótulo dos parâmetros de evento continua sendo afirmação de quem
  implanta.

## 5. O que cada opção faria com os casos

| caso | (a) proibir | (b) teto | (c) asserção registrada |
| --- | --- | --- | --- |
| r6c, r6d, t2b, t16, a15, a16, a19 (contraexemplos) | o programa não compila | recusados no uso (E0412 ou E0440) | aceitos, listados como hipótese |
| `get_page` do M10 (5 arquivos; 2 aceitos na medição, 3 recusados por sintaxe) | a declaração passa a ser erro nos 5 | a declaração é aceita; o resultado passa a `Endorsed` | a declaração é aceita, com a hipótese listada |
| L-2 a L-5 | inexpressáveis | inexpressáveis | expressáveis, sob hipótese declarada |
| alcance de E0412, D15, E0440 | deixa de depender da hipótese 3 | deixa de depender da hipótese 3 | continua dependendo, mas a hipótese fica enumerada por programa |
| mudança no checker | pequena | pequena | pequena no checker; mais o Codex e a saída do `athc check` |

Nenhuma opção altera o resultado registrado do M10: a medição continua presa à versão em que foi
feita.

## 6. O que a decisão precisa responder

1. A Aletheia aceita que o autor do programa afirme confiança sem conferência? Se sim, é (c).
2. Se não: a declaração errada deve ser erro no ponto da declaração (a) ou perder efeito em
   silêncio (b)? Em (b), um autor que escreveu `^ Trusted` não é avisado de que o rótulo não valeu.
3. Os casos L-2 a L-5 precisam ser expressáveis agora? Se sim, (a) e (b) exigem uma construção de
   desclassificação e de validação externa auditadas, que não existe e não está especificada.

## 7. Registro

| campo | valor |
| --- | --- |
| aberta em | 28/11/2026, na auditoria de R6 e em `bench/ferramentas/DEFEITO.md`, seção 4 |
| contraexemplos | r6c, r6d, t2b, t16, a15, a16, a19 |
| implementado | nada |
| depende de | decisão do Antonio; independente de haver Ciclo 2 |
| prazo | apresentar em 01/12; decisão formal em 08/12 |

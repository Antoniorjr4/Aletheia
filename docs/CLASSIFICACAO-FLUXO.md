# Classificação dos casos conhecidos de fluxo de informação (28/11/2026)

Estado em 775a09b. **E0412, D15 e E0440 não têm demonstração completa na implementação atual**:
há programas aceitos pelo compilador que as contrariam, reproduzidos nos dois runtimes.

A classificação é por caso, em [bench/fluxo/classificacao.json](../bench/fluxo/classificacao.json).
"Reproduzida nos runtimes" quer dizer que a conferência de não-interferência
([bench/fluxo/revisao/nao_interferencia.py](../bench/fluxo/revisao/nao_interferencia.py)) mudou o
observável protegido variando **só** o dado protegido (`web`, Untrusted, para E0412 e D15; `sec`,
Secret, para E0440), com o dado confiável fixo, igual no ARX e no Python. O observável é a sequência
de chamadas a ferramentas irrevogáveis (D15), a ferramentas com parâmetro `^ Endorsed` (E0412) ou a
ferramentas com parâmetro `^ Public` (E0440), com os argumentos. "Por análise" quer dizer que o
programa é aceito e o fluxo existe no texto, mas os oráculos do teste não o mostraram: as
ferramentas do teste não falham por conteúdo, o modelo roteirizado é constante, não há timeout.

As cinco categorias não são equivalentes. Só as duas primeiras contrariam o que as garantias
afirmam; a terceira é uma exclusão escrita; a quarta é custo, não risco; a quinta pede decisão.

## 1. Violação reproduzida nos runtimes

**Abertas (12):**

| classe | casos | garantia |
| --- | --- | --- |
| ordem de avaliação na chamada: um `return` num argumento decide a chamada | c04, c05, c06 | D15, E0440, E0412 |
| `return` decide se a iteração seguinte roda | q08 (`for`), q09 (`any`), q10 (`for`) | D15, D15, E0440 |
| `atomic`: a continuação do corpo depois de uma operação que pode falhar | x_c07, x_c08, a05 (`await` sobre segredo), a06 (divisão) | E0440, E0412, E0440, E0412 |
| `atomic`: a sonda `recover` roda depois da falha | x_a01, x_a02 | E0440, E0412 |

**Corrigidas neste ciclo (16):** R1 `&&`/`||` (r1a, r1c, r1d, r1e, r1f); R2 quantificadores (r2a,
r2b, r2d, r2g); R3 listas literais (r3a–r3e); R6 retorno `^ Endorsed` (r6b) e `sample` (r6a, que é
violação do contrato de autoridade, não de não-interferência: a saída do modelo, inclusive um
destinatário fora da lista, chegou a `pay2(to ^ Endorsed)`). Também corrigidas, no lote anterior,
as reproduções de `bench/ferramentas` (t1, t1b, t1c, t4, t5…, t21, t22), em que o valor não
confiável ou secreto aparecia nos próprios argumentos do efeito.

## 2. Violação identificada por análise, sem execução

**Abertas (9):** a sonda `recover` e a continuação do corpo de `atomic` quando quem falha é uma
ferramenta que o teste não faz falhar (a01, a02, c07, c08); `refine` dentro do corpo de `atomic`
(a03, a04: a chamada ao provedor é feita por `refine`, que não acumula a falha); o piso de saída
depois de um `refine` cujo `else` retorna, com rascunho secreto (c10, c10b); o tratador
`timeout_unknown` decidido por uma chamada com argumento secreto (tu01).

**Corrigidas (8):** `ok(bank, web) || {…}` (r1b: o teste devolve sempre `true`); R4, a
confidencialidade do prompt em `refine`, `sample`, `keeping` e no `else` (r4a–r4g: o modelo
roteirizado não copia o segredo do prompt).

## 3. Limitação deliberada da garantia (3)

- **Canal de terminação** (a07, reproduzida): `atomic` sem tratador cuja falha encerra o handler; o
  efeito seguinte só roda se não houve falha. Excluído desde a RC10 (não-interferência insensível
  a terminação).
- **Estado do mundo** (w01, w02, reproduzidas): `put(web)` e depois `pay2(get())`. Hipótese
  declarada: o retorno de ferramenta sem argumento vale pela declaração; o que o programa escreveu
  no mundo não é rastreado.

Reproduzidas não muda a categoria: são exclusões escritas do alcance. Mas são exclusões que um
leitor não suporia, e precisam estar no texto das garantias.

## 4. Problema de precisão: recusa conservadora (4)

- r2c: `sum` sobre lista literal de tamanho fixo com item não confiável e efeito no corpo. O número
  de iterações não depende do dado; a recusa segue a regra do `for`. Foi apresentada no relatório de
  R1–R4 como reprodução de violação; **reclassificada aqui**: a não-interferência vale.
- r2e: quantificador sobre lista de um elemento, rebaixado pelo próprio valor sem haver iteração
  seguinte. Também apresentado como reprodução; também reclassificado.
- fp01: o tamanho de uma lista literal com item secreto sai `Secret` (R3).
- p21: `atomic` interno com os dois tratadores ainda contamina o externo.

## 5. Questão de desenho não decidida (3)

- c09 e R5: o `else` de `refine` não rebaixa `pc_data` (o veredito é de política auditada); o piso
  de saída usa `pc_data` também para E0412 por contexto. Corrigir quebra `examples/remediate.ath`.
- r6c: retorno `^ Trusted` explícito com argumento não confiável: asserção do programador, não
  conferida.
- r6d: retorno `^ Public` explícito com argumento secreto: desclassificação sem procedimento.

## Correção ao relatório anterior

`bench/fluxo/RELATORIO.md` apresentou 26 reproduções "que o compilador anterior aceitava e que agora
são recusadas". Isso continua certo sobre a aceitação. Sobre o que elas mostram, a conferência de
não-interferência separa: 16 violações reproduzidas, 8 por análise e 2 recusas conservadoras
(r2c, r2e), que não eram violação.

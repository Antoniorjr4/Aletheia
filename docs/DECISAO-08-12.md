# Relatório de decisão de 08/12/2026: encerramento do Ciclo 1 (escrito em 28/11)

Orçamento: gasto adicional com API neste fechamento **US$ 0,00**; acumulado do ciclo **US$ 1,1504**
contra o limite de US$ 1,00 (passado na autoria do M11, em 26/11); trava dos jobs pagos em zero
([bench/orcamento/AUTORIZACAO.json](../bench/orcamento/AUTORIZACAO.json)). Nenhum merge. PR #17
aberto como rascunho. Nenhum benchmark foi refeito, nenhum critério foi mudado, nenhum resultado
original foi alterado.

## 1. A régua do ciclo, aplicada

A regra fixada antes do ciclo ([CICLO-1.md](CICLO-1.md), "Régua de aceite"): *"se o ciclo não
reduzir o custo de mudança preservando a vantagem verificável e a segurança, a recomendação passa a
ser encerrar. A régua não muda depois do resultado."*

| condição da regra | resultado | atende? |
| --- | --- | --- |
| reduzir o custo de mudança | P3: 78 × 50 linhas (contra); P3b: 83 × 102, 0,81 (a favor), com 16 × 6 tentativas | não de forma consistente: uma medição cega contra, uma a favor |
| preservar a vantagem verificável | detecção estrutural mantida (M4, M4-ext X1); X2 não detectado; a correção da E0453 não se sustentou e virou aviso | parcial |
| preservar a segurança | E0412, D15 e E0440 com 25 contraexemplos conhecidos, 12 reproduzidos nos dois runtimes; parte é anterior ao ciclo e foi achada por ele | não demonstrada |
| autoria por modelo (item 8 da régua) | M10 não superior; M11 interrompido, local desfavorável, utilidade e critério principal não avaliados | não |

**Pela regra pré-registrada, a recomendação é encerrar.** A proposta de Ciclo 2 da seção 7 é
apresentada porque foi pedida e como alternativa a ser decidida contra essa recomendação, não como
continuação implícita.

## 2. Garantias efetivamente demonstradas

| garantia | como está demonstrada | alcance |
| --- | --- | --- |
| T1 solidez, T2 efeitos com `Cap[E]` linear, T3 não-interferência com endosso robusto, T6 recuperação de sagas, T9 ciclo de vida das chaves | provas Lean 4, sem `sorry`, axiomas auditados no build | **o núcleo λ_Ath**, não o checker de superfície |
| equivalência de execução Lean × ARX × Python | tripé diferencial; 1000/700/900 sementes nesta etapa | o fragmento do núcleo que o gerador cobre |
| efeito sem capacidade (E0502) | checker + T2 no núcleo | superfície testada; núcleo provado |
| `requires` conferido na fronteira do efeito (R0630), nos dois runtimes | monitores não tocados no ciclo; testes de reprodução | toda chamada com contrato |
| obrigação descarregada no `refine` só quando demonstrada | B1, B2, F1–F3, G, H1 reproduzidos, corrigidos e revisados | a análise de obrigações; defeito da análise vira R0631 em execução |
| prompt com o inventário da política (E0421), política por literal (E0422), orçamento de pior caso (B0201), journal encadeado | checker, testes, `verify-journal` | superfície |

## 3. Garantias parciais e hipóteses não verificadas

- **E0412, D15 e E0440 não têm demonstração completa na implementação atual.** Corrigidos no ciclo:
  o retorno de ferramenta sem rótulo, a falha dentro de `atomic` (parcialmente), `&&`/`||`,
  quantificadores, listas literais, `infer`/`refine`/`keeping`, `sample` e o retorno `^ Endorsed`.
  Abertos: 12 violações reproduzidas e 9 por análise ([CLASSIFICACAO-FLUXO.md](CLASSIFICACAO-FLUXO.md)).
- **Hipóteses escritas:** não-interferência insensível a terminação; o retorno de ferramenta sem
  argumento vale pela declaração (o estado do mundo não é rastreado); `^ Trusted`/`^ Public`
  explícitos são asserções não conferidas.
- **Superfície × núcleo:** as provas são do núcleo; a correspondência com o checker de superfície não
  é demonstrada nem testada (o tripé confere execução, não decisão do checker).
- **E0453** (mistura de operações aprovadas): aviso experimental; 5 fugas conhecidas; não certifica.
- **Agregação pura** sobre lista endossada fora de qualquer garantia.
- **Lógica de política:** o erro mais frequente no catálogo cego do M4 não é pego por nenhum lado.

## 4. Resultados favoráveis e desfavoráveis

| medição | resultado | sentido |
| --- | --- | --- |
| M1 (anterior ao ciclo; contra um laço de tool-calling **ingênuo**) | simulado: ataques 6/6 × 0/6; ao vivo: 12/12 × 2/12, ações fora da política 12 × 0 | a favor, contra uma linha de base fraca |
| M4 (17/11) | detecção na compilação: autor 16/17 × 0/17 (Pysa 1/21); cego, exprimível nos dois: 1 × 0 em 7 | a favor na detecção |
| M4-ext | X1 (fluxo implícito por `return`) detectado só pela Aletheia; X2 (mistura de operações) detectado por ninguém | misto |
| M3 (17/11) | 90 × 68 linhas | contra |
| P3 (26/11) | 78 × 50 linhas, critério não atendido | contra |
| P3b (26/11) | 83 × 102 (0,81), critério atendido; tentativas 16 × 6; uma regra no host | a favor nas linhas, com custo em tentativas |
| M10 (20/11) | A1 2/24 × 10/24 (p = 0,0215, a favor do Python); final segura 16/24 × 23/24; tokens 30% menores | contra |
| M11 (26/11) | interrompido após 32 de 48 autorias; local: 1ª versão segura 0/16 × 11/16, final segura 6/16 × 13/16; utilidade e critério principal não avaliados | contra (local), incompleto |
| auditoria de segurança do ciclo | defeitos reais achados e corrigidos com reprodução (obrigações, retorno de ferramenta, R1–R4, R6); 25 contraexemplos abertos | a favor como processo; **contra** a afirmação de que as garantias de fluxo estavam demonstradas |

O parecer de 26/11 disse que "as garantias seguraram: nenhuma violação passou por fora da política
escrita". Isso valia para as medições feitas (M4, M11 local), não para as garantias em geral: a
auditoria posterior achou programas aceitos que as violam, alguns anteriores ao ciclo.

## 5. Limitações de expressividade e autoria

- **Autoria:** M10 e M11 desfavoráveis. A contribuição da familiaridade do modelo com Python não foi
  isolada da contribuição da linguagem, do guia e dos diagnósticos.
- **Correções pós-M11 sem efeito medido:** renomeação de campo no padrão, texto da E0422, palavra
  reservada. A medição do M11 continua presa a `0e33b10`; o efeito sobre a autoria só se mede com nova
  autoria paga.
- **Vocabulário de política:** faixa numérica numa linha confiável; conjunto de caracteres (D5 do
  P3b, que foi para o host); relação entre campos de operações diferentes (X2, só aviso).
- **Sintaxe:** os autores escreveram Rust dentro da Aletheia (`let` em posição de expressão, `then`, `!`).
- **Recusas conservadoras** do verificador de fluxo, registradas (r2c, r2e, fp01, p21), e as da E0453.

## 6. Revisão e PR

- **Revisões independentes neste fechamento** (agentes separados, sem custo de API): três rodadas da
  E0453 (cada uma achou uma classe nova; rebaixada a aviso); duas do retorno de ferramenta e da falha
  em `atomic`; uma adversarial de R1–R4/R6 e das extensões de `atomic` (25 fugas, cinco classes). As
  sondas de todas estão versionadas com o veredito conferido em teste.
- **PR #17**, ramo `consolidacao/ciclo-1`: rascunho, aberto, sem merge. CI verde nos 7 jobs a cada
  push, inclusive as provas Lean; o último conferido antes deste documento foi 2670978.

## 7. Proposta de Ciclo 2 (não autorizada)

**Objeto:** o verificador de fluxo uniforme especificado em [VERIFICADOR-FLUXO.md](VERIFICADOR-FLUXO.md):
resumo de saídas abruptas por expressão, regra da continuação, ordem de avaliação, ponto fixo nos
laços, autoridade dos rótulos separada, semântica de referência executável com oráculos
adversariais, e a prova no núcleo estendido.

**Fases, cada uma com saída verificável e ponto de parada:**

1. referência executável, oráculos adversariais e gerador; medir o checker atual contra ela (sem
   mudar o checker) — dá a taxa de fuga e de falso positivo de hoje;
2. as decisões abertas (terminação, transporte, mundo, asserção de confiança), com a medição da fase
   1 em mãos;
3. o módulo de fluxo no checker; os critérios 1, 2, 4 e 5 da seção 8.7 da especificação;
4. Lean: núcleo com `return` e curto-circuito, T3 e confidencialidade estendidos (critério 3).

**O que ele não resolve:** autoria por modelo e manutenção, que ficam como eixos independentes; o
resultado do Ciclo 1 nesses eixos não muda com melhorias de segurança.

**Alternativas à decisão:**

- **encerrar**, como a régua recomenda, publicando as garantias com o alcance que de fato têm
  (seções 2 e 3) e os resultados como estão;
- **reduzir as afirmações e manter**, sem Ciclo 2: reescrever o texto de E0412, D15 e E0440 com as
  hipóteses e as fugas conhecidas, e parar;
- **Ciclo 2 só com a fase 1**, que é barata e responde, com números, quanto o checker atual erra
  antes de investir no resto.

O checkpoint de 01/12 e a decisão de 08/12 permanecem.

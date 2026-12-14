# Proposta: texto ASCII para um teto de entrada justo

14/12/2026. **Proposta. Nada disto foi implementado.** O verificador, os runtimes, o Codex e os
teoremas continuam como na `main`. Esta nota registra o problema, o desenho proposto e o que uma
implementação teria de provar e testar.

## 1. O problema

No perfil de produção, o orçamento de cada `infer` é provado com a entrada contada em bytes
([E6-ENTRADA.md](E6-ENTRADA.md)). Para um valor de texto, o verificador só conhece o teto de
**caracteres** (`Text[..n]`, `fit(x, N)`), e um caractere pode ocupar até 4 bytes em UTF-8. O teto
de um texto é, então, 4 bytes por caractere, e como a regra do perfil padrão é 4 caracteres por
token, o teto em produção é até 16 vezes o do perfil padrão para o mesmo campo.

Medido na `main` de 14/12/2026:

| programa | perfil padrão | perfil de produção |
| --- | --- | --- |
| `demos/01-orcamento/pesquisa.ath` | 4.684 tok | 36.450 tok |
| `examples/sprint1/entrada.ath` | 94 tok | 837 tok |
| `examples/rc3/treasury.ath` | 9.432 tok | 108.246 tok, e uma inferência passa da janela de 32.768 |

O teto é sólido, mas é pago por todo programa, inclusive aqueles cujo texto é, de fato, ASCII:
identificadores, números de pedido, nomes de serviço, linhas de log, JSON de ferramentas. Para
esses, 1 caractere é 1 byte, e o teto justo é 4 vezes menor.

## 2. O desenho

Um refinamento novo de `Text` que limita o **alfabeto**, não só o comprimento:

```
Text[ascii, ..n]      -- até n caracteres, todos em U+0020..U+007E, mais \n e \t
```

Regras:

1. **Subtipo.** `Text[ascii, ..n]` é aceito onde se espera `Text[..m]` com `n ≤ m`. O contrário
   não: `Text` não é aceito onde se espera `Text[ascii, ..n]`.
2. **Introdução.** Um valor só ganha o refinamento por um destes caminhos:
   - literal do programa que seja ASCII (decidido na compilação);
   - `text(n)` de um inteiro (dígitos e sinal);
   - `ascii(x, N)`: nova primitiva, análoga a `fit`. Devolve os primeiros `4·N` caracteres de `x`
     **se todos forem ASCII** e falha com um código novo de execução se algum não for. Não
     substitui nem remove caracteres: troca silenciosa é perda de informação e é canal;
   - parâmetro de evento ou resultado de ferramenta declarado `Text[ascii, ..n]`: o runtime
     confere na fronteira (como já confere `Text[..n]`) e recusa o valor fora do alfabeto;
   - `++`, `join` e `lower` de operandos ASCII.
3. **Custo.** No teto em bytes, um caractere de `Text[ascii, ..n]` conta 1 byte em vez de 4. No
   perfil padrão nada muda (a regra continua 4 caracteres por token).
4. **Dentro de valores.** Em registros e listas mostrados no prompt, um campo `Text[ascii, ..n]`
   conta o escape real do ASCII: no máximo 2 caracteres por caractere (`\"`, `\\`, `\n`, `\t`), e
   não 10.
5. **Codex.** O refinamento entra na forma canônica do tipo só quando escrito. Programas que não o
   usam mantêm a raiz.

`ascii` sem `..n` não existe: alfabeto sem comprimento não dá teto.

## 3. O que isso não resolve

- **Texto que não é ASCII continua caro.** Português com acentos, nomes próprios, qualquer idioma
  não latino: não cabem em `Text[ascii]`. Para esses o teto continua 4 bytes por caractere. Um
  refinamento intermediário (por exemplo, "até U+07FF", 2 bytes por caractere) cobriria texto
  latino acentuado; fica registrado como extensão possível, não como parte desta proposta.
- **A premissa do teto em bytes não muda**: um token cobre ao menos um byte. Vale para
  tokenizadores de bytes; tokens especiais do provedor continuam no `overhead` do contrato.
- **Não é filtro de segurança.** ASCII não torna um texto confiável: o rótulo `Untrusted` e o
  `quote` continuam sendo o que separa dado de instrução.

## 4. O que uma implementação teria de entregar

| item | onde | critério |
| --- | --- | --- |
| sintaxe e forma canônica | `ath-syntax`, `ath-codex` | as raízes do inventário não mudam (`confere_codex.py`) |
| subtipagem e introdução | `ath-check` | testes de aceitação e recusa por regra da seção 2 |
| conferência na fronteira e `ascii(x, N)` | ARX e runtime Python | mesmo journal nos dois; valor fora do alfabeto recusado antes de qualquer efeito |
| teto em bytes | `ath-check` (`show_chars`, E6) | teste do tipo de `crates/athc/tests/e6_entrada.rs`: teto ≥ bytes do prompt com o pior valor ASCII, e folga pequena |
| medida | `bench` | quantos dos programas hoje recusados em produção passam a caber só trocando tipos |
| modelo | `lean/` | se a fronteira entrar em algum enunciado, o predicado "é ASCII" e a preservação por `++`, `join`, `lower` |

Ordem sugerida: medida primeiro (anotar à mão a tesouraria e as demos e ver o teto resultante),
depois sintaxe e verificador, depois runtimes. Se a medida mostrar ganho pequeno nos programas
reais (porque o texto relevante não é ASCII), a proposta deve ser abandonada em favor do
refinamento de 2 bytes.

## 5. Decisões que ficam com o autor do projeto

1. `\r` entra no alfabeto? (Proposta: não.)
2. `ascii(x, N)` falha ou existe também uma forma que devolve `Option`? (Proposta: só a que falha;
   a outra entra quando um programa precisar.)
3. O refinamento de 2 bytes entra junto ou depois? (Proposta: depois, conforme a medida.)

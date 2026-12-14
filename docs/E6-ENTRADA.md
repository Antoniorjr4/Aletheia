# E6: o teto estático de entrada passa a ser teto (14/12/2026)

Duas correções: o teto passa a cobrir o prompt que o runtime monta (PR #32) e, no perfil de
produção, passa a ser contado em bytes.

## O defeito

Para cada `infer`, o verificador prometia um teto de tokens de entrada calculado assim: 8 tokens
de cabeçalho, mais 4 por campo, mais o valor de cada campo (4 por `Int` ou `Bool`, 64 por valor
algébrico, `⌈n/4⌉` por `Text[..n]`). O runtime estima a entrada pelo prompt que de fato monta
(`⌈caracteres/4⌉`), e esse prompt tem mais texto do que a regra supunha:

| parte | regra antiga | o que o runtime escreve |
| --- | --- | --- |
| cabeçalho | 8 tok (32 caracteres) | `Responda apenas com um valor do tipo …`: 41 caracteres mais o nome do tipo |
| campo citado (`quote`) | 4 tok (16 caracteres) | 81 caracteres de moldura mais o nome do campo |
| campo da fotografia do host | 4 tok | 78 caracteres mais o nome |
| `Int` | 4 tok (16 caracteres) | até 20 caracteres |
| valor algébrico | 64 tok (256 caracteres) | sem relação com o tipo: um registro com textos passa disso |

Em `examples/sprint1/entrada.ath` o teto era 74 tokens e a execução estimava 87. O orçamento
provado pela E6 podia, portanto, ser menor que o gasto que o próprio runtime reserva. A execução
nunca gastou acima do orçamento, porque a reserva é conferida contra o saldo antes de cada chamada
(`R0801`); o que estava errado era a promessa estática.

## A correção

1. **A moldura tem um dono só.** `ath_syntax::prompt` escreve o cabeçalho e a seção de cada campo.
   O ARX monta o prompt com essas funções e o verificador conta os caracteres delas. O texto do
   prompt não mudou em nenhum byte (os journals e os testes diferenciais com o Python continuam
   iguais).
2. **O teto é contado em caracteres e só no fim vira tokens**: moldura exata, mais o teto de cada
   valor, dividido por 4 e arredondado para cima.
3. **O teto de cada valor sai do tipo** (`Checker::show_chars`): dígitos do intervalo do `Int` (ou
   20), 5 para `Bool`, e para registros e listas o que `show` escreve no pior caso, com o texto
   interno limitado a 48 caracteres e cada caractere contado com o maior escape possível (10).
4. **Tipo recursivo num prompt é recusado** (`B0110`), não subestimado.

## Como se confere

`crates/athc/tests/e6_entrada.rs`: executa o ARX com os piores valores que os tipos admitem e
compara, em cada inferência, a estimativa do runtime com o teto do verificador. O teto cobre a
execução e a folga é de no máximo 4 tokens (arredondamento e a reticência dos textos cortados).

## Impacto medido

- Dos 723 programas `.ath` do repositório, **nenhum muda de veredito** (comparação do `athc check`
  antes e depois, programa a programa).
- Os tetos sobem. Exemplo: `demos/01-orcamento/pesquisa.ath` vai de 4.548 para 4.684 tokens no pior
  caminho; `examples/sprint1/entrada.ath`, de 74 para 94.
- As raízes do Codex não mudam (o teto não faz parte do programa).

## O teto em bytes no perfil de produção

"4 caracteres por token" é estimativa, não teto: ideogramas e Unicode raro custam mais de um token
por caractere. O que vale para qualquer texto é que um token de um tokenizador de bytes cobre ao
menos um byte, então os bytes do prompt limitam os tokens.

- `athc check <arquivo> --profile prod` prova o orçamento com a entrada de cada `infer` contada em
  bytes: os bytes exatos da moldura mais 4 bytes (o pior UTF-8) por caractere do teto de cada valor.
  A saída marca a linha do `infer` com "(em bytes)".
- `athc run --profile prod` compila com essa mesma prova. Um programa cujo orçamento só fecha com 4
  caracteres por token não executa em produção (`B0201` ou `B0301` na compilação, antes de qualquer
  efeito). A reserva em execução pelos bytes do prompt (Sprint 1) continua, agora coberta pelo teto
  estático.
- O perfil padrão não muda: nenhum veredito, nenhum número.

Medida que levou a essa escolha (decisão de 14/12/2026): com o teto em bytes valendo sempre, 94 dos
238 programas aceitos seriam recusados (orçamento ou janela de contexto), inclusive as três
demonstrações; os tetos crescem cerca de 8 vezes (`demos/01-orcamento/pesquisa.ath`: de 4.684 para
36.450 tokens). Por isso o teto em bytes vale onde a garantia é exigida, e não em todo lugar.

`examples/sprint1/treasury.ath` é a tesouraria do RC3 com orçamento e janela dimensionados para
produção (120.000 tokens, janela de 65.536); é o programa da matriz `scripts/sprint1-smoke.sh`.
`crates/athc/tests/e6_entrada.rs` confere que o teto em bytes cobre os bytes do prompt montado com
o texto mais pesado em UTF-8 em todos os campos.

## O que continua aberto

- **O teto em bytes é folgado para texto comum** (4 bytes por caractere). Um tipo de texto restrito
  a ASCII reduziria o teto em 4 vezes para quem precisa de orçamento justo. Proposta a escrever;
  nada implementado.
- **A premissa "um token cobre ao menos um byte"** vale para tokenizadores de bytes (BPE sobre
  UTF-8). Tokens especiais que o provedor acrescenta fora do texto entram pelo `overhead` do
  contrato do modelo, que continua declarado e não medido.
- **O runtime Python** monta o mesmo prompt com cópia própria da moldura; a igualdade com o ARX é
  conferida pelos testes diferenciais, não por construção. Ele não tem perfil de produção.

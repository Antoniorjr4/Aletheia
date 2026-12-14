# E6: o teto estático de entrada passa a ser teto (14/12/2026)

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

## O que continua aberto

- **A unidade ainda é "4 caracteres por token".** O teto estático e a estimativa do runtime agora
  concordam, mas os dois continuam otimistas para texto que um tokenizador real cobra acima disso
  (ideogramas, Unicode raro). A reserva em bytes existe só em execução, sob `--profile prod`. O
  teto estático em bytes é o próximo passo e muda vereditos, porque multiplica os orçamentos.
- **O overhead do provedor** (template de chat e esquema) continua declarado no contrato do modelo,
  não medido.
- **O runtime Python** monta o mesmo prompt com cópia própria da moldura; a igualdade com o ARX é
  conferida pelos testes diferenciais, não por construção.

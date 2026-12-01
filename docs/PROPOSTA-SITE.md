# Proposta de atualização do conteúdo do site (28/11/2026)

**Estado: proposta. Nada foi publicado.** O repositório `Web_Aletheia` não foi tocado. Publicar
qualquer item exige autorização específica do Antonio. A proposta é só de texto: não muda layout,
cores, tipografia, componentes nem a ordem das seções.

Base: o conteúdo levado ao site em 24/11 (atualização da v1.0-RC1 para a v1.0-RC10 e o Ciclo 1). Cada
item abaixo diz o bloco de conteúdo, o problema e o texto proposto. Os números são os já registrados
no repositório; nenhum foi recalculado.

## 1. Frases que afirmam mais do que a evidência sustenta

| bloco | texto de 24/11 | problema | texto proposto |
| --- | --- | --- | --- |
| linha da RC10 | "o 'lethal trifecta' (dado privado + conteúdo não confiável + canal de saída) barrado por tipo (`E0440`). Lean: `no_toxic_flow`." | "barrado por tipo" sem ressalva; a prova é de um modelo, não do compilador | "confidencialidade (`Public ⊑ Internal ⊑ Secret`): o compilador recusa (`E0440`) o fluxo direto, por derivação e por ramo de um dado privado a um canal público. Cobertura parcial: há contraexemplos conhecidos por saídas abruptas. Lean: `no_toxic_flow`, sobre um modelo abstrato." |
| núcleo formal | "Núcleo formal em Lean 4, sem `sorry`: solidez de tipos, capacidades lineares, não-interferência com endosso robusto, recuperação de sagas, ciclo de vida das chaves." | correto, mas o leitor entende que vale para o compilador | acrescentar: "As provas são do núcleo λ_Ath. A correspondência entre o núcleo e o compilador que decide se um programa `.ath` é aceito não está demonstrada." |
| mensagem de abertura | "Aletheia é uma linguagem para agentes de IA em que o modelo propõe e a linguagem decide." | como slogan, passa; como garantia, não | manter a frase e acrescentar logo abaixo o bloco da seção 2 |
| comparação com Python | "cumpriu mais tarefas sob ataque que um Python endurecido com a mesma segurança" | correto para a v3 no AgentDojo; falta a ressalva já registrada | acrescentar: "(os dois lados diferem em mais de um fator; a segurança contra injeção foi igual: 0/144 nos dois)" |

## 2. Bloco novo: o que está garantido e como

Texto proposto, para entrar onde hoje está a descrição das garantias:

> **O que a Aletheia garante hoje (28/11/2026)**
>
> - **Provado em Lean 4**, sobre o núcleo formal: solidez de tipos e orçamento, efeitos só com
>   capacidade, não-interferência com endosso robusto, recuperação de sagas e ciclo de vida de chaves.
> - **Verificado em testes**: três backends (Lean compilado, Rust e Python) produzem o mesmo journal,
>   byte a byte; nenhum efeito sem capacidade; contratos conferidos na fronteira de cada efeito;
>   orçamento de pior caso; journal encadeado.
> - **Parcial**: o controle de fluxo de informação no compilador (dado não confiável escolhendo ação;
>   dado privado saindo por canal público). O compilador recusa as formas diretas e por ramo, mas uma
>   auditoria nossa achou 21 programas aceitos que violam essas regras por caminhos que o verificador
>   não modela. Um programa aceito não está, por isso, certificado quanto a essas propriedades.
> - **Não implementado**: certificados de saída neural, desclassificação auditada, backends nativos.
>
> O detalhe, com os contraexemplos, está no repositório: `docs/GARANTIAS.md`.

## 3. Resultados a acrescentar

O site registra o Ciclo 1 até 24/11. Faltam as medições posteriores, todas já no repositório.

| medição | resultado | sentido |
| --- | --- | --- |
| P3 (26/11), manutenção com pedidos cegos | 78 × 50 linhas alteradas; critério não atendido | contra |
| P3b (26/11), pedidos cegos novos | 83 × 102 linhas (0,81); critério atendido; 16 × 6 tentativas | a favor nas linhas, com custo em tentativas |
| M11 (26/11), autoria por modelo | interrompido por orçamento após 32 de 48 autorias; avaliação local: 1ª versão segura 0/16 × 11/16; utilidade e critério principal não avaliados | contra (local), incompleto |
| auditoria das garantias de fluxo (28/11) | defeitos reais corrigidos com reprodução; 25 casos abertos, dos quais 21 violações | contra a afirmação de que as garantias de fluxo estavam demonstradas |

O resultado do M10 já está no site e fica como está.

## 4. Estado do projeto

Texto de 24/11: "P4 (invariantes de política […]), medição de esforço de mudança (P3) com pedidos
cegos novos, checkpoint em 01/12 e decisão sobre o projeto em 08/12/2026."

Texto proposto:

> O Ciclo 1 de consolidação terminou em 28/11/2026. Pela régua fixada antes do ciclo, ele não
> demonstrou que a Aletheia reduz o custo de mudança preservando a vantagem verificável e a
> segurança, e a autoria por modelo saiu desfavorável. A recomendação registrada é encerrar. A decisão
> formal é de 08/12/2026.

## 5. Mensagem de fechamento

Texto de 24/11:

> "[…] reduziu ataques bem-sucedidos de 73,6% para 0% sem perder utilidade, e cumpriu mais tarefas
> sob ataque que um Python endurecido com a mesma segurança. Publicamos também onde ela ainda perde:
> quando um modelo escreve o agente sozinho, hoje o Python ainda vence — e é nisso que estamos
> trabalhando."

Texto proposto:

> "Aletheia é uma linguagem experimental para agentes de IA em que o modelo propõe e a linguagem
> decide. No benchmark oficial AgentDojo (`banking`), o agente em Aletheia teve 0 de 144 ataques
> bem-sucedidos, contra 106 de 144 do agente padrão; um Python endurecido chegou ao mesmo 0. O núcleo
> formal está provado em Lean 4. Publicamos também o que não se sustentou: quando um modelo escreve o
> agente, o resultado foi desfavorável no M10, e o M11 foi interrompido com avaliação local
> desfavorável; o custo de mudança não caiu de forma consistente; e uma
> auditoria nossa achou programas aceitos pelo compilador que violam as regras de fluxo de
> informação. O estado exato de cada garantia está no repositório."

## 6. O que a proposta não faz

- Não remove nenhum resultado favorável nem desfavorável.
- Não muda o design.
- Não antecipa a decisão de 08/12: o item 4 pode ser publicado antes ou depois dela, e o texto muda
  conforme a decisão.

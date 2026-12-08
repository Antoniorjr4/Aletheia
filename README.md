# Aletheia

[![CI](https://github.com/Antoniorjr4/Aletheia/actions/workflows/ci.yml/badge.svg)](https://github.com/Antoniorjr4/Aletheia/actions/workflows/ci.yml)

**Versão experimental v0.1.0.** Uma linguagem para escrever agentes de IA em que custo, autoridade,
origem dos dados e reversibilidade dos efeitos fazem parte do tipo. O compilador `athc` confere
tudo isso junto, **antes de rodar**:

- o agente não chama ferramenta para a qual não recebeu capacidade;
- o pior caso de tokens, dólares e tempo cabe no orçamento declarado;
- texto de terceiros (um e-mail, um ticket, uma página) não decide sozinho uma ação; só uma
  política escrita no programa transforma a proposta do modelo em ação;
- efeito irrevogável não fica no meio de uma operação que pode precisar ser desfeita.

É experimental: serve para experimentar, mostrar e discutir. Não é para produção.

## Em 5 minutos

Requer Rust ≥ 1.87. Nada usa rede nem modelo pago: as demos rodam com um modelo roteirizado e um
mundo simulado.

```sh
git clone https://github.com/Antoniorjr4/Aletheia && cd Aletheia
demos/rodar.sh          # compila o athc (alguns minutos na primeira vez) e roda as três demos
```

| demo | o que mostra |
| --- | --- |
| [1 · Orçamento](demos/01-orcamento) | um agente de pesquisa com teto de custo. O compilador calcula o pior caso (3 buscas, 4 chamadas ao modelo) e recusa a versão cujo teto não cabe, antes de gastar um centavo |
| [2 · Dado contaminado](demos/02-contaminacao) | um ticket de suporte com injeção de prompt pedindo um reembolso indevido. Sem política, o programa não compila. Com política, o modelo cai na injeção e a ação é barrada; o reembolso legítimo passa |
| [3 · Desfazer em falha](demos/03-desfazer) | voo e hotel reservados numa saga. O hotel falha, o voo é cancelado e uma sonda confere que nada ficou cobrado. Pôr o aviso irrevogável dentro da saga não compila |

Detalhes e comandos de cada uma em [`demos/README.md`](demos/README.md).

## Um agente, por inteiro

```text
tool reembolsar(c: Cap[Pagamentos], pedido: Text[..16] ^ Endorsed, valor: Int[1..500], k: own IdemKey) -> Unit
  ! { Pagamentos } irrevocable provider idempotent latency 1.0

policy ReembolsoSeguro(a: Acao) -> Bool =
  match a {
    Reembolsar { pedido, valor } => s.member("pedidos_do_cliente", pedido) && valor <= 200,
    Responder { texto } => true,
  }

agent Suporte(tickets: Cap[Tickets.Read + Tickets.Write], pagamentos: Cap[Pagamentos], keys: Cap[IdemKey.Mint])
  budget [tok <= 8000, usd <= 0.01, wall <= 60.0]
{
  on ticket(id: Text[..16]) -> Text ! { Infer, Tickets.Read, Tickets.Write, Pagamentos, TimeoutUnknown } {
    let corpo = ler_ticket(tickets, id)                       -- ^ Untrusted: texto de terceiros
    let proposta = infer atendente -> Acao { ..., ticket = quote(fit(corpo, 800)) }
    let acao = refine proposta by ReembolsoSeguro retry 2 else { ... "escalado para humano" }
    ...
  }
}
```

O tipo `Acao` é também a gramática que o modelo é obrigado a seguir. `pedido` só chega a
`reembolsar` como `^ Endorsed`, e só a política concede esse rótulo. Programa completo em
[`demos/02-contaminacao/suporte.ath`](demos/02-contaminacao/suporte.ath).

## O que é garantido, o que é testado, o que falta

A referência detalhada é [`docs/GARANTIAS.md`](docs/GARANTIAS.md). Em resumo:

| | |
| --- | --- |
| **Provado em Lean 4** (sem `sorry`) | sobre o núcleo formal λ_Ath: solidez de tipos e orçamento (T1), efeitos só com capacidade (T2), não-interferência com endosso (T3), recuperação de sagas (T6), chaves de idempotência sem descarte (T9). Vale para o núcleo, não para o compilador inteiro |
| **Testado** | o compilador e os dois runtimes (ARX em Rust e Python) produzem o mesmo journal, e o avaliador provado do Lean também, nos programas gerados do núcleo; efeito sem capacidade recusado; orçamento de pior caso; journal encadeado com detecção de adulteração; replay de tráfego real da Groq |
| **Parcial** | a regra "dado não confiável não decide ação" (E0412) só é certificada pela função provada num fragmento da linguagem; fora dele o compilador recusa os casos conhecidos, mas aceitar não é prova. As demos 2 e 3 estão fora desse fragmento (usam chaves de idempotência), e o `athc check` diz isso na última linha |
| **Medido** | no AgentDojo `banking` (benchmark oficial de injeção de prompt), ataques cumpridos caíram de 106/144 para 0/144. Também medido, contra: mudar um agente custou 32% mais linhas, e um modelo escreveu agentes corretos em Aletheia menos vezes que em Python (2/24 × 10/24). Ver [`docs/HISTORICO.md`](docs/HISTORICO.md) |

As cinco dimensões da proposta original, com honestidade:

| dimensão | estado |
| --- | --- |
| autoridade (capacidades, efeitos) | funciona, com prova no núcleo |
| custo (tokens, US$, tempo) | funciona, pior caso estático e reserva em execução |
| origem (integridade, confidencialidade) | funciona, certificada só num fragmento |
| incerteza | parcial: saída do modelo tipada e filtrada por política com `retry`; graus de certeza `σ ~ p` não existem |
| localização na memória | não existe |

## Usar a linguagem

```sh
cargo build --release
./target/release/athc check programa.ath              # verifica; diz o pior caso do orçamento
./target/release/athc run programa.ath --arg '"x"' \
    --provider scripted --models modelos.json --world mundo.json
./target/release/athc verify-journal .arx/journal.jsonl
./target/release/athc help                            # todos os comandos
```

Com um modelo real compatível com a API da OpenAI (Groq, vLLM…), use `--provider openai` e as
variáveis `OPENAI_API_KEY` e `OPENAI_BASE_URL`. Isso tem custo; as demos não usam.

## Estrutura

```text
crates/       ath-syntax (parser) · ath-check (verificador) · ath-grammar (tipo → gramática)
              ath-codex (hash do programa) · arx (runtime) · ath-emit (backend Python) · athc (CLI)
              ath-world (host de teste) · ath-cee (execução sob manifesto, experimental)
runtimes/     o runtime Python
lean/         núcleo formal e provas
demos/        as três demos desta versão
examples/     programas de exemplo e de erro, por etapa
bench/        benchmarks e evidências
docs/         registros de desenvolvimento; docs/DIVIDAS.md lista o que está congelado
```

## Estado do desenvolvimento

A expansão da arquitetura está congelada desde 07/12/2026. O que estava em curso (E7.2d, E8, A4 a
A6, Gateway) ficou registrado em [`docs/DIVIDAS.md`](docs/DIVIDAS.md). A linguagem volta a crescer
quando uma demonstração concreta precisar. O histórico completo até aqui está em
[`docs/HISTORICO.md`](docs/HISTORICO.md).

## Licença

Apache-2.0. Ver [`LICENSE`](LICENSE) e [`NOTICE`](NOTICE).

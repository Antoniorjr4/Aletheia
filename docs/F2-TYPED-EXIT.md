# F2-TYPED-EXIT: saída tipada do tratador de `TimeoutUnknown`

Proposta original: `F2-TYPED-EXIT.md` no branch `design/f2-typed-exit` do Contraprova.

## O que muda

Em F₂, o valor que o tratador devolve depois de `transfer p` podia ser só texto, inteiro ou
booleano. Agora pode ser também **um construtor fechado sem campos** do tipo algébrico que o
tratador declara devolver:

```
type Outcome = | Done | Review
…
handle timeout_unknown(p: own Pending[_]) -> Outcome {
  reconcile p fuel 2 else { transfer p; Review }
}
```

* `crates/ath-check/src/flow.rs`: `handler_f2` aceita `Review` quando o tipo de retorno do
  tratador é um nome declarado, o construtor é desse tipo, não tem campos e nenhum outro tipo
  declarado tem construtor com o mesmo nome. Qualquer outra forma fica fora de F (falha fechada).
  O valor vai ao modelo como `["l", {"ctor": "Review"}]`.
* `lean/Aletheia/Flow/Wire.lean`: o decodificador lê `{"ctor": nome}` como `V.rcd nome []`, o
  mesmo valor que `prim "ctor:nome{}"` do corpo já produzia. Um `ath-flow` antigo recusa esse
  objeto, então um certificado novo nunca é aceito por um verificador que não conhece o caso.

## O que não muda

`chk`, teoremas, axiomas e hipóteses do Lean ficam intactos: `V.rcd` já existia em `Core.lean`,
e os teoremas quantificam sobre qualquer `V` no tratador (`Ex.kcall`, `Option (Nat × V)`). F₂
continua atrás de `ATH_FLOW_F2=1`. Com F₂ desligado, nada muda.

## Evidência

* `crates/athc/tests/ciclo2_e2.rs`: o par mínimo do Contraprova (textual e tipado) é certificado;
  ficam fora construtor com campo, construtor de outro tipo, nome ambíguo entre dois tipos,
  retorno não algébrico, variável, transferência dupla e valor computado.
* `crates/athc/tests/ciclo2_e2c.rs`: dois casos novos no tripé Lean × ARX × Python (fora e dentro
  de saga), com traço e desfecho iguais nas 8 entradas e nas 3 de `St.blame`, e certificados.
* Contraprova em `6b74758`, com `ATH_FLOW_F2=1`: `Curator.on decide` passa de "não certificado
  (tratador fora da forma de F₂)" a "certificado". Os outros três handlers continuam certificados.

import Aletheia.Flow.Core
import Aletheia.Flow.Wire
import Aletheia.Flow.Why
import Aletheia.Flow.Run
import Aletheia.Flow.NoRet

/-!
# `ath-flow`: o verificador de fluxo provado, compilado

```
ath-flow check termo.json   # um veredito por unidade (JSON) na saída padrão
ath-flow run termo.json     # E4: executa `eval` com o oráculo do mundo "e4" (`Aletheia/Flow/Run.lean`)
```

O veredito de cada unidade é `Aletheia.Flow.chk P false Γ L.bot e`, **a mesma definição** sobre
a qual `flow_integrity` e `flow_confidentiality` são provados (`Aletheia/Flow/NI.lean`). Nada
aqui reimplementa a regra: o leitor (`Wire`) só monta o termo, e `chkW` (`Why`) só localiza a
recusa para a mensagem. Se `chkW` discordar de `chk`, a saída diz `"located": false` e o
veredito continua o de `chk`. `sem_ret_atomic` diz se o termo satisfaz a hipótese da supressão
(`Aletheia.Flow.atomicNoRet`, Decisão 1); não muda o veredito.

Saída: `[{"name": s, "ok": b, "int_ok": b, "sem_ret_atomic": b, "located": b, "path": [n], "code": c, "msg": m,
"arg": null|n}]`. Termo malformado: código 2.
-/

open Aletheia.Flow
open Lean (Json)

def verdict (P : Prog) (u : Wire.Unit') : Json :=
  let ok := (chk P false u.ctx L.bot u.term).isSome
  let iok := (chk P.relaxConf false u.ctx L.bot u.term).isSome
  let w := chkW P false u.ctx L.bot u.term
  let base := [("name", Json.str u.name), ("ok", Json.bool ok), ("int_ok", Json.bool iok),
    ("sem_ret_atomic", Json.bool (atomicNoRet u.term))]
  match ok, w with
  | true, .ok _ => Json.mkObj (base ++ [("located", Json.bool true)])
  | false, .error why =>
    Json.mkObj (base ++ [("located", Json.bool true),
      ("path", Json.arr (why.path.map (fun n => Json.num (Lean.JsonNumber.fromNat n))).toArray),
      ("code", Json.str why.code), ("msg", Json.str why.msg),
      ("arg", match why.arg with | some n => Json.num (Lean.JsonNumber.fromNat n) | none => Json.null)])
  | _, _ => Json.mkObj (base ++ [("located", Json.bool false)])

def main (argv : List String) : IO UInt32 := do
  match argv with
  | ["check", path] =>
    let src ← IO.FS.readFile path
    match Wire.input src with
    | .error e =>
      IO.eprintln s!"termo inválido: {e}"
      return 2
    | .ok (P, units) =>
      IO.println (Json.compress (Json.arr (units.map (verdict P)).toArray))
      return 0
  | ["run", path] =>
    let src ← IO.FS.readFile path
    match Run.run src with
    | .error e =>
      IO.eprintln s!"termo inválido: {e}"
      return 2
    | .ok j =>
      IO.println (Json.compress j)
      return 0
  | _ =>
    IO.eprintln "uso: ath-flow check termo.json | ath-flow run termo.json"
    return 2

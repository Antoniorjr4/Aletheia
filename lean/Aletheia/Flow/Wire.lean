import Lean.Data.Json
import Aletheia.Flow.Core

/-!
# Ciclo 2, E3: o leitor do termo de F que o `athc` entrega ao `ath-flow`

Este é o "leitor de JSON" da seção 5 de `docs/CICLO-2.md`: código Lean executável, **fora da
prova**. Ele só converte o texto num valor de `Prog`, `Ctx` e `Ex`; não decide nada. A decisão é
de `Aletheia.Flow.chk`, a mesma definição dos teoremas `flow_integrity` e `flow_confidentiality`.

Formato (gerado por `ath_check::flow`):

```
{ "tools": [ {"name": t, "ps": [{"ri": null|n, "rc": n}], "irrev": b, "req": b,
              "comp": null|t, "reti": null|n, "retc": null|n} ],
  "units": [ {"name": s, "ctx": [[x, [a, b]]], "term": Ex} ] }
```

Termos, em arranjos com a tag na frente:

```
["atom", A] ["let", x, E, E] ["prim", op, [A]] ["call", t, [A]] ["ite", A, E, E] ["ret", A]
["infer", m, [A]] ["sample", A] ["refine", x, xd, A, pol, n, E, E]
["atomic", E, E, hf, fx, E, hc, cx, E] ["await", s, E] ["for", x, A, E]
["quant", "all"|"any"|"sum", x, A, E]
["kcall", t, [A], pv, null|[n, V]]   (E2: chamada com chave; `pv` 0 idempotent, 1 queryable,
                                      2 opaque; o tratador `reconcile p fuel n else { transfer p; V }`)
```

com `A = ["v", x] | ["l", V]` e `V = null (unit) | inteiro | booleano | texto | [V] | {"ctor": nome}`
(F2-TYPED-EXIT: o construtor sem campos, `V.rcd nome []`).
-/

namespace Aletheia.Flow.Wire

open Lean (Json)

abbrev P := Except String

def str (j : Json) : P String := j.getStr?
def nat (j : Json) : P Nat := j.getNat?
def bool (j : Json) : P Bool := j.getBool?
def arr (j : Json) : P (List Json) := (·.toList) <$> j.getArr?
def field (j : Json) (k : String) : P Json := j.getObjVal? k

def optNat (j : Json) : P (Option Nat) :=
  match j with
  | .null => pure none
  | _ => some <$> nat j

def optStr (j : Json) : P (Option String) :=
  match j with
  | .null => pure none
  | _ => some <$> str j

partial def val (j : Json) : P V :=
  match j with
  | .null => pure .unit
  | .bool b => pure (.bool b)
  | .str s => pure (.str s)
  | .num _ => .int <$> j.getInt?
  | .arr xs => do
    let vs ← xs.toList.mapM val
    pure (.list vs)
  -- F2-TYPED-EXIT: `{"ctor": nome}` é o construtor sem campos, o mesmo valor que
  -- `prim "ctor:nome{}"` produz. Qualquer outro objeto é recusado.
  | .obj kvs =>
    match kvs.fold (fun n _ _ => n + 1) 0, j.getObjValAs? String "ctor" with
    | 1, .ok c => pure (.rcd c [])
    | _, _ => throw s!"valor literal inválido: {j.compress}"

def atom (j : Json) : P At := do
  match ← arr j with
  | [t, x] =>
    match ← str t with
    | "v" => .var <$> str x
    | "l" => .lit <$> val x
    | k => throw s!"átomo de tag desconhecida `{k}`"
  | _ => throw s!"átomo malformado: {j.compress}"

def atoms (j : Json) : P (List At) := do (← arr j).mapM atom

def quantOp : String → P QOp
  | "all" => pure .all
  | "any" => pure .any
  | "sum" => pure .sum
  | k => throw s!"quantificador desconhecido `{k}`"

partial def ex (j : Json) : P Ex := do
  match ← arr j with
  | [] => throw "termo vazio"
  | t :: rest =>
    match ← str t, rest with
    | "atom", [a] => .atom <$> atom a
    | "let", [x, e, b] => return .let_ (← str x) (← ex e) (← ex b)
    | "prim", [op, as] => return .prim (← str op) (← atoms as)
    | "call", [f, as] => return .call (← str f) (← atoms as)
    | "ite", [c, a, b] => return .ite (← atom c) (← ex a) (← ex b)
    | "ret", [a] => .ret <$> atom a
    | "infer", [m, as] => return .infer (← str m) (← atoms as)
    | "sample", [d] => .sample <$> atom d
    | "refine", [x, xd, d, pol, n, els, body] =>
      return .refine (← str x) (← str xd) (← atom d) (← str pol) (← nat n) (← ex els) (← ex body)
    | "atomic", [rc, body, hf, fx, fb, hc, cx, cb] =>
      return .atomic (← ex rc) (← ex body) (← bool hf) (← str fx) (← ex fb) (← bool hc) (← str cx) (← ex cb)
    | "await", [s, c] => .await <$> str s <*> ex c
    | "for", [x, xs, b] => return .for_ (← str x) (← atom xs) (← ex b)
    | "quant", [q, x, xs, b] => return .quant (← quantOp (← str q)) (← str x) (← atom xs) (← ex b)
    | "kcall", [f, as, pv, h] =>
      let hh ← match h with
        | .null => pure none
        | _ => do
          match ← arr h with
          | [n, w] => pure (some (← nat n, ← val w))
          | _ => throw s!"tratador malformado: {h.compress}"
      return .kcall (← str f) (← atoms as) (← nat pv) hh
    | k, _ => throw s!"termo de tag `{k}` com {rest.length} campo(s): {j.compress}"

def prm (j : Json) : P Prm := do
  return ⟨← optNat (← field j "ri"), ← nat (← field j "rc")⟩

def tool (j : Json) : P (String × Tool) := do
  let name ← str (← field j "name")
  let ps ← (← arr (← field j "ps")).mapM prm
  return (name, ⟨ps, ← bool (← field j "irrev"), ← bool (← field j "req"),
    ← optStr (← field j "comp"), ← optNat (← field j "reti"), ← optNat (← field j "retc")⟩)

def lab (j : Json) : P L := do
  match ← arr j with
  | [a, b] => return ⟨← nat a, ← nat b⟩
  | _ => throw s!"rótulo malformado: {j.compress}"

def ctxEntry (j : Json) : P (String × L) := do
  match ← arr j with
  | [x, l] => return (← str x, ← lab l)
  | _ => throw s!"entrada de contexto malformada: {j.compress}"

/-- Uma unidade de verificação: um handler, com o contexto das entradas e o termo. -/
structure Unit' where
  name : String
  ctx : Ctx
  term : Ex

def unit (j : Json) : P Unit' := do
  return ⟨← str (← field j "name"), ← (← arr (← field j "ctx")).mapM ctxEntry, ← ex (← field j "term")⟩

def input (src : String) : P (Prog × List Unit') := do
  let j ← Json.parse src
  let tools ← (← arr (← field j "tools")).mapM tool
  let units ← (← arr (← field j "units")).mapM unit
  return (⟨tools⟩, units)

end Aletheia.Flow.Wire

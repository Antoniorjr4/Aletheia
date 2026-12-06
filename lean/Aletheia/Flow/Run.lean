import Lean.Data.Json
import Aletheia.Flow.Core
import Aletheia.Flow.Wire

/-!
# Ciclo 2, E4: a semântica de F executável, para o teste diferencial

`ath-flow run` executa `Aletheia.Flow.eval`, **a mesma definição dos teoremas**, sobre o termo que
o `athc` produziu, com um oráculo concreto. O oráculo não é a semântica sob teste: é o parâmetro
`Orc` do teorema, escolhido igual ao mundo e ao modelo que o teste usa no ARX e no Python
(`crates/athc/tests/ciclo2_e4.rs`, `bench/fluxo/e4/mundo.py`):

* primitivas com a semântica do ARX (`i64` com volta, comparação estrutural, `++`, campos,
  construtores, teste de variante);
* ferramentas do mundo "e4", funções dos argumentos: `echo` falha se o argumento contém `zz`,
  senão devolve os 12 primeiros caracteres;
  `get` falha se o argumento contém `boom`, senão devolve `g` e os 12 primeiros; `hold2` devolve
  `h` e os 12 primeiros; `mk` falha se
  contém `zz`, senão devolve `Pay` (comprimento par) ou `Skip`; o contrato de `chk` recusa `boom`;
  `okp` devolve verdadeiro; as demais, `()`;
* o modelo, função do sítio (o nome do campo do `infer`), do valor do campo e de um sal:
  `djb2(sal ++ ":" ++ campo ++ ":" ++ valor) mod 8` escolhe falha do provedor (0), saída fora do
  tipo (1) ou um texto;
* a política `P(t) = t != "no"`, sem `keeping`;
* a latência (`lat`): `get` e `hold` com `sl` no argumento passam do contrato e o runtime recusa a
  resposta depois de aplicada (`Orc.ack`); a condição de cada `await` é avaliada tantas vezes quanto
  no ARX e no Python, dado o prazo do sítio e a latência das chamadas dela (`Orc.polls`).

Saída: o traço inteiro (toda chamada tentada, inclusive as que falham e as compensações, e cada
decisão de endosso) e o desfecho.
-/

namespace Aletheia.Flow.Run

open Lean (Json)

partial def veq : V → V → Bool
  | .unit, .unit => true
  | .int a, .int b => a == b
  | .bool a, .bool b => a == b
  | .str a, .str b => a == b
  | .list a, .list b => a.length == b.length && (a.zip b).all fun (x, y) => veq x y
  | .rcd t f, .rcd u g =>
    t == u && f.length == g.length && (f.zip g).all fun ((k, x), (l, y)) => k == l && veq x y
  | .draft m a, .draft n b => m == n && veq (.list a) (.list b)
  | _, _ => false

def contains (s p : String) : Bool := p.isEmpty || (s.splitOn p).length > 1

def djb2 (s : String) : Nat := s.toUTF8.foldl (fun h b => (h * 33 + b.toNat) % 4294967296) 5381

def str? : V → Option String
  | .str s => some s
  | _ => none

def field? (f : String) : V → Option V
  | .rcd _ fs => fs.lookup f
  | _ => none

/-- **E7.1.** As políticas dos casos de aridade chamadas diretamente (`prim "policy:N"`), escritas
aqui de forma independente dos corpos `.ath` e dos runtimes (o termo de F não carrega o corpo da
política, só o nome e os argumentos):
* `Qk(a₁, …, aₖ)` vale se a junção `a₁/a₂/…/aₖ` contém `a/o`: depende de cada argumento e da ordem;
* `Wk(a₁, …, aₖ) = Qk(a₂, …, aₖ, a₁)`: política que chama outra, com os argumentos girados;
* `Ek(a₁, …, aₖ) = a₁ == "no" || Qk(a₁, …, aₖ)`: avaliação condicional;
* `U4(a, b, c, d) = Q2(a, d)`: parâmetros não usados;
* `P(t) = t != "no"`, a política do `refine` do mundo "e4", agora também chamada diretamente.
Aridade diferente da do nome: sem valor (falha). Igual em `crates/athc/tests/ciclo2_e4.rs`. -/
def polQ (k : Nat) (xs : List V) : Option V :=
  if xs.length == k then (xs.mapM str?).map fun ss => .bool (contains ("/".intercalate ss) "a/o") else none

def pol (name : String) (vs : List V) : Option V :=
  match name.toList with
  | ['P'] => match vs with
    | [v] => some (.bool (!veq v (.str "no")))
    | _ => none
  | ['U', '4'] => match vs with
    | [a, _, _, d] => polQ 2 [a, d]
    | _ => none
  | 'Q' :: ds => (String.mk ds).toNat?.bind fun k => polQ k vs
  | 'W' :: ds => (String.mk ds).toNat?.bind fun k => match vs with
    | v :: rest => if vs.length == k then polQ k (rest ++ [v]) else none
    | [] => none
  | 'E' :: ds => (String.mk ds).toNat?.bind fun k =>
    if vs.length != k then none
    else match vs with
      | .str "no" :: _ => some (.bool true)
      | _ => polQ k vs
  | _ => none

/-- **E7.1.** Os contratos `requires` das ferramentas `chqK` e `chwK`: `QK` e `WK` sobre os
argumentos, sem a capacidade. -/
def reqPol (t : String) (vs : List V) : Bool :=
  let args := vs.filter fun v => match v with | .str "%cap" => false | .str "%key" => false | _ => true
  let holds : Option V → Bool := fun r => match r with | some (.bool true) => true | _ => false
  if t.startsWith "chq" then holds (pol ("Q" ++ t.drop 3) args)
  else if t.startsWith "chw" then holds (pol ("W" ++ t.drop 3) args)
  else true

partial def prim0 (op : String) (vs : List V) : Option V :=
  match op, vs with
  | "==", [a, b] => some (.bool (veq a b))
  | "!=", [a, b] => some (.bool (!veq a b))
  | "<", [.int a, .int b] => some (.bool (decide (a < b)))
  | "<=", [.int a, .int b] => some (.bool (decide (a ≤ b)))
  | ">", [.int a, .int b] => some (.bool (decide (a > b)))
  | ">=", [.int a, .int b] => some (.bool (decide (a ≥ b)))
  | "+", [.int a, .int b] => some (.int (wrap64 (a + b)))
  | "-", [.int a, .int b] => some (.int (wrap64 (a - b)))
  | "*", [.int a, .int b] => some (.int (wrap64 (a * b)))
  | "/", [.int _, .int 0] => none
  | "/", [.int a, .int b] => some (.int (wrap64 (a.tdiv b)))
  | "++", [.str a, .str b] => some (.str (a ++ b))
  | "!", [.bool b] => some (.bool (!b))
  | "neg", [.int a] => some (.int (wrap64 (-a)))
  | "len", [.str s] => some (.int s.length)
  | "len", [.list xs] => some (.int xs.length)
  | "text", [.int n] => some (.str (toString n))
  | "contains", [.str s, .str p] => some (.bool (contains s p))
  | "lower", [.str s] => some (.str (s.map fun c => if c.isUpper then c.toLower else c))
  | "fit", [.str s, .int n] => some (.str (s.take (n.toNat * 4)))
  | "join", [.list xs, .str sep] => (xs.mapM str?).map fun ts => .str (sep.intercalate ts)
  | "ascii_letters", [.str s] => some (.int (s.toList.filter Char.isAlpha).length)
  | "ascii_digits", [.str s] => some (.int (s.toList.filter Char.isDigit).length)
  | "list", xs => some (.list xs)
  | "nomatch", _ => none
  | op, [v] =>
    if op.startsWith "is:" then
      match v with
      | .rcd t _ => some (.bool (t == op.drop 3))
      | _ => none
    else if op.startsWith "." then
      let f := op.drop 1
      match v with
      | .list xs => (xs.mapM (field? f)).map .list
      | v => field? f v
    else ctor op [v]
  | op, xs => ctor op xs
where
  /-- `ctor:Nome{f1,f2}` -/
  ctor (op : String) (xs : List V) : Option V :=
    if op.startsWith "ctor:" then
      let body := op.drop 5
      match body.splitOn "{" with
      | [name, rest] =>
        let names := ((rest.dropRight 1).splitOn ",").filter (· ≠ "")
        if names.length == xs.length then some (.rcd name (names.zip xs)) else none
      | _ => none
    else none

/-- As primitivas do mundo "e4"; as chamadas diretas de política vão a `pol` (E7.1). -/
def prim (op : String) (vs : List V) : Option V :=
  if op.startsWith "policy:" then pol (op.drop 7) vs else prim0 op vs

/-- O primeiro argumento que não é a capacidade nem a chave. -/
def arg1 (vs : List V) : String :=
  match vs.filterMap str? |>.filter (fun s => s ≠ "%cap" && s ≠ "%key") with
  | x :: _ => x
  | [] => ""

def tool (t : String) (vs : List V) : Option V :=
  let x := arg1 vs
  let short := x.take 12
  match t with
  | "echo" => if contains x "zz" then none else some (.str short)
  | "get" => if contains x "boom" then none else some (.str ("g" ++ short))
  | "mk" =>
    if contains x "zz" then none
    else if x.length % 2 == 0 then some (.rcd "Pay" [("to", .str short), ("memo", .str "m")])
    else some (.rcd "Skip" [("why", .str short)])
  | "okp" => some (.bool true)
  | "okq" => some (.bool false)
  | "hold2" => some (.str ("h" ++ short))
  -- E2c: as ferramentas com chave do mundo "e2"; o compensador `krefund` falha com `rf`
  | "kpay" | "kq" | "ko" => if contains x "zz" then none else some (.str ("p" ++ short))
  | "krefund" => if contains x "rf" then none else some .unit
  | _ => some .unit

/-- **E2c.** O mundo "e2": a chamada com chave termina em `TimeoutUnknown` se o primeiro argumento
contém `to`. A `k`-ésima tentativa da reconciliação: "não aplicada" com `tna`; desconhecida sempre
com `tex`, e na primeira tentativa com `t2`; senão aplicada, com `r` e os 12 primeiros caracteres
(`()` nas ferramentas que devolvem `Unit`). Igual em `crates/athc/tests/ciclo2_e2c.rs` e
`bench/fluxo/e2/mundo.py`. -/
def unk (t : String) (vs : List V) : Bool :=
  (t == "kpay" || t == "kq" || t == "ko" || t == "kwipe" || t == "kpub") && contains (arg1 vs) "to"

def st (t : String) (vs : List V) (k : Nat) : St :=
  let x := arg1 vs
  if contains x "tna" then .notapp (.str "falha")
  else if contains x "tex" then .unknown
  else if contains x "t2" && k == 1 then .unknown
  else if t == "kwipe" || t == "kpub" then .done .unit
  -- o provedor diz "aplicada" com um valor fora do tipo: culpa do provedor (R0640). Só nas
  -- ferramentas que devolvem valor: `Unit` não carrega valor a conferir
  else if contains x "tbl" then .blame (.str "falha")
  else .done (.str ("r" ++ x.take 12))

/-- O sítio de um rascunho: o nome do campo em `modelo|tipo|campos@posição`. -/
def site (m : String) : String :=
  match m.splitOn "|" with
  | [_, _, rest] => (rest.splitOn "@").headD ""
  | _ => ""

def answers : List String := ["ok", "no", "a", "zz", "bb", "no"]

/-- O modelo depende dos nomes e valores (texto) de todos os campos do rascunho: uma tradução que
perdesse, trocasse ou reordenasse um campo mudaria a resposta (revisões da E4, M3 e M-a). -/
def model (salt : String) (m : String) (vs : List V) (_k : Nat) : Option (Option V) :=
  let names := (site m).splitOn ","
  let vals := vs.map fun v => match v with | .str s => s | _ => ""
  let key := ";".intercalate ((names.zip vals).map fun (n, v) => n ++ "=" ++ v)
  let h := djb2 (salt ++ ":" ++ key)
  match h % 8 with
  | 0 => none
  | 1 => some none
  | r => some (some (.str (answers.getD (r % 6) "ok")))

/-- Latência em µs: `get`, `hold` e `hold2` com `sl` no argumento passam do contrato (1 s); `okp` e
`pay2` levam 1 s; `frac`, 0,01 s; as demais, nada. Igual em `crates/athc/tests/ciclo2_e4.rs` e
`bench/fluxo/e4/mundo.py`. -/
def lat (t : String) (vs : List V) : Nat :=
  if (t == "get" || t == "hold" || t == "hold2") && contains (arg1 vs) "sl" then 2000000
  else if t == "okp" || t == "pay2" then 1000000
  else if t == "frac" then 10000
  -- latências fora de µs inteiros, arredondadas como nos runtimes: 0,0123455 s e 1,5 µs
  else if t == "odd" then 12346
  else if t == "okq" then 2 else 0

/-- O contrato de latência de todas as ferramentas do mundo "e4" (`latency 1.0`). -/
def declared : Nat := 1000000

/-- Quantas vezes o ARX e o Python avaliam a condição de um `await` com prazo `w` (µs) cuja
avaliação leva `l` (µs), até o prazo, se ela nunca vale: avaliam, e se o tempo desde a entrada
ainda não chegou ao prazo, esperam `min(prazo − decorrido, 5 s)` e repetem. Os runtimes contam o
prazo em µs inteiros desde a entrada (revisão da E4, A1). -/
def evals (w l : Nat) : Nat := go (w + 2) 0 0
where
  go : Nat → Nat → Nat → Nat
  | 0, _, n => n
  | fuel + 1, clock, n =>
    let c := clock + l
    if c ≥ w then n + 1 else go fuel (c + min (w - c) 5000000) (n + 1)

/-- A latência de uma avaliação de uma condição sem ramos: a soma das chamadas (a tradução só
admite essas; as chamadas da condição no gerador não dependem dos argumentos). -/
partial def condLat : Ex → Nat
  | .call t _ => lat t []
  | .let_ _ e b => condLat e + condLat b
  | _ => 0

/-- Os sítios de `await` do termo, com a condição. -/
partial def awaits : Ex → List (String × Ex)
  | .await s c => (s, c) :: awaits c
  | .let_ _ e b => awaits e ++ awaits b
  | .ite _ t f => awaits t ++ awaits f
  | .refine _ _ _ _ _ els body => awaits els ++ awaits body
  | .atomic rc body _ _ fb _ _ cb => awaits rc ++ awaits body ++ awaits fb ++ awaits cb
  | .for_ _ _ b => awaits b
  | .quant _ _ _ b => awaits b
  | _ => []

/-- O prazo em µs do sítio `µs@posição`. -/
def within (s : String) : Nat := ((s.splitOn "@").headD "0").toNat!

def orc (salt : String) (sites : List (String × Ex)) : Orc where
  prim := prim
  req := fun t vs => (t != "chk" || arg1 vs != "boom") && reqPol t vs
  tool := tool
  ack := fun t vs => lat t vs ≤ declared
  msg := fun _ _ => .str "falha"
  model := model salt
  verdict := fun pol v =>
    if pol.startsWith "P@" then (if veq v (.str "no") then none else some (v, .list [])) else none
  polls := fun s => match sites.lookup s with
    | some c => evals (within s) (condLat c) - 1
    | none => 0
  -- E2c: o mundo "e2" (chamadas com chave), que estende o "e4"
  unk := unk
  st := st

partial def vjson : V → Json
  | .unit => Json.null
  | .int n => Json.num (Lean.JsonNumber.fromInt n)
  | .bool b => Json.bool b
  | .str s => Json.str s
  | .list xs => Json.arr (xs.map vjson).toArray
  | .rcd t fs => Json.mkObj [("tag", Json.str t), ("fields", Json.mkObj (fs.map fun (k, v) => (k, vjson v)))]
  | .draft m _ => Json.mkObj [("draft", Json.str m)]

def nocap (vs : List V) : List V :=
  vs.filter fun v => match v with | .str "%cap" => false | .str "%key" => false | _ => true

def evJson : Ev → Json
  | .call t args => Json.mkObj [("call", Json.str t), ("args", Json.arr ((nocap args).map vjson).toArray)]
  | .endorse (.acc v) => Json.mkObj [("dec", Json.str "acc"), ("value", vjson v)]
  | .endorse .exh => Json.mkObj [("dec", Json.str "exh")]
  | .endorse .err => Json.mkObj [("dec", Json.str "err")]
  | .query t args => Json.mkObj [("query", Json.str t), ("args", Json.arr ((nocap args).map vjson).toArray)]
  | .xfer t args => Json.mkObj [("transfer", Json.str t), ("args", Json.arr ((nocap args).map vjson).toArray)]

def rJson : R → Json
  | .norm v => Json.mkObj [("r", Json.str "ok"), ("v", vjson v)]
  | .ret v => Json.mkObj [("r", Json.str "ok"), ("v", vjson v)]
  | .fail _ => Json.mkObj [("r", Json.str "fail")]
  | .oof => Json.mkObj [("r", Json.str "oof")]
  | .abort v => Json.mkObj [("r", Json.str "abort"), ("v", vjson v)]

def envEntry (j : Json) : Wire.P (String × V) := do
  match ← Wire.arr j with
  | [x, v] => return (← Wire.str x, ← Wire.val v)
  | _ => throw s!"entrada de ambiente malformada: {j.compress}"

/-- `{"tools", "units": [um só], "env": [[x, V]], "salt": s}` -/
def run (src : String) : Except String Json := do
  let (P, units) ← Wire.input src
  let j ← Json.parse src
  let env ← (← Wire.arr (← Wire.field j "env")).mapM envEntry
  let salt ← Wire.str (← Wire.field j "salt")
  let u ← match units with
    | [u] => pure u
    | _ => throw "esperada uma unidade"
  let out := eval (orc salt (awaits u.term)) P 100000 env u.term
  return Json.mkObj [("trace", Json.arr (out.tr.map evJson).toArray), ("result", rJson out.r)]

end Aletheia.Flow.Run

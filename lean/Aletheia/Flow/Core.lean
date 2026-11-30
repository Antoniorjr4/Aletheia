/-!
# Ciclo 2: o fragmento F da superfície, a semântica e o verificador de fluxo

Este módulo é o objeto do teorema de não-interferência do Ciclo 2 (`docs/CICLO-2.md`). Três
definições:

* `Ex`: o fragmento F da superfície, em forma normal administrativa (todo operando composto é uma
  variável), que é a forma em que o `athc` entrega o programa;
* `eval`: a semântica operacional de F. Espelha o ARX: ordem de avaliação, `return`, erro,
  `atomic` com compensações em ordem reversa e sonda, `refine` com tentativas, `await`;
* `chk`: o verificador de fluxo. **O `athc` decide E0412, D15 e E0440 executando esta função**,
  compilada no binário `ath-flow`.

Rótulos: `L = (a, b)`, com `a` a contaminação de integridade (0 Trusted, 1 Endorsed, 2 Untrusted)
e `b` a confidencialidade (0 Public, 1 Internal, 2 Secret). A junção é o máximo nas duas
coordenadas: o resultado é tão contaminado quanto o mais contaminado.
-/

namespace Aletheia.Flow

/-! ## Rótulos -/

structure L where
  a : Nat
  b : Nat
  deriving Repr, DecidableEq, Inhabited

namespace L
def bot : L := ⟨0, 0⟩
def join (x y : L) : L := ⟨max x.a y.a, max x.b y.b⟩
def le (x y : L) : Prop := x.a ≤ y.a ∧ x.b ≤ y.b
instance : DecidableRel le := fun _ _ => inferInstanceAs (Decidable (_ ∧ _))
def leb (x y : L) : Bool := x.a ≤ y.a && x.b ≤ y.b
def joins : List L → L
  | [] => bot
  | x :: xs => join x (joins xs)
end L

infixl:65 " ⋓ " => L.join

/-! ## Valores, átomos e expressões -/

inductive V where
  | unit
  | int (n : Int)
  | bool (b : Bool)
  | str (s : String)
  | list (xs : List V)
  | rcd (tag : String) (fs : List (String × V))
  | draft (m : String) (vs : List V)
  deriving Inhabited

abbrev Env := List (String × V)

inductive At where
  | var (x : String)
  | lit (v : V)
  deriving Inhabited

inductive QOp where
  | all | any | sum
  deriving Repr, DecidableEq, Inhabited

/-- O fragmento F, em forma normal administrativa. -/
inductive Ex where
  /-- o valor de um átomo -/
  | atom (a : At)
  /-- `let x = e; b` (blocos são `let` encadeados; `e; b` é `let _ = e; b`) -/
  | let_ (x : String) (e b : Ex)
  /-- primitiva pura: aritmética, comparação, `++`, `len`, `join`, `fit`, `text`, `quote`,
  construtor, campo, lista literal, teste de variante, leitura da fotografia `s.…`. Pode falhar
  (divisão por zero, campo ausente, nenhum braço). -/
  | prim (op : String) (as : List At)
  /-- chamada de ferramenta, com os argumentos já avaliados da esquerda para a direita -/
  | call (t : String) (as : List At)
  | ite (c : At) (t f : Ex)
  | ret (a : At)
  /-- `infer m { campos }`: um rascunho, sem amostrar -/
  | infer (m : String) (as : List At)
  /-- `sample d`: uma amostra do modelo, sem política -/
  | sample (d : At)
  /-- `let x = refine d by pol retry n [keeping … as xd] else { els }; body` -/
  | refine (x xd : String) (d : At) (pol : String) (n : Nat) (els body : Ex)
  /-- `atomic recover rec { body } [on failure(fx) { fb }] [on compensation_failed(cx) { cb }]` -/
  | atomic (rec body : Ex) (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex)
  /-- `await c within t`, com o sítio `s` (o prazo e a posição): o número de sondagens é do sítio
  (E4) -/
  | await (s : String) (c : Ex)
  | for_ (x : String) (xs : At) (b : Ex)
  | quant (q : QOp) (x : String) (xs : At) (b : Ex)
  /-- **F₂ (E2).** Chamada com chave de idempotência `t(as)`, com a classe do provedor `pv`
  (0 `idempotent`, 1 `queryable`, 2 `opaque`) e o tratador de `TimeoutUnknown` do agente, se
  houver, na única forma que F₂ aceita: `reconcile p fuel n else { transfer p; w }`, guardado como
  `(n, w)`. A chave é um argumento como outro qualquer: a tradução põe no lugar dela um literal,
  porque em F₂ nada depende do valor da chave (hipótese da seção 4 de `docs/CICLO-2.md`). -/
  | kcall (t : String) (as : List At) (pv : Nat) (h : Option (Nat × V))
  deriving Inhabited

/-! ## Declarações -/

/-- Parâmetro de ferramenta: `ri` é a contaminação máxima aceita, se declarada (`^ Endorsed` = 1,
`^ Trusted` = 0); `rc` é o nível de confidencialidade do canal (2 se não declarado). -/
structure Prm where
  ri : Option Nat
  rc : Nat
  deriving Repr, Inhabited

structure Tool where
  ps : List Prm
  irrev : Bool
  /-- a ferramenta tem contrato `requires`, conferido antes da chamada -/
  req : Bool
  /-- o compensador, se a ferramenta é `compensable` -/
  comp : Option String
  /-- rótulo de retorno declarado, por dimensão -/
  reti : Option Nat
  retc : Option Nat
  deriving Repr, Inhabited

structure Prog where
  tools : List (String × Tool)
  deriving Repr, Inhabited

def Prog.tool (P : Prog) (t : String) : Option Tool := P.tools.lookup t

/-! ## Oráculos

Tudo o que vem de fora é um parâmetro, o mesmo nas duas execuções comparadas. -/

/-- **E2.** O desfecho de uma tentativa de reconciliação. -/
inductive St where
  /-- aplicada, e o valor passou pelo monitor de tipo da fronteira: a chamada original devolve
  este valor -/
  | done (v : V)
  /-- aplicada, com o valor fora do tipo (R0640): a chamada falha e a operação fica registrada -/
  | blame (m : V)
  /-- o provedor confirma que não aplicou (R0611): a chamada falha e a operação sai do quadro -/
  | notapp (m : V)
  | unknown
  deriving Inhabited

structure Orc where
  /-- primitivas puras e a fotografia `s`: `none` é falha -/
  prim : String → List V → Option V
  /-- contrato `requires` da ferramenta -/
  req : String → List V → Bool
  /-- a ferramenta (e o compensador): `none` é falha. Função dos argumentos (hipótese do mundo). -/
  tool : String → List V → Option V
  /-- o runtime aceita a resposta da ferramenta que foi aplicada: o monitor de tipo da fronteira
  (R0640) e o contrato de latência (R0701). Recusada, a chamada falha **depois** de aplicada, e a
  operação compensável fica registrada (E4). Função dos argumentos: a resposta é (hipótese do
  mundo), e a latência é função da ferramenta (hipótese de tempo). -/
  ack : String → List V → Bool
  /-- mensagem de falha de uma operação -/
  msg : String → List V → V
  /-- o modelo: amostra `k` do rascunho; `none` é falha do provedor, `some none` é saída fora do tipo -/
  model : String → List V → Nat → Option (Option V)
  /-- `keeping`, a política e as obrigações levantadas: aceita com (valor mantido, recusados) -/
  verdict : String → V → Option (V × V)
  /-- **E2.** A chamada com chave terminou em `TimeoutUnknown`: a operação pode ter sido aplicada.
  Função dos argumentos (a hipótese estrita da falha de transporte). -/
  unk : String → List V → Bool
  /-- **E2.** A `k`-ésima tentativa da reconciliação de uma operação em aberto: o reenvio com a
  mesma chave (`idempotent`) ou a consulta do estado (`queryable`). Função da ferramenta, dos
  argumentos e da tentativa, como o provedor sem estado (`Orc.model`). -/
  st : String → List V → Nat → St
  /-- sondagens além da primeira no `await` do sítio: no ARX e no Python, a condição é avaliada
  uma vez e de novo a cada 5 s até o prazo; com a latência função da ferramenta (hipótese de tempo)
  e a condição sem ramos (a tradução exclui as outras), o número é constante no sítio (E4) -/
  polls : String → Nat

/-! ## Semântica -/

inductive R where
  | norm (v : V)
  | ret (v : V)
  | fail (m : V)
  | oof
  /-- **E2.** O tratador de `TimeoutUnknown` encerrou o evento com este valor, depois de
  transferir a obrigação. Atravessa a sequência como `return`, e um `atomic` que ele atravessa
  compensa, como numa falha (`Unwind::Abort` no ARX). -/
  | abort (v : V)
  deriving Inhabited

/-- O desfecho de um `refine`: aceito com um valor, esgotado (vai ao `else`) ou falha do provedor. -/
inductive Dec where
  | acc (v : V)
  | exh
  | err
  deriving Inhabited

/-- Evento: uma chamada (inclusive compensação) ou a decisão de um `refine`. -/
inductive Ev where
  | call (t : String) (args : List V)
  | endorse (d : Dec)
  /-- **E2.** A consulta do estado de uma operação em aberto, pela chave -/
  | query (t : String) (args : List V)
  /-- **E2.** A obrigação sai do processo para o reconciliador durável -/
  | xfer (t : String) (args : List V)
  deriving Inhabited

structure Out where
  r : R
  tr : List Ev
  /-- operações compensáveis executadas, para o `atomic` mais interno -/
  ops : List (String × List V)
  deriving Inhabited

def At.ev (ρ : Env) : At → Option V
  | .var x => ρ.lookup x
  | .lit v => some v

def evAll (ρ : Env) : List At → Option (List V)
  | [] => some []
  | a :: as => do let v ← a.ev ρ; let vs ← evAll ρ as; pure (v :: vs)

def Out.seq (o : Out) (k : V → Out) : Out :=
  match o.r with
  | .norm v => let o2 := k v; ⟨o2.r, o.tr ++ o2.tr, o.ops ++ o2.ops⟩
  | r => ⟨r, o.tr, o.ops⟩

def failOut (m : V) : Out := ⟨.fail m, [], []⟩

/-- `for`: cada iteração com o corpo; uma saída abrupta interrompe. -/
def forL (ev : Env → Ex → Out) (ρ : Env) (x : String) (b : Ex) : List V → Out
  | [] => ⟨.norm .unit, [], []⟩
  | v :: vs => (ev ((x, v) :: ρ) b).seq fun _ => forL ev ρ x b vs

/-- Inteiro de 64 bits com volta, a aritmética do ARX e do Python (E4). -/
def wrap64 (x : Int) : Int :=
  (x + 9223372036854775808) % 18446744073709551616 - 9223372036854775808

/-- `all`/`any`: para no primeiro valor que decide; `sum`: soma em `i64` com volta. -/
def quantL (ev : Env → Ex → Out) (ρ : Env) (q : QOp) (x : String) (b : Ex) : List V → Int → Out
  | [], acc => ⟨.norm (match q with | .all => .bool true | .any => .bool false | .sum => .int acc), [], []⟩
  | v :: vs, acc => (ev ((x, v) :: ρ) b).seq fun r =>
      match q, r with
      | .all, .bool false => ⟨.norm (.bool false), [], []⟩
      | .any, .bool true => ⟨.norm (.bool true), [], []⟩
      | .all, .bool true => quantL ev ρ q x b vs acc
      | .any, .bool false => quantL ev ρ q x b vs acc
      | .sum, .int n => quantL ev ρ q x b vs (wrap64 (acc + n))
      | _, _ => failOut (.str "R0103")

/-- `await`: sonda até ser verdadeira ou esgotar as sondagens. -/
def awaitL (ev : Env → Ex → Out) (ρ : Env) (c : Ex) : Nat → Out
  | 0 => failOut (.str "R0910")
  | k + 1 => (ev ρ c).seq fun r =>
      match r with
      | .bool true => ⟨.norm .unit, [], []⟩
      | .bool false => awaitL ev ρ c k
      | _ => failOut (.str "R0103")

/-- As tentativas de um `refine`: devolve `some (valor, recusados)` se aceitou, `none` se esgotou. -/
def refineL (o : Orc) (m : String) (vs : List V) (pol : String) : Nat → Nat → Option (Option (V × V))
  | 0, _ => some none
  | n + 1, k => match o.model m vs k with
    | none => none
    | some none => refineL o m vs pol n (k + 1)
    | some (some v) => match o.verdict pol v with
      | some r => some (some r)
      | none => refineL o m vs pol n (k + 1)

/-- Compensações, em ordem reversa: devolve o traço e a lista de falhas. -/
def compL (o : Orc) (P : Prog) : List (String × List V) → List Ev × List V
  | [] => ([], [])
  | (t, args) :: rest =>
    let (tr, bad) := compL o P rest
    match (P.tool t).bind (·.comp) with
    | none => (tr, bad ++ [.str "sem compensador"])
    | some c =>
      match o.tool c args with
      | some _ => (tr ++ [.call c args], bad)
      | none => (tr ++ [.call c args], bad ++ [o.msg c args])

/-- A sonda confirmou o invariante. -/
def probeOk : R → Bool
  | .norm (.bool true) => true
  | _ => false
/-- A falha da sonda entra na lista de resíduos. -/
def probeBad : R → List V
  | .fail pm => [pm]
  | _ => []
def probeOof : R → Bool
  | .oof => true
  | _ => false

/-- **E2.** As tentativas da reconciliação, até `fuel`: cada tentativa emite o evento `e` (o reenvio
ou a consulta); devolve os eventos e o primeiro desfecho conclusivo, ou `none` se esgotou. -/
def reconL (o : Orc) (t : String) (vs : List V) (e : Ev) : Nat → Nat → List Ev × Option St
  | 0, _ => ([], none)
  | n + 1, k => match o.st t vs k with
    | .unknown => let r := reconL o t vs e n (k + 1); (e :: r.1, r.2)
    | s => ([e], some s)

/-- A operação que uma chamada aplicada registra no quadro do `atomic`: a da ferramenta compensável. -/
def regOf (td : Tool) (t : String) (vs : List V) : List (String × List V) :=
  match td.comp with
  | some _ => [(t, vs)]
  | none => []

/-- **E2.** O desfecho de uma chamada com chave que terminou em `TimeoutUnknown`. A operação
compensável entra no quadro (`reg`) antes do tratador, como no ARX (`push_op` no timeout).
Sem tratador: R0930. Com o tratador `reconcile p fuel n else { transfer p; w }`: o provedor opaco
não tem protocolo e vai direto ao `else`; os outros tentam até `n` vezes. -/
def unkOut (o : Orc) (t : String) (vs : List V) (pv : Nat) (h : Option (Nat × V))
    (reg : List (String × List V)) : Out :=
  match h with
  | none => ⟨.fail (.str "R0930"), [.call t vs], reg⟩
  | some (fuel, w) =>
    let rr := if pv = 2 then ([], none) else reconL o t vs (if pv = 0 then .call t vs else .query t vs) fuel 1
    match rr.2 with
    | some (.done v) => ⟨.norm v, .call t vs :: rr.1, reg⟩
    | some (.blame m) => ⟨.fail m, .call t vs :: rr.1, reg⟩
    | some (.notapp m) => ⟨.fail m, .call t vs :: rr.1, []⟩
    | _ => ⟨.abort w, .call t vs :: rr.1 ++ [.xfer t vs], reg⟩

/-- **E2.** Depois que o tratador encerrou o evento dentro de um `atomic`: compensações em ordem
reversa e a sonda, como numa falha; recuperado, o encerramento continua (o tratador `on failure`
não roda); senão, o de `compensation_failed`. -/
def afterAbort (o : Orc) (P : Prog) (ev : Env → Ex → Out) (ρ : Env) (w : V) (ob : Out) (rc : Ex)
    (hc : Bool) (cx : String) (cb : Ex) : Out :=
  let cl := compL o P ob.ops
  let op := ev ρ rc
  let bad := cl.2 ++ probeBad op.r
  let pre := ob.tr ++ cl.1 ++ op.tr
  if probeOof op.r then ⟨.oof, pre, []⟩
  else if bad.isEmpty && probeOk op.r then ⟨.abort w, pre, []⟩
  else if hc then
    let oh := ev ((cx, .list bad) :: ρ) cb
    ⟨oh.r, pre ++ oh.tr, oh.ops⟩
  else ⟨.fail (.list bad), pre, []⟩

/-- Depois da falha do corpo de um `atomic`: compensações em ordem reversa, a sonda e o tratador. -/
def afterFail (o : Orc) (P : Prog) (ev : Env → Ex → Out) (ρ : Env) (m : V) (ob : Out) (rc : Ex)
    (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex) : Out :=
  let cl := compL o P ob.ops
  let op := ev ρ rc
  let bad := cl.2 ++ probeBad op.r
  let pre := ob.tr ++ cl.1 ++ op.tr
  if probeOof op.r then ⟨.oof, pre, []⟩
  else if bad.isEmpty && probeOk op.r then
    if hf then
      let oh := ev ((fx, m) :: ρ) fb
      ⟨oh.r, pre ++ oh.tr, oh.ops⟩
    else ⟨.fail m, pre, []⟩
  else if hc then
    let oh := ev ((cx, .list bad) :: ρ) cb
    ⟨oh.r, pre ++ oh.tr, oh.ops⟩
  else ⟨.fail (.list bad), pre, []⟩

def eval (o : Orc) (P : Prog) : Nat → Env → Ex → Out
  | 0, _, _ => ⟨.oof, [], []⟩
  | n + 1, ρ, e =>
    match e with
    | .atom a => match a.ev ρ with
      | some v => ⟨.norm v, [], []⟩
      | none => failOut .unit
    | .let_ x e b => (eval o P n ρ e).seq fun v => eval o P n ((x, v) :: ρ) b
    | .prim op as => match evAll ρ as with
      | none => failOut .unit
      | some vs => match o.prim op vs with
        | some v => ⟨.norm v, [], []⟩
        | none => failOut (o.msg op vs)
    | .call t as => match evAll ρ as, P.tool t with
      | some vs, some td =>
        if !td.req || o.req t vs then
          match o.tool t vs with
          | some v =>
            let reg := match td.comp with | some _ => [(t, vs)] | none => []
            if o.ack t vs then ⟨.norm v, [.call t vs], reg⟩ else ⟨.fail (o.msg t vs), [.call t vs], reg⟩
          | none => ⟨.fail (o.msg t vs), [.call t vs], []⟩
        else failOut (o.msg "R0630" vs)
      | _, _ => failOut .unit
    | .ite c t f => match c.ev ρ with
      | some (.bool true) => eval o P n ρ t
      | some (.bool false) => eval o P n ρ f
      | _ => failOut (.str "R0103")
    | .ret a => match a.ev ρ with
      | some v => ⟨.ret v, [], []⟩
      | none => failOut .unit
    | .infer m as => match evAll ρ as with
      | some vs => ⟨.norm (.draft m vs), [], []⟩
      | none => failOut .unit
    | .sample d => match d.ev ρ with
      | some (.draft m vs) => match o.model m vs 1 with
        | some (some v) => ⟨.norm v, [], []⟩
        | some none => failOut (.str "R0640")
        | none => failOut (o.msg m vs)
      | _ => failOut (.str "R0105")
    | .refine x xd d pol k els body => match d.ev ρ with
      | some (.draft m vs) => match refineL o m vs pol k 1 with
        | none => ⟨.fail (o.msg m vs), [.endorse .err], []⟩
        | some (some (v, dr)) =>
          let ob := eval o P n ((xd, dr) :: (x, v) :: ρ) body
          ⟨ob.r, .endorse (.acc v) :: ob.tr, ob.ops⟩
        | some none =>
          let oe := eval o P n ρ els
          let o1 : Out := ⟨oe.r, .endorse .exh :: oe.tr, oe.ops⟩
          o1.seq fun v => eval o P n ((xd, .list []) :: (x, v) :: ρ) body
      | _ => ⟨.fail (.str "R0105"), [.endorse .err], []⟩
    | .atomic rc body hf fx fb hc cx cb =>
      let ob := eval o P n ρ body
      match ob.r with
      | .norm v => ⟨.norm v, ob.tr, []⟩
      | .ret v => ⟨.ret v, ob.tr, []⟩
      | .oof => ⟨.oof, ob.tr, []⟩
      | .fail m => afterFail o P (eval o P n) ρ m ob rc hf fx fb hc cx cb
      | .abort w => afterAbort o P (eval o P n) ρ w ob rc hc cx cb
    | .await s c => awaitL (eval o P n) ρ c (o.polls s + 1)
    | .for_ x xs b => match xs.ev ρ with
      | some (.list vs) => forL (eval o P n) ρ x b vs
      | _ => failOut (.str "R0103")
    | .quant q x xs b => match xs.ev ρ with
      | some (.list vs) => quantL (eval o P n) ρ q x b vs 0
      | _ => failOut (.str "R0103")
    | .kcall t as pv h => match evAll ρ as, P.tool t with
      | some vs, some td =>
        if !td.req || o.req t vs then
          let reg := regOf td t vs
          if o.unk t vs then unkOut o t vs pv h reg
          else match o.tool t vs with
            | some v => if o.ack t vs then ⟨.norm v, [.call t vs], reg⟩ else ⟨.fail (o.msg t vs), [.call t vs], reg⟩
            | none => ⟨.fail (o.msg t vs), [.call t vs], []⟩
        else failOut (o.msg "R0630" vs)
      | _, _ => failOut .unit

/-! ## Observadores e o que eles veem -/

/-- `int`: integridade (E0412 e D15). `conf o`: confidencialidade no nível `o` (E0440). -/
inductive Obs where
  | int
  | conf (o : Nat)
  deriving Repr, DecidableEq

def low : Obs → L → Prop
  | .int, l => l.a ≤ 1
  | .conf o, l => l.b ≤ o

instance (O : Obs) (l : L) : Decidable (low O l) := by cases O <;> unfold low <;> infer_instance

/-- Os argumentos que o observador vê numa chamada. -/
def seenArgs : Obs → List Prm → List V → List V
  | _, [], _ => []
  | _, _, [] => []
  | .int, p :: ps, v :: vs => (match p.ri with | some _ => [v] | none => []) ++ seenArgs .int ps vs
  | .conf o, p :: ps, v :: vs => (if p.rc ≤ o then [v] else []) ++ seenArgs (.conf o) ps vs

/-- A chamada é observável: irrevogável ou com parâmetro de integridade declarado (`int`);
com algum parâmetro de canal no nível `o` ou abaixo (`conf o`). -/
def seenCall : Obs → Tool → Bool
  | .int, td => td.irrev || td.ps.any (fun p => p.ri.isSome)
  | .conf o, td => td.ps.any (fun p => p.rc ≤ o)

inductive SEv where
  | call (t : String) (args : List V)
  | endorse (d : Dec)
  | query (t : String) (args : List V)
  | xfer (t : String) (args : List V)


def proj (O : Obs) (P : Prog) : Ev → Option SEv
  | .call t args => match P.tool t with
    | some td => if seenCall O td then some (.call t (seenArgs O td.ps args)) else none
    | none => none
  | .endorse d => match O with
    | .int => some (.endorse d)
    | .conf _ => none
  -- E2: a consulta e a transferência levam os argumentos da operação para fora do processo; o
  -- observador as vê como veria a chamada
  | .query t args => match P.tool t with
    | some td => if seenCall O td then some (.query t (seenArgs O td.ps args)) else none
    | none => none
  | .xfer t args => match P.tool t with
    | some td => if seenCall O td then some (.xfer t (seenArgs O td.ps args)) else none
    | none => none

def projT (O : Obs) (P : Prog) (t : List Ev) : List SEv := t.filterMap (proj O P)

/-- As compensações que o observador veria, se as operações registradas fossem compensadas. -/
def projOps (O : Obs) (P : Prog) (ops : List (String × List V)) : List SEv :=
  ops.filterMap fun (t, vs) => match (P.tool t).bind (·.comp) with
    | some c => proj O P (.call c vs)
    | none => none

/-! ## O verificador -/

/-- Resumo de saídas: a dependência da decisão de sair por `return` e por falha. -/
structure X where
  ret : L
  fail : L
  deriving Repr, DecidableEq, Inhabited

def X.none : X := ⟨L.bot, L.bot⟩
def X.join (x y : X) : X := ⟨x.ret ⋓ y.ret, x.fail ⋓ y.fail⟩
/-- a dependência de qual saída foi tomada -/
def X.dec (x : X) : L := x.ret ⋓ x.fail
/-- o que a continuação herda: `return` sempre; a falha só se capturada no mesmo tratador -/
def X.cont (capt : Bool) (x : X) : L := if capt then x.dec else x.ret

abbrev Ctx := List (String × L)

def At.lab (Γ : Ctx) : At → Option L
  | .var x => Γ.lookup x
  | .lit _ => some L.bot

def labAll (Γ : Ctx) : List At → Option (List L)
  | [] => some []
  | a :: as => do let l ← a.lab Γ; let ls ← labAll Γ as; pure (l :: ls)

/-- O contexto que decide se a chamada acontece: com `requires`, os argumentos que o contrato
lê também decidem (o contrato recusa a chamada antes de ela sair). -/
def occ (κ : L) (td : Tool) (ls : List L) : L := if td.req then κ ⋓ L.joins ls else κ

/-- As obrigações de um sítio de chamada sob o contexto `κ` (D15, E0412, E0440). -/
def siteOk (κ : L) (td : Tool) (ls : List L) : Bool :=
  (if td.irrev || td.ps.any (fun p => p.ri.isSome) then decide ((occ κ td ls).a ≤ 1) else true) &&
  ((td.ps.zip ls).all fun (p, l) =>
    -- o argumento e a ocorrência da chamada no nível exigido (`^ Trusted` também contra um ramo
    -- decidido por dado Endorsed; revisão da E3, M1)
    (match p.ri with | some r => decide (l.a ≤ r ∧ l.a ≤ 1 ∧ (occ κ td ls).a ≤ r) | none => true) &&
      decide (max l.b (occ κ td ls).b ≤ p.rc)) &&
  decide (td.ps.length = ls.length)

/-- O rótulo do resultado: sem declaração, o dos argumentos; com declaração que sobe o rótulo
(`^ Trusted`/`^ Endorsed`, `^ Public`/`^ Internal`), a declaração junto com os argumentos dos
parâmetros declarados naquela dimensão; com declaração que só rebaixa, ela junto com todos os
argumentos. -/
def retLab (td : Tool) (ls : List L) : L :=
  let pl := td.ps.zip ls
  ⟨match td.reti with
    | none => (L.joins ls).a
    | some i => if i ≤ 1 then max i (L.joins ((pl.filter fun q => q.1.ri.isSome).map (·.2))).a
                else max i (L.joins ls).a,
   match td.retc with
    | none => (L.joins ls).b
    | some c => if c < 2 then max c (L.joins ((pl.filter fun q => decide (q.1.rc < 2)).map (·.2))).b
                else max c (L.joins ls).b⟩

/-- Resultado do verificador: o rótulo do valor, o resumo de saídas e os sítios compensáveis
(compensador e rótulos dos argumentos), que o `atomic` confere sob o contexto da decisão. -/
structure Res where
  l : L
  x : X
  cs : List (Tool × List L × L)
  deriving Inhabited

/-- Os passos da iteração de ponto fixo de um laço: `k₀ ⋓ f(k)`, quatro vezes a partir de `k₀`. -/
def iter4 (f : L → Option L) (k0 : L) : Option L := do
  let k1 ← f k0
  let k2 ← f k1
  let k3 ← f k2
  f k3

/-- A dependência do que as compensações registradas fazem: os argumentos e o contexto de cada
sítio compensável. -/
def lcompOf (cs : List (Tool × List L × L)) : L := L.joins (cs.map fun (_, ls, k) => L.joins ls ⋓ k)

/-- O sítio de uma chamada compensável: o compensador precisa passar nas obrigações aqui também. -/
def compCs (P : Prog) (κ : L) (td : Tool) (ls : List L) : Option (List (Tool × List L × L)) :=
  match td.comp with
  | none => some []
  | some c => match P.tool c with
    | some cd => if siteOk κ cd ls then some [(cd, ls, κ)] else none
    | none => none

/-- **E2.** O termo pode encerrar o evento pelo tratador de `TimeoutUnknown`: contém uma chamada
com chave com tratador numa posição de onde o encerramento sai. A sonda de um `atomic` não conta: o
ARX trata o encerramento na sonda como sonda sem resposta. -/
def Ex.mab : Ex → Bool
  | .let_ _ e b => e.mab || b.mab
  | .ite _ t f => t.mab || f.mab
  | .refine _ _ _ _ _ els body => els.mab || body.mab
  | .atomic _ body _ _ fb _ _ cb => body.mab || fb.mab || cb.mab
  | .await _ c => c.mab
  | .for_ _ _ b => b.mab
  | .quant _ _ _ b => b.mab
  | .kcall _ _ _ h => h.isSome
  | _ => false

def chk (P : Prog) (capt : Bool) (Γ : Ctx) (κ : L) : Ex → Option Res
  | .atom a => do let l ← a.lab Γ; pure ⟨l, ⟨L.bot, κ⟩, []⟩
  | .let_ x e b => do
    let r1 ← chk P capt Γ κ e
    let r2 ← chk P capt ((x, r1.l) :: Γ) (κ ⋓ r1.x.cont capt) b
    pure ⟨r2.l, r1.x.join r2.x, r1.cs ++ r2.cs⟩
  | .prim _ as => do
    let ls ← labAll Γ as
    let l := L.joins ls
    pure ⟨l, ⟨L.bot, κ ⋓ l⟩, []⟩
  | .call t as => do
    let td ← P.tool t
    let ls ← labAll Γ as
    let cs ← compCs P κ td ls
    if siteOk κ td ls then pure ⟨retLab td ls, ⟨L.bot, κ ⋓ L.joins ls⟩, cs⟩ else none
  | .ite c t f => do
    let lc ← c.lab Γ
    let k := κ ⋓ lc
    let rt ← chk P capt Γ k t
    let rf ← chk P capt Γ k f
    pure ⟨rt.l ⋓ rf.l ⋓ lc, ⟨rt.x.ret ⋓ rf.x.ret, rt.x.fail ⋓ rf.x.fail ⋓ k⟩, rt.cs ++ rf.cs⟩
  | .ret a => do let _ ← a.lab Γ; pure ⟨L.bot, ⟨κ, L.bot⟩, []⟩
  | .infer _ as => do
    let ls ← labAll Γ as
    pure ⟨⟨2, (L.joins ls).b⟩, ⟨L.bot, κ⟩, []⟩
  | .sample d => do
    let ld ← d.lab Γ
    pure ⟨⟨2, ld.b⟩, ⟨L.bot, κ ⋓ ⟨2, ld.b⟩⟩, []⟩
  | .refine x xd d _ _ els body => do
    let ld ← d.lab Γ
    -- robustez: a decisão de endossar não fica sob controle de dado não confiável
    if κ.a ≤ 1 then
      -- o veredito conta como Endorsed na integridade (a decisão é o evento `endorse`) e como o
      -- rascunho na confidencialidade (a política não desclassifica)
      let kv : L := ⟨κ.a, max κ.b ld.b⟩
      let re ← chk P capt Γ kv els
      let kb := kv ⋓ re.x.cont capt
      let lx : L := ⟨max 1 re.l.a, max ld.b re.l.b⟩ ⋓ kv
      let rb ← chk P capt ((xd, ⟨2, ld.b⟩ ⋓ kv) :: (x, lx) :: Γ) kb body
      pure ⟨rb.l ⋓ kv, ⟨re.x.ret ⋓ rb.x.ret, re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ⟩, re.cs ++ rb.cs⟩
    else none
  | .atomic rc body _ fx fb _ cx cb => do
    let rb ← chk P true Γ κ body
    -- compensar ou não depende de qual saída o corpo tomou
    let kc := κ ⋓ rb.x.dec
    if rb.cs.all (fun (td, ls, _) => siteOk kc td ls) then
      let rp ← chk P true Γ kc rc
      -- no ARX, uma chamada compensável da sonda entra no `atomic` externo: fora de F
      if rp.cs.isEmpty then
        let lcomp := lcompOf rb.cs
        let kr := kc ⋓ rp.l ⋓ rp.x.dec ⋓ lcomp
        -- a mensagem de falha (`e`, `cf`) é texto do provedor: Untrusted, como no checker de
        -- superfície, além do que a decisão de falhar carrega (E3, 28/11)
        let rf ← chk P capt ((fx, ⟨2, 0⟩ ⋓ rb.x.fail) :: Γ) kr fb
        let rcf ← chk P capt ((cx, ⟨2, 0⟩ ⋓ kr) :: Γ) kr cb
        -- E2: um encerramento pelo tratador no corpo só sai do `atomic` se a sonda confirmar a
        -- recuperação; senão vai ao tratador de `compensation_failed`. Sair ou não depende de `kr`
        pure ⟨rb.l ⋓ rb.x.dec ⋓ rf.l ⋓ rcf.l ⋓ kr,
              ⟨rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓ (if body.mab then kr else L.bot),
               rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓ kr⟩,
              rf.cs ++ rcf.cs⟩
      else none
    else none
  | .await _ c => do
    let f := fun k => do
      let r ← chk P capt Γ k c
      pure (κ ⋓ r.l ⋓ r.x.cont capt)
    let k4 ← iter4 f κ
    let r ← chk P capt Γ k4 c
    if L.leb (κ ⋓ r.l ⋓ r.x.cont capt) k4 then
      pure ⟨L.bot, ⟨r.x.ret, r.x.fail ⋓ k4 ⋓ r.l⟩, r.cs⟩
    else none
  | .for_ x xs b => do
    let ll ← xs.lab Γ
    let k0 := κ ⋓ ll
    let f := fun k => do
      let r ← chk P capt ((x, ll) :: Γ) k b
      pure (k0 ⋓ r.x.cont capt)
    let k4 ← iter4 f k0
    let r ← chk P capt ((x, ll) :: Γ) k4 b
    if L.leb (k0 ⋓ r.x.cont capt) k4 then
      pure ⟨L.bot, ⟨r.x.ret, r.x.fail ⋓ k4⟩, r.cs⟩
    else none
  | .quant _ x xs b => do
    let ll ← xs.lab Γ
    let k0 := κ ⋓ ll
    let f := fun k => do
      let r ← chk P capt ((x, ll) :: Γ) k b
      pure (k0 ⋓ r.l ⋓ r.x.cont capt)
    let k4 ← iter4 f k0
    let r ← chk P capt ((x, ll) :: Γ) k4 b
    if L.leb (k0 ⋓ r.l ⋓ r.x.cont capt) k4 then
      pure ⟨ll ⋓ r.l ⋓ k4, ⟨r.x.ret, r.x.fail ⋓ k4 ⋓ r.l⟩, r.cs⟩
    else none
  /- **E2.** A chamada com chave. Além das obrigações da chamada comum sob `κ`, o que acontece
  depois de um `TimeoutUnknown` (reenvio, consulta, transferência, encerramento pelo tratador)
  depende de todos os argumentos (hipótese estrita da falha de transporte): as mesmas obrigações
  valem sob `κ ⋓ args`, como para um contrato `requires`. O encerramento pelo tratador conta como
  `return` (`x.ret`), e o valor que a reconciliação devolve depende de todos os argumentos. -/
  | .kcall t as _ h => do
    let td ← P.tool t
    let ls ← labAll Γ as
    let cs ← compCs P κ td ls
    let k' := κ ⋓ L.joins ls
    if siteOk κ td ls && siteOk k' td ls then
      pure ⟨retLab td ls ⋓ L.joins ls, ⟨if h.isSome then k' else L.bot, k'⟩, cs⟩
    else none

end Aletheia.Flow

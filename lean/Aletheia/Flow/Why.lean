import Aletheia.Flow.Core

/-!
# Ciclo 2, E3: onde o verificador recusou (só para a mensagem)

`chkW` acompanha `chk` passo a passo e, quando ela recusa, devolve **onde** (o caminho até o nó
do termo) e **por quê**. Ela **não decide nada**: o veredito do `athc` é `chk`, a definição dos
teoremas. O `ath-flow` confere, a cada execução, que `chkW` aceita exatamente quando `chk`
aceita; se as duas discordarem, a mensagem sai sem localização e o veredito continua o de `chk`.

Caminho: o índice do filho em cada nó. `let_`: 0 o valor, 1 o corpo; `ite`: 0 então, 1 senão;
`refine`: 0 o `else`, 1 o corpo; `atomic`: 0 a sonda, 1 o corpo, 2 `on failure`, 3
`on compensation_failed`; `await`, `for_`, `quant`: 0 o corpo.
-/

namespace Aletheia.Flow

/-- Por que o verificador recusou: o código de superfície, a mensagem e o argumento, se houver. -/
structure Why where
  path : List Nat
  code : String
  msg : String
  arg : Option Nat
  deriving Inhabited

abbrev W := Except Why

def wfail (code msg : String) (arg : Option Nat := none) : W α := .error ⟨[], code, msg, arg⟩

def wlift (o : Option α) (msg : String) : W α :=
  match o with
  | some a => .ok a
  | none => wfail "E0490" msg

def wsub (i : Nat) (m : W α) : W α :=
  match m with
  | .ok a => .ok a
  | .error w => .error { w with path := i :: w.path }

/-- A primeira obrigação de `siteOk` que falha, na ordem em que `siteOk` as conjuga. -/
def siteWhy (κ : L) (td : Tool) (ls : List L) : Option (String × String × Option Nat) :=
  let oc := occ κ td ls
  let observed := td.irrev || td.ps.any (fun p => p.ri.isSome)
  if observed && !decide (oc.a ≤ 1) then
    some ("E0412",
      if td.irrev then "efeito irrevogável decidido por dado não confiável (D15)"
      else "chamada com parâmetro de integridade decidida por dado não confiável", none)
  else
    let rec go (i : Nat) : List (Prm × L) → Option (String × String × Option Nat)
      | [] => none
      | (p, l) :: rest =>
        let iok := match p.ri with | some r => decide (l.a ≤ r ∧ l.a ≤ 1) | none => true
        let ook := match p.ri with | some r => decide (oc.a ≤ r) | none => true
        if !iok then some ("E0412", "argumento abaixo da integridade exigida pelo parâmetro", some i)
        else if !ook then
          some ("E0412", "chamada decidida por dado abaixo da integridade exigida pelo parâmetro", some i)
        else if !decide (max l.b oc.b ≤ p.rc) then
          some ("E0440",
            if decide (l.b ≤ p.rc) then "canal decidido por dado confidencial acima do nível do parâmetro"
            else "argumento acima da confidencialidade aceita pelo parâmetro", some i)
        else go (i + 1) rest
    match go 0 (td.ps.zip ls) with
    | some w => some w
    | none =>
      if decide (td.ps.length = ls.length) then none
      else some ("E0490", "aridade do termo diferente da declaração", none)

def siteW (κ : L) (td : Tool) (ls : List L) (pre : String) : W Unit :=
  match siteWhy κ td ls with
  | none => if siteOk κ td ls then .ok () else wfail "E0490" s!"{pre}: recusa sem causa localizada"
  | some (c, m, a) => if siteOk κ td ls then wfail "E0490" s!"{pre}: causa sem recusa" else wfail c s!"{pre}{m}" a

def compCsW (P : Prog) (κ : L) (td : Tool) (ls : List L) : W (List (Tool × List L × L)) :=
  match td.comp with
  | none => .ok []
  | some c => match P.tool c with
    | some cd => do siteW κ cd ls s!"compensador `{c}`: "; pure [(cd, ls, κ)]
    | none => wfail "E0490" s!"compensador `{c}` não declarado"

def iter4W (f : L → W L) (k0 : L) : W L := do
  let k1 ← f k0
  let k2 ← f k1
  let k3 ← f k2
  f k3

def chkW (P : Prog) (capt : Bool) (Γ : Ctx) (κ : L) : Ex → W Res
  | .atom a => do let l ← wlift (a.lab Γ) "variável sem rótulo"; pure ⟨l, ⟨L.bot, κ⟩, []⟩
  | .let_ x e b => do
    let r1 ← wsub 0 (chkW P capt Γ κ e)
    let r2 ← wsub 1 (chkW P capt ((x, r1.l) :: Γ) (κ ⋓ r1.x.cont capt) b)
    pure ⟨r2.l, r1.x.join r2.x, r1.cs ++ r2.cs⟩
  | .prim _ as => do
    let ls ← wlift (labAll Γ as) "argumento sem rótulo"
    let l := L.joins ls
    pure ⟨l, ⟨L.bot, κ ⋓ l⟩, []⟩
  | .call t as => do
    let td ← wlift (P.tool t) s!"ferramenta `{t}` não declarada"
    let ls ← wlift (labAll Γ as) "argumento sem rótulo"
    let cs ← compCsW P κ td ls
    siteW κ td ls ""
    pure ⟨retLab td ls, ⟨L.bot, κ ⋓ L.joins ls⟩, cs⟩
  | .ite c t f => do
    let lc ← wlift (c.lab Γ) "condição sem rótulo"
    let k := κ ⋓ lc
    let rt ← wsub 0 (chkW P capt Γ k t)
    let rf ← wsub 1 (chkW P capt Γ k f)
    pure ⟨rt.l ⋓ rf.l ⋓ lc, ⟨rt.x.ret ⋓ rf.x.ret, rt.x.fail ⋓ rf.x.fail ⋓ k⟩, rt.cs ++ rf.cs⟩
  | .ret a => do let _ ← wlift (a.lab Γ) "valor sem rótulo"; pure ⟨L.bot, ⟨κ, L.bot⟩, []⟩
  | .infer _ as => do
    let ls ← wlift (labAll Γ as) "campo sem rótulo"
    pure ⟨⟨2, (L.joins ls).b⟩, ⟨L.bot, κ⟩, []⟩
  | .sample d => do
    let ld ← wlift (d.lab Γ) "rascunho sem rótulo"
    pure ⟨⟨2, ld.b⟩, ⟨L.bot, κ ⋓ ⟨2, ld.b⟩⟩, []⟩
  | .refine x xd d _ _ els body => do
    let ld ← wlift (d.lab Γ) "rascunho sem rótulo"
    if κ.a ≤ 1 then
      let kv : L := ⟨κ.a, max κ.b ld.b⟩
      let re ← wsub 0 (chkW P capt Γ kv els)
      let kb := kv ⋓ re.x.cont capt
      let lx : L := ⟨max 1 re.l.a, max ld.b re.l.b⟩ ⋓ kv
      let rb ← wsub 1 (chkW P capt ((xd, ⟨2, ld.b⟩ ⋓ kv) :: (x, lx) :: Γ) kb body)
      pure ⟨rb.l ⋓ kv, ⟨re.x.ret ⋓ rb.x.ret, re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ⟩, re.cs ++ rb.cs⟩
    else wfail "E0412" "a decisão de endosso (`refine`) fica sob controle de dado não confiável"
  | .atomic rc body _ fx fb _ cx cb => do
    let rb ← wsub 1 (chkW P true Γ κ body)
    let kc := κ ⋓ rb.x.dec
    if rb.cs.all (fun (td, ls, _) => siteOk kc td ls) then
      let rp ← wsub 0 (chkW P true Γ kc rc)
      if rp.cs.isEmpty then
        let lcomp := lcompOf rb.cs
        let kr := kc ⋓ rp.l ⋓ rp.x.dec ⋓ lcomp
        let rf ← wsub 2 (chkW P capt ((fx, ⟨2, 0⟩ ⋓ rb.x.fail) :: Γ) kr fb)
        let rcf ← wsub 3 (chkW P capt ((cx, ⟨2, 0⟩ ⋓ kr) :: Γ) kr cb)
        pure ⟨rb.l ⋓ rb.x.dec ⋓ rf.l ⋓ rcf.l ⋓ kr,
              ⟨rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓ (if body.mab then kr else L.bot),
               rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓ kr⟩,
              rf.cs ++ rcf.cs⟩
      else wsub 0 (wfail "E0490" "sonda `recover` com chamada compensável (fora de F)")
    else
      match rb.cs.find? (fun (td, ls, _) => !siteOk kc td ls) with
      | some (td, ls, _) =>
        match siteWhy kc td ls with
        | some (c, m, a) => wfail c s!"compensação decidida pela saída do corpo: {m}" a
        | none => wfail "E0490" "compensação recusada sem causa localizada"
      | none => wfail "E0490" "compensação recusada sem causa localizada"
  | .await _ c => do
    let f := fun k => do
      let r ← wsub 0 (chkW P capt Γ k c)
      pure (κ ⋓ r.l ⋓ r.x.cont capt)
    let k4 ← iter4W f κ
    let r ← wsub 0 (chkW P capt Γ k4 c)
    if L.leb (κ ⋓ r.l ⋓ r.x.cont capt) k4 then
      pure ⟨L.bot, ⟨r.x.ret, r.x.fail ⋓ k4 ⋓ r.l⟩, r.cs⟩
    else wfail "E0490" "`await`: o contexto não estabilizou"
  | .for_ x xs b => do
    let ll ← wlift (xs.lab Γ) "lista sem rótulo"
    let k0 := κ ⋓ ll
    let f := fun k => do
      let r ← wsub 0 (chkW P capt ((x, ll) :: Γ) k b)
      pure (k0 ⋓ r.x.cont capt)
    let k4 ← iter4W f k0
    let r ← wsub 0 (chkW P capt ((x, ll) :: Γ) k4 b)
    if L.leb (k0 ⋓ r.x.cont capt) k4 then
      pure ⟨L.bot, ⟨r.x.ret, r.x.fail ⋓ k4⟩, r.cs⟩
    else wfail "E0490" "`for`: o contexto não estabilizou"
  | .quant _ x xs b => do
    let ll ← wlift (xs.lab Γ) "lista sem rótulo"
    let k0 := κ ⋓ ll
    let f := fun k => do
      let r ← wsub 0 (chkW P capt ((x, ll) :: Γ) k b)
      pure (k0 ⋓ r.l ⋓ r.x.cont capt)
    let k4 ← iter4W f k0
    let r ← wsub 0 (chkW P capt ((x, ll) :: Γ) k4 b)
    if L.leb (k0 ⋓ r.l ⋓ r.x.cont capt) k4 then
      pure ⟨ll ⋓ r.l ⋓ k4, ⟨r.x.ret, r.x.fail ⋓ k4 ⋓ r.l⟩, r.cs⟩
    else wfail "E0490" "quantificador: o contexto não estabilizou"
  | .kcall t as _ h => do
    let td ← wlift (P.tool t) s!"ferramenta `{t}` não declarada"
    let ls ← wlift (labAll Γ as) "argumento sem rótulo"
    let cs ← compCsW P κ td ls
    siteW κ td ls ""
    siteW (κ ⋓ L.joins ls) td ls "depois de `TimeoutUnknown` (o desfecho depende de todos os argumentos): "
    pure ⟨retLab td ls ⋓ L.joins ls, ⟨if h.isSome then κ ⋓ L.joins ls else L.bot, κ ⋓ L.joins ls⟩, cs⟩

/-- O programa com todos os canais em `Secret`: as obrigações de confidencialidade ficam
triviais e as de integridade, com os mesmos rótulos, não mudam. Se `chk` recusa o programa e
aceita este, a recusa é de confidencialidade (E0440). -/
def Prog.relaxConf (P : Prog) : Prog :=
  ⟨P.tools.map fun (n, t) => (n, { t with ps := t.ps.map fun p => { p with rc := 2 } })⟩

end Aletheia.Flow

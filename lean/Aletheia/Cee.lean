/-!
# E7.2b — modelo formal independente da CEE-S e do decisor de requisições

Modelo **independente** do código Rust (`crates/ath-cee`): nada aqui é extraído de lá, e nada
aqui é importado por outro módulo do Aletheia. Não muda `chk`, nenhum teorema existente, nenhum
axioma e nenhuma hipótese. O que se prova é sobre **este modelo**: a correspondência com o código
implantado é conferida por testes diferenciais (`AletheiaCeeCasos`, `bench/cee/`), não por prova.

* **Lema 1** (`contido_iff`): `ρ ⊑ ρ′ ⟺ ⟦ρ⟧ ⊆ ⟦ρ′⟧` — as três regras de contenção são corretas e
  completas para a denotação por prefixo de segmentos.
* **Lema 2** (`nao_alarga`): um átomo contido em outro nunca autoriza mais que ele; a contenção é
  transitiva (`Atomo.contido_trans`).
* **Lema 3, revisto** (`lema3`): se o juízo residual admite o átomo `a` com `Γ` e obrigação `R`, e a
  requisição concreta satisfaz `Γ` **e** `R`, então toda instância de `a` cai em algum átomo de Π;
  `lema3_K` estende a todos os átomos de `K(o)`.
* **Decisor** (`decide_correto`, `resolve_unica`): uma requisição permitida resolve para uma operação
  única do catálogo, e todo efeito declarado dela cai em Π.
* **Composição** (`confinamento`): sob a hipótese H-Mon (toda requisição emitida passa pelo decisor
  com os rótulos da autoridade que a emite) — premissa, não teorema — todo efeito declarado de toda
  requisição emitida está em Π. T2 continua como está; aqui ela é só a premissa de quem emite.
-/

namespace Aletheia.Cee

/-! ## Padrões e denotação -/

structure Padrao where
  segs : List String
  curinga : Bool
  deriving DecidableEq, Repr

/-- `⟦p⟧ = {p}`; `⟦p.*⟧ = {q | p é prefixo (em segmentos) de q}`. -/
def Padrao.den (ρ : Padrao) (q : List String) : Prop :=
  if ρ.curinga then ρ.segs <+: q else q = ρ.segs

/-- As três regras: `p ⊑ p`; `p ⊑ p′.*` e `p.* ⊑ p′.*` se `p′` é prefixo de `p`. -/
def Padrao.contido : Padrao → Padrao → Bool
  | ⟨p, false⟩, ⟨p', false⟩ => decide (p = p')
  | ⟨p, _⟩, ⟨p', true⟩ => p'.isPrefixOf p
  | ⟨_, true⟩, ⟨_, false⟩ => false

/-- **Lema 1.** -/
theorem contido_iff (ρ ρ' : Padrao) : ρ.contido ρ' = true ↔ ∀ q, ρ.den q → ρ'.den q := by
  obtain ⟨p, c⟩ := ρ
  obtain ⟨p', c'⟩ := ρ'
  cases c <;> cases c' <;> simp only [Padrao.contido, Padrao.den, List.isPrefixOf_iff_prefix,
    decide_eq_true_eq, Bool.false_eq_true, if_false, if_true]
  · constructor
    · intro h q hq; rw [hq, h]
    · intro h; exact h p rfl
  · constructor
    · intro h q hq; rw [hq]; exact h
    · intro h; exact h p rfl
  · constructor
    · intro h; exact absurd h (by simp)
    · intro h
      have h1 := h p (List.prefix_refl p)
      have h2 := h (p ++ ["a"]) (List.prefix_append p ["a"])
      have : (p ++ ["a"]).length = p.length := by rw [h2, ← h1]
      simp at this
  · constructor
    · intro h q hq; exact h.trans hq
    · intro h; exact h p (List.prefix_refl p)

theorem Padrao.contido_trans {a b c : Padrao} (h1 : a.contido b = true) (h2 : b.contido c = true) :
    a.contido c = true :=
  (contido_iff a c).mpr fun q hq => (contido_iff b c).mp h2 q ((contido_iff a b).mp h1 q hq)

/-! ## Escopos -/

structure Campo where
  nome : String
  /-- `false` para fatos do mundo (`mundo.*`): nunca avaliáveis sobre a requisição -/
  aval : Bool
  deriving DecidableEq, Repr

/-- Conjunção de igualdades `campo = valor`. -/
abbrev Escopo := List (Campo × String)

/-- Os campos observados de uma requisição concreta. -/
abbrev Req := Campo → Option String

def sat (r : Req) (φ : Escopo) : Prop := ∀ x ∈ φ, x.1.aval = true ∧ r x.1 = some x.2

def satB (r : Req) (φ : Escopo) : Bool := φ.all fun x => x.1.aval && decide (r x.1 = some x.2)

theorem satB_iff (r : Req) (φ : Escopo) : satB r φ = true ↔ sat r φ := by
  simp [satB, sat, List.all_eq_true]

/-- `φ ⇒ φ′` por inclusão. -/
def implica (φ φ' : Escopo) : Bool := φ'.all fun x => decide (x ∈ φ)

theorem implica_sat {r : Req} {φ φ' : Escopo} (h : implica φ φ' = true) (hs : sat r φ) : sat r φ' := by
  intro x hx
  simp only [implica, List.all_eq_true, decide_eq_true_eq] at h
  exact hs x (h x hx)

/-- Algum campo com valores diferentes nos dois escopos. -/
def contradiz (a b : Escopo) : Bool :=
  a.any fun x => b.any fun y => decide (x.1 = y.1) && decide (x.2 ≠ y.2)

/-! ## Átomos -/

inductive Modo
  | observa
  | altera
  deriving DecidableEq, Repr

structure Atomo where
  modo : Modo
  dom : String
  recurso : Padrao
  esc : Escopo
  deriving DecidableEq, Repr

/-- Uma instância de efeito: modo, domínio, recurso concreto e a requisição que a causa. -/
structure Inst where
  modo : Modo
  dom : String
  q : List String
  r : Req

def Atomo.mem (b : Atomo) (i : Inst) : Prop :=
  i.modo = b.modo ∧ i.dom = b.dom ∧ b.recurso.den i.q ∧ sat i.r b.esc

def Atomo.contido (a b : Atomo) : Bool :=
  decide (a.modo = b.modo) && decide (a.dom = b.dom) && a.recurso.contido b.recurso && implica a.esc b.esc

/-- **Lema 2 (não alargamento).** -/
theorem nao_alarga {a b : Atomo} {i : Inst} (h : a.contido b = true) (hi : a.mem i) : b.mem i := by
  simp only [Atomo.contido, Bool.and_eq_true, decide_eq_true_eq] at h
  obtain ⟨⟨⟨hm, hd⟩, hr⟩, he⟩ := h
  obtain ⟨im, id, iq, ir⟩ := hi
  exact ⟨im.trans hm, id.trans hd, (contido_iff _ _).mp hr _ iq, implica_sat he ir⟩

theorem Atomo.contido_trans {a b c : Atomo} (h1 : a.contido b = true) (h2 : b.contido c = true) :
    a.contido c = true := by
  simp only [Atomo.contido, Bool.and_eq_true, decide_eq_true_eq] at *
  obtain ⟨⟨⟨m1, d1⟩, r1⟩, e1⟩ := h1
  obtain ⟨⟨⟨m2, d2⟩, r2⟩, e2⟩ := h2
  refine ⟨⟨⟨m1.trans m2, d1.trans d2⟩, Padrao.contido_trans r1 r2⟩, ?_⟩
  simp only [implica, List.all_eq_true, decide_eq_true_eq] at *
  exact fun x hx => e1 x (e2 x hx)

/-! ## Contenção residual `K(o) ⊑ Π(E) ▷ R` -/

inductive Obrig
  | descarregada
  | residual (phi : List Escopo)
  deriving DecidableEq, Repr

def une (a g : Escopo) : Option Escopo := if contradiz a g then none else some (a ++ g)

def cand (pi : List Atomo) (a : Atomo) (g : Escopo) : List Atomo :=
  pi.filter fun b =>
    decide (b.modo = a.modo) && decide (b.dom = a.dom) && a.recurso.contido b.recurso && !contradiz b.esc g

/-- O que de `φ` a requisição ainda precisa conferir além de `Γ`. -/
def resto (g φ : Escopo) : Escopo := φ.filter fun x => !(g.any fun y => decide (y.1 = x.1))

/-- O juízo de um átomo: `none` é recusa. -/
def julgaAtomo (pi : List Atomo) (γ : Escopo) (a : Atomo) : Option (Escopo × Obrig) :=
  match une a.esc γ with
  | none => none
  | some g =>
    if g.all (fun x => x.1.aval) then
      let c := cand pi a g
      if c.isEmpty then none
      else if c.any (fun b => implica g b.esc) then some (g, .descarregada)
      else
        let phi := (c.map fun b => resto g b.esc).filter fun ψ => ψ.all fun x => x.1.aval
        if phi.isEmpty then none else some (g, .residual phi)
    else none

/-- A conferência, na requisição, do que o juízo deixou: `r ⊨ Γ ∧ R`. -/
def confere (r : Req) : Escopo × Obrig → Bool
  | (g, .descarregada) => satB r g
  | (g, .residual phi) => satB r g && phi.any (satB r)

theorem mem_cand {pi : List Atomo} {a b : Atomo} {g : Escopo} (h : b ∈ cand pi a g) :
    b ∈ pi ∧ b.modo = a.modo ∧ b.dom = a.dom ∧ a.recurso.contido b.recurso = true ∧ contradiz b.esc g = false := by
  simp only [cand, List.mem_filter, Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true'] at h
  exact ⟨h.1, h.2.1.1.1, h.2.1.1.2, h.2.1.2, h.2.2⟩

/-- Sem contradição com `Γ`, satisfazer `Γ` e o resto de `φ` é satisfazer `φ`. -/
theorem sat_de_resto {r : Req} {g φ : Escopo} (hc : contradiz φ g = false) (hg : sat r g)
    (hr : sat r (resto g φ)) : sat r φ := by
  intro x hx
  by_cases hk : (g.any fun y => decide (y.1 = x.1)) = true
  · obtain ⟨y, hy, hyx⟩ := List.any_eq_true.mp hk
    simp only [decide_eq_true_eq] at hyx
    have hv : x.2 = y.2 := by
      have : ¬ ((g.any fun y => decide (x.1 = y.1) && decide (x.2 ≠ y.2)) = true) := by
        intro h'
        have : contradiz φ g = true := List.any_eq_true.mpr ⟨x, hx, h'⟩
        rw [hc] at this; exact absurd this (by simp)
      apply Classical.byContradiction
      intro hne
      exact this (List.any_eq_true.mpr ⟨y, hy, by simp [hyx.symm, hne]⟩)
    obtain ⟨ha, hrv⟩ := hg y hy
    rw [hyx] at ha hrv
    exact ⟨ha, hv ▸ hrv⟩
  · apply hr x
    rw [resto, List.mem_filter]
    refine ⟨hx, ?_⟩
    have hf : (g.any fun y => decide (y.1 = x.1)) = false := Bool.eq_false_iff.mpr hk
    rw [hf]; rfl

/-- **Lema 3 (revisto).** Juízo admitido, `r ⊨ Γ` e `r ⊨ R` ⇒ toda instância de `a` cai em Π. -/
theorem lema3 {pi : List Atomo} {γ g : Escopo} {a : Atomo} {o : Obrig} {r : Req} {q : List String}
    (h : julgaAtomo pi γ a = some (g, o)) (hc : confere r (g, o) = true) (hq : a.recurso.den q) :
    ∃ b ∈ pi, b.mem ⟨a.modo, a.dom, q, r⟩ := by
  unfold julgaAtomo at h
  split at h
  · exact absurd h (by simp)
  rename_i g' _
  split at h
  · dsimp only at h
    split at h
    · exact absurd h (by simp)
    split at h
    · -- descarregada
      rename_i hany
      simp only [Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, rfl⟩ := h
      obtain ⟨b, hb, hi⟩ := List.any_eq_true.mp hany
      obtain ⟨hbpi, hm, hd, hr, _⟩ := mem_cand hb
      have hg : sat r g' := (satB_iff r g').mp (by simpa [confere] using hc)
      exact ⟨b, hbpi, hm.symm, hd.symm, (contido_iff _ _).mp hr q hq, implica_sat hi hg⟩
    · split at h
      · exact absurd h (by simp)
      simp only [Option.some.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, rfl⟩ := h
      simp only [confere, Bool.and_eq_true] at hc
      obtain ⟨hg, hphi⟩ := hc
      have hg := (satB_iff r g').mp hg
      obtain ⟨ψ, hψ, hsψ⟩ := List.any_eq_true.mp hphi
      simp only [List.mem_filter, List.mem_map] at hψ
      obtain ⟨⟨b, hb, rfl⟩, _⟩ := hψ
      obtain ⟨hbpi, hm, hd, hr, hcon⟩ := mem_cand hb
      exact ⟨b, hbpi, hm.symm, hd.symm, (contido_iff _ _).mp hr q hq,
        sat_de_resto hcon hg ((satB_iff r _).mp hsψ)⟩
  · exact absurd h (by simp)

/-- O juízo de `K(o)` inteiro: recusa se algum átomo é recusado. -/
def julga (pi : List Atomo) (γ : Escopo) : List Atomo → Option (List (Escopo × Obrig))
  | [] => some []
  | a :: k =>
    match julgaAtomo pi γ a, julga pi γ k with
    | some j, some l => some (j :: l)
    | _, _ => none

/-- Todo átomo de `K(o)` tem seu juízo na lista admitida. -/
theorem julga_cada {pi : List Atomo} {γ : Escopo} :
    ∀ {k : List Atomo} {l : List (Escopo × Obrig)}, julga pi γ k = some l →
      ∀ a ∈ k, ∃ j ∈ l, julgaAtomo pi γ a = some j
  | [], _, _, _, ha => absurd ha List.not_mem_nil
  | a₀ :: k, l, h, a, ha => by
    unfold julga at h
    split at h
    · rename_i j l' hj hl
      simp only [Option.some.injEq] at h
      subst h
      rcases List.mem_cons.mp ha with rfl | ha'
      · exact ⟨j, List.mem_cons_self, hj⟩
      · obtain ⟨j', hj', hja⟩ := julga_cada hl a ha'
        exact ⟨j', List.mem_cons_of_mem _ hj', hja⟩
    · exact absurd h (by simp)

/-- **Lema 3 sobre `K(o)` inteiro.** Juízo admitido e a requisição conferida em todas as
obrigações ⇒ toda instância de todo átomo de `K(o)` cai em Π. -/
theorem lema3_K {pi : List Atomo} {γ : Escopo} {k : List Atomo} {l : List (Escopo × Obrig)} {r : Req}
    (h : julga pi γ k = some l) (hc : ∀ j ∈ l, confere r j = true) :
    ∀ a ∈ k, ∀ q, a.recurso.den q → ∃ b ∈ pi, b.mem ⟨a.modo, a.dom, q, r⟩ := by
  intro a ha q hq
  obtain ⟨⟨g, o⟩, hj, hja⟩ := julga_cada h a ha
  exact lema3 hja (hc _ hj) hq

/-! ## Catálogo, resolução única e decisor -/

inductive Seg
  | lit (s : String)
  | var
  deriving DecidableEq, Repr

structure Op where
  id : String
  dom : String
  metodo : String
  cam : List Seg
  efeitos : List Atomo
  deriving DecidableEq, Repr

def casaSeg : Seg → String → Bool
  | .var, _ => true
  | .lit s, t => decide (s = t)

def casaCam (cam : List Seg) (q : List String) : Bool :=
  decide (cam.length = q.length) && (cam.zip q).all fun p => casaSeg p.1 p.2

def candidatas (k : List Op) (dom met : String) (q : List String) : List Op :=
  k.filter fun o => decide (o.dom = dom) && decide (o.metodo = met) && casaCam o.cam q

/-- Resolução única: exatamente uma operação casa; zero ou várias é recusa. -/
def resolve (k : List Op) (dom met : String) (q : List String) : Option Op :=
  match candidatas k dom met q with
  | [o] => some o
  | _ => none

theorem resolve_unica {k : List Op} {dom met : String} {q : List String} {o : Op}
    (h : resolve k dom met q = some o) :
    o ∈ k ∧ o.dom = dom ∧ o.metodo = met ∧ casaCam o.cam q = true ∧
      ∀ o' ∈ k, o'.dom = dom → o'.metodo = met → casaCam o'.cam q = true → o' = o := by
  unfold resolve at h
  split at h
  · rename_i o₀ hc
    simp only [Option.some.injEq] at h
    subst h
    have hmem : o₀ ∈ candidatas k dom met q := by rw [hc]; exact List.mem_singleton_self _
    simp only [candidatas, List.mem_filter, Bool.and_eq_true, decide_eq_true_eq] at hmem
    refine ⟨hmem.1, hmem.2.1.1, hmem.2.1.2, hmem.2.2, ?_⟩
    intro o' ho' hd hm hcam
    have : o' ∈ candidatas k dom met q := by
      simp only [candidatas, List.mem_filter, Bool.and_eq_true, decide_eq_true_eq]
      exact ⟨ho', ⟨hd, hm⟩, hcam⟩
    rw [hc] at this
    exact List.mem_singleton.mp this
  · exact absurd h (by simp)

/-- Um átomo de `K(o)` coberto por Π na requisição: `r ⊨ φ_a` e alguma testemunha. -/
def cobre (pi : List Atomo) (r : Req) (a : Atomo) : Bool :=
  satB r a.esc &&
    pi.any fun b => decide (b.modo = a.modo) && decide (b.dom = a.dom) && a.recurso.contido b.recurso && satB r b.esc

/-- O decisor: a operação única e todos os seus efeitos cobertos, ou recusa (`none`). -/
def decideReq (k : List Op) (pi : List Atomo) (dom met : String) (q : List String) (r : Req) :
    Option String :=
  match resolve k dom met q with
  | none => none
  | some o => if o.efeitos.all (cobre pi r) then some o.id else none

theorem cobre_correto {pi : List Atomo} {r : Req} {a : Atomo} (h : cobre pi r a = true) :
    sat r a.esc ∧ ∀ q, a.recurso.den q → ∃ b ∈ pi, b.mem ⟨a.modo, a.dom, q, r⟩ := by
  simp only [cobre, Bool.and_eq_true] at h
  refine ⟨(satB_iff r _).mp h.1, fun q hq => ?_⟩
  obtain ⟨b, hb, hx⟩ := List.any_eq_true.mp h.2
  simp only [Bool.and_eq_true, decide_eq_true_eq] at hx
  exact ⟨b, hb, hx.1.1.1.symm, hx.1.1.2.symm, (contido_iff _ _).mp hx.1.2 q hq, (satB_iff r _).mp hx.2⟩

/-- **Correção do decisor.** -/
theorem decide_correto {k : List Op} {pi : List Atomo} {dom met : String} {q : List String} {r : Req}
    {id : String} (h : decideReq k pi dom met q r = some id) :
    ∃ o, resolve k dom met q = some o ∧ o.id = id ∧
      ∀ a ∈ o.efeitos, sat r a.esc ∧ ∀ q', a.recurso.den q' → ∃ b ∈ pi, b.mem ⟨a.modo, a.dom, q', r⟩ := by
  unfold decideReq at h
  split at h
  · exact absurd h (by simp)
  · rename_i o ho
    split at h
    · rename_i hall
      simp only [Option.some.injEq] at h
      exact ⟨o, ho, h, fun a ha => cobre_correto (List.all_eq_true.mp hall a ha)⟩
    · exact absurd h (by simp)

/-- Uma requisição emitida: domínio, método, caminho, campos e Π dos rótulos de quem a emite. -/
structure Emissao where
  dom : String
  met : String
  q : List String
  r : Req
  pi : List Atomo

/-- **Composição.** `hmon` é a hipótese H-Mon (o monitor decide toda requisição emitida, com a
autoridade de quem a emite): premissa, não teorema. Sob ela, todo efeito declarado de toda
requisição emitida está em Π de quem a emitiu. -/
theorem confinamento (k : List Op) (emitidas : List Emissao)
    (hmon : ∀ e ∈ emitidas, ∃ id, decideReq k e.pi e.dom e.met e.q e.r = some id) :
    ∀ e ∈ emitidas, ∃ o, resolve k e.dom e.met e.q = some o ∧
      ∀ a ∈ o.efeitos, ∀ q', a.recurso.den q' → ∃ b ∈ e.pi, b.mem ⟨a.modo, a.dom, q', e.r⟩ := by
  intro e he
  obtain ⟨id, hid⟩ := hmon e he
  obtain ⟨o, ho, _, hcov⟩ := decide_correto hid
  exact ⟨o, ho, fun a ha => (hcov a ha).2⟩

/-! ## Utilidades para os casos diferenciais -/

/-- A requisição dada por uma lista de pares (a primeira ocorrência vale). -/
def reqDe (l : List (Campo × String)) : Req := fun c => (l.find? fun x => decide (x.1 = c)).map (·.2)

/-- O rótulo de cada átomo julgado: `D` descarregada, `Q` resíduo; `none` se algum é recusado. -/
def rotulos (pi : List Atomo) (γ : Escopo) (k : List Atomo) : Option (List Char) :=
  (julga pi γ k).map fun l => l.map fun x => match x.2 with
    | .descarregada => 'D'
    | .residual _ => 'Q'

end Aletheia.Cee

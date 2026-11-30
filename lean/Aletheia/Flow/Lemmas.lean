import Aletheia.Flow.Core

/-! # Lemas do Ciclo 2: reticulado, ambientes, projeção -/

namespace Aletheia.Flow

/-! ## Reticulado -/

namespace L
@[simp] theorem join_a (x y : L) : (x ⋓ y).a = max x.a y.a := rfl
@[simp] theorem join_b (x y : L) : (x ⋓ y).b = max x.b y.b := rfl
@[simp] theorem bot_a : L.bot.a = 0 := rfl
@[simp] theorem bot_b : L.bot.b = 0 := rfl
theorem le_refl (x : L) : le x x := ⟨Nat.le_refl _, Nat.le_refl _⟩
theorem le_trans {x y z : L} (h₁ : le x y) (h₂ : le y z) : le x z :=
  ⟨Nat.le_trans h₁.1 h₂.1, Nat.le_trans h₁.2 h₂.2⟩
theorem le_join_l (x y : L) : le x (x ⋓ y) := by simp [le]; omega
theorem le_join_r (x y : L) : le y (x ⋓ y) := by simp [le]; omega
theorem join_le {x y z : L} (h₁ : le x z) (h₂ : le y z) : le (x ⋓ y) z := by
  simp [le] at *; omega
theorem leb_iff {x y : L} : leb x y = true ↔ le x y := by simp [leb, le]
theorem join_bot (x : L) : x ⋓ bot = x := by cases x; simp [join, bot]
theorem le_joins {l : L} {ls : List L} (h : l ∈ ls) : le l (joins ls) := by
  induction ls with
  | nil => cases h
  | cons a as ih =>
    simp [joins] at *
    rcases h with rfl | h
    · exact le_join_l _ _
    · exact le_trans (ih h) (le_join_r _ _)
end L

theorem low_join (O : Obs) (x y : L) : low O (x ⋓ y) ↔ low O x ∧ low O y := by
  cases O <;> simp [low] <;> omega

theorem low_of_le {O : Obs} {x y : L} (h : L.le x y) (hy : low O y) : low O x := by
  cases O <;> simp [low, L.le] at * <;> omega

theorem low_bot (O : Obs) : low O L.bot := by cases O <;> simp [low]

theorem low_joins (O : Obs) (ls : List L) : low O (L.joins ls) ↔ ∀ l ∈ ls, low O l := by
  induction ls with
  | nil => simp [L.joins, low_bot]
  | cons a as ih => simp [L.joins, low_join, ih]

/-! ## Ambientes -/

/-- As duas execuções concordam em tudo o que o observador vê; ambas têm todas as variáveis. -/
def LowEq (O : Obs) (Γ : Ctx) (ρ₁ ρ₂ : Env) : Prop :=
  ∀ x l, Γ.lookup x = some l → ∃ v₁ v₂, ρ₁.lookup x = some v₁ ∧ ρ₂.lookup x = some v₂ ∧ (low O l → v₁ = v₂)

def Bound (Γ : Ctx) (ρ : Env) : Prop := ∀ x l, Γ.lookup x = some l → ∃ v, ρ.lookup x = some v

theorem lookup_cons {α : Type} (x y : String) (v : α) (ρ : List (String × α)) :
    (List.lookup x ((y, v) :: ρ)) = if x = y then some v else ρ.lookup x := by
  simp [List.lookup]
  split <;> simp_all

theorem LowEq.cons {O Γ ρ₁ ρ₂} (h : LowEq O Γ ρ₁ ρ₂) (x : String) (l : L) {v₁ v₂ : V}
    (hv : low O l → v₁ = v₂) : LowEq O ((x, l) :: Γ) ((x, v₁) :: ρ₁) ((x, v₂) :: ρ₂) := by
  intro y k hy
  rw [lookup_cons] at hy ⊢; rw [lookup_cons]
  split at hy
  · cases hy; exact ⟨_, _, by simp_all, by simp_all, hv⟩
  · next hne => simp only [hne, if_false]; exact h y k hy

theorem Bound.cons {Γ ρ} (h : Bound Γ ρ) (x : String) (l : L) (v : V) :
    Bound ((x, l) :: Γ) ((x, v) :: ρ) := by
  intro y k hy
  rw [lookup_cons] at hy; rw [lookup_cons]
  split at hy
  · simp_all
  · next hne => simp only [hne, if_false]; exact h y k hy

theorem LowEq.b₁ {O Γ ρ₁ ρ₂} (h : LowEq O Γ ρ₁ ρ₂) : Bound Γ ρ₁ := by
  intro x l hx; obtain ⟨v, _, h1, _⟩ := h x l hx; exact ⟨v, h1⟩
theorem LowEq.b₂ {O Γ ρ₁ ρ₂} (h : LowEq O Γ ρ₁ ρ₂) : Bound Γ ρ₂ := by
  intro x l hx; obtain ⟨_, v, _, h2, _⟩ := h x l hx; exact ⟨v, h2⟩

theorem At.ev_some {Γ ρ} (hb : Bound Γ ρ) {a : At} {l : L} (h : a.lab Γ = some l) :
    ∃ v, a.ev ρ = some v := by
  cases a with
  | var x => exact hb x l h
  | lit v => exact ⟨v, rfl⟩

theorem At.ev_low {O Γ ρ₁ ρ₂} (hl : LowEq O Γ ρ₁ ρ₂) {a : At} {l : L} (h : a.lab Γ = some l) :
    ∃ v₁ v₂, a.ev ρ₁ = some v₁ ∧ a.ev ρ₂ = some v₂ ∧ (low O l → v₁ = v₂) := by
  cases a with
  | var x => exact hl x l h
  | lit v => exact ⟨v, v, rfl, rfl, fun _ => rfl⟩

/-- Listas de valores relacionadas posição a posição pelos rótulos. -/
inductive Rel3 (O : Obs) : List L → List V → List V → Prop where
  | nil : Rel3 O [] [] []
  | cons {l ls v₁ vs₁ v₂ vs₂} : (low O l → v₁ = v₂) → Rel3 O ls vs₁ vs₂ →
      Rel3 O (l :: ls) (v₁ :: vs₁) (v₂ :: vs₂)

theorem Rel3.eq_of_low {O ls vs₁ vs₂} (h : Rel3 O ls vs₁ vs₂) (hl : low O (L.joins ls)) : vs₁ = vs₂ := by
  induction h with
  | nil => rfl
  | cons hv _ ih =>
    simp [L.joins, low_join] at hl
    rw [hv hl.1, ih hl.2]

theorem Rel3.len₁ {O ls vs₁ vs₂} (h : Rel3 O ls vs₁ vs₂) : vs₁.length = ls.length := by
  induction h <;> simp_all
theorem Rel3.len₂ {O ls vs₁ vs₂} (h : Rel3 O ls vs₁ vs₂) : vs₂.length = ls.length := by
  induction h <;> simp_all

theorem evAll_some {Γ ρ} (hb : Bound Γ ρ) {as : List At} {ls : List L} (h : labAll Γ as = some ls) :
    ∃ vs, evAll ρ as = some vs ∧ vs.length = ls.length := by
  induction as generalizing ls with
  | nil => simp [labAll] at h; subst h; exact ⟨[], rfl, rfl⟩
  | cons a as ih =>
    simp only [labAll, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨l, hl, ls', hls, rfl⟩ := h
    obtain ⟨v, hv⟩ := At.ev_some hb hl
    obtain ⟨vs, hvs, hlen⟩ := ih hls
    exact ⟨v :: vs, by simp [evAll, hv, hvs], by simp [hlen]⟩

theorem evAll_low {O Γ ρ₁ ρ₂} (hl : LowEq O Γ ρ₁ ρ₂) {as : List At} {ls : List L}
    (h : labAll Γ as = some ls) :
    ∃ vs₁ vs₂, evAll ρ₁ as = some vs₁ ∧ evAll ρ₂ as = some vs₂ ∧ Rel3 O ls vs₁ vs₂ := by
  induction as generalizing ls with
  | nil => simp [labAll] at h; subst h; exact ⟨[], [], rfl, rfl, .nil⟩
  | cons a as ih =>
    simp only [labAll, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨l, hla, ls', hls, rfl⟩ := h
    obtain ⟨v₁, v₂, h₁, h₂, hv⟩ := At.ev_low hl hla
    obtain ⟨vs₁, vs₂, e₁, e₂, hr⟩ := ih hls
    exact ⟨v₁ :: vs₁, v₂ :: vs₂, by simp [evAll, h₁, e₁], by simp [evAll, h₂, e₂], .cons hv hr⟩

/-! ## Projeção de traços -/

@[simp] theorem projT_nil (O P) : projT O P [] = [] := rfl
@[simp] theorem projT_append (O P) (a b : List Ev) : projT O P (a ++ b) = projT O P a ++ projT O P b := by
  simp [projT, List.filterMap_append]
@[simp] theorem projT_cons (O P) (e : Ev) (t : List Ev) :
    projT O P (e :: t) = (proj O P e).toList ++ projT O P t := by
  simp [projT, List.filterMap_cons]; split <;> simp_all
@[simp] theorem projOps_nil (O P) : projOps O P [] = [] := rfl
@[simp] theorem projOps_append (O P) (a b : List (String × List V)) :
    projOps O P (a ++ b) = projOps O P a ++ projOps O P b := by
  simp [projOps, List.filterMap_append]

theorem projT_compL (O : Obs) (P : Prog) (o : Orc) (ops : List (String × List V)) :
    projT O P (compL o P ops).1 = (projOps O P ops).reverse := by
  induction ops with
  | nil => rfl
  | cons op rest ih =>
    obtain ⟨t, args⟩ := op
    simp only [compL]
    split
    · next h => simp [projOps, List.filterMap_cons, h] at ih ⊢; exact ih
    · next c h =>
      split <;> simp [projOps, List.filterMap_cons, h] at ih ⊢ <;> rw [ih] <;>
        cases proj O P (.call c args) <;> simp

/-! ## Divergência numa decisão de endosso -/

def isEnd : SEv → Prop
  | .endorse _ => True
  | _ => False

/-- Os traços coincidem até uma decisão de endosso e divergem nela (só para o observador de
integridade: a decisão de endosso é o ponto em que a política auditada admite a entrada). -/
def EDiv (O : Obs) (t₁ t₂ : List SEv) : Prop :=
  O = .int ∧ ∃ p e₁ e₂ s₁ s₂, t₁ = p ++ e₁ :: s₁ ∧ t₂ = p ++ e₂ :: s₂ ∧ isEnd e₁ ∧ isEnd e₂ ∧ e₁ ≠ e₂

theorem EDiv.app {O t₁ t₂} (h : EDiv O t₁ t₂) (a b : List SEv) : EDiv O (t₁ ++ a) (t₂ ++ b) := by
  obtain ⟨hO, p, e₁, e₂, s₁, s₂, rfl, rfl, h₁, h₂, hne⟩ := h
  exact ⟨hO, p, e₁, e₂, s₁ ++ a, s₂ ++ b, by simp, by simp, h₁, h₂, hne⟩

theorem EDiv.pre {O t₁ t₂} (h : EDiv O t₁ t₂) (c : List SEv) : EDiv O (c ++ t₁) (c ++ t₂) := by
  obtain ⟨hO, p, e₁, e₂, s₁, s₂, rfl, rfl, h₁, h₂, hne⟩ := h
  exact ⟨hO, c ++ p, e₁, e₂, s₁, s₂, by simp, by simp, h₁, h₂, hne⟩

/-! ## Decisão 1: a falha do provedor só suprime

`Sup t₁ t₂`: os traços coincidem, ou divergem num par de decisões auditadas diferentes (`acc`/`exh`,
e daí em diante livres), ou um lado tem `err` onde o outro tem uma decisão `d`: o outro tem um bloco
`q` a mais, e depois os dois seguem relacionados por `Sup`. O bloco `q` é qualquer lista: sem
decisão depois do `err`, a cauda do lado que falhou é sufixo literal da do outro
(`Sup.err_suffix`); com decisões depois, o pareamento delas é existencial. -/

inductive Sup : List SEv → List SEv → Prop
  | nil : Sup [] []
  | cons (e : SEv) {s₁ s₂ : List SEv} : Sup s₁ s₂ → Sup (e :: s₁) (e :: s₂)
  | aud {d₁ d₂ : Dec} (s₁ s₂ : List SEv) : d₁ ≠ .err → d₂ ≠ .err → SEv.endorse d₁ ≠ SEv.endorse d₂ →
      Sup (.endorse d₁ :: s₁) (.endorse d₂ :: s₂)
  | errL {d : Dec} (q : List SEv) {s₁ s₂ : List SEv} : d ≠ .err → Sup s₁ s₂ →
      Sup (.endorse .err :: s₁) (.endorse d :: (q ++ s₂))
  | errR {d : Dec} (q : List SEv) {s₁ s₂ : List SEv} : d ≠ .err → Sup s₁ s₂ →
      Sup (.endorse d :: (q ++ s₁)) (.endorse .err :: s₂)

theorem Sup.refl : ∀ t : List SEv, Sup t t
  | [] => .nil
  | e :: t => .cons e (Sup.refl t)

theorem Sup.of_eq {t₁ t₂ : List SEv} (h : t₁ = t₂) : Sup t₁ t₂ := h ▸ Sup.refl _

theorem Sup.app {a b : List SEv} (h : Sup a b) {c d : List SEv} (h' : Sup c d) : Sup (a ++ c) (b ++ d) := by
  induction h with
  | nil => simpa using h'
  | cons e _ ih => exact .cons e ih
  | aud s₁ s₂ h₁ h₂ hne => exact .aud _ _ h₁ h₂ hne
  | errL q hd _ ih => simpa using Sup.errL q hd ih
  | errR q hd _ ih => simpa using Sup.errR q hd ih

theorem Sup.pre {a b : List SEv} (h : Sup a b) (c : List SEv) : Sup (c ++ a) (c ++ b) :=
  (Sup.refl c).app h

/-- A divergência numa decisão auditada, depois de um prefixo relacionado: o resto é livre. -/
def EDivS (t₁ t₂ : List SEv) : Prop :=
  ∃ p₁ p₂ d₁ d₂ s₁ s₂, Sup p₁ p₂ ∧ t₁ = p₁ ++ .endorse d₁ :: s₁ ∧ t₂ = p₂ ++ .endorse d₂ :: s₂ ∧
    d₁ ≠ .err ∧ d₂ ≠ .err ∧ SEv.endorse d₁ ≠ SEv.endorse d₂

theorem EDivS.app {t₁ t₂} (h : EDivS t₁ t₂) (a b : List SEv) : EDivS (t₁ ++ a) (t₂ ++ b) := by
  obtain ⟨p₁, p₂, d₁, d₂, s₁, s₂, hp, rfl, rfl, h₁, h₂, hne⟩ := h
  exact ⟨p₁, p₂, d₁, d₂, s₁ ++ a, s₂ ++ b, hp, by simp, by simp, h₁, h₂, hne⟩

theorem EDivS.pre {t₁ t₂} (h : EDivS t₁ t₂) {c₁ c₂ : List SEv} (hc : Sup c₁ c₂) :
    EDivS (c₁ ++ t₁) (c₂ ++ t₂) := by
  obtain ⟨p₁, p₂, d₁, d₂, s₁, s₂, hp, rfl, rfl, h₁, h₂, hne⟩ := h
  exact ⟨c₁ ++ p₁, c₂ ++ p₂, d₁, d₂, s₁, s₂, hc.app hp, by simp, by simp, h₁, h₂, hne⟩

theorem EDivS.sup {t₁ t₂} (h : EDivS t₁ t₂) : Sup t₁ t₂ := by
  obtain ⟨p₁, p₂, d₁, d₂, s₁, s₂, hp, rfl, rfl, h₁, h₂, hne⟩ := h
  exact hp.app (.aud _ _ h₁ h₂ hne)

/-- Um lado falhou com `err` no fim do traço; o outro tem uma decisão `d` no mesmo ponto e
continua (`q`). O lado que falhou não fez nada observável depois. -/
def PendS (t₁ t₂ : List SEv) : Prop :=
  ∃ p₁ p₂ d q, Sup p₁ p₂ ∧ t₁ = p₁ ++ [.endorse .err] ∧ t₂ = p₂ ++ .endorse d :: q ∧ d ≠ .err

theorem PendS.ext {t₁ t₂} (h : PendS t₁ t₂) (b : List SEv) : PendS t₁ (t₂ ++ b) := by
  obtain ⟨p₁, p₂, d, q, hp, rfl, rfl, hd⟩ := h
  exact ⟨p₁, p₂, d, q ++ b, hp, rfl, by simp, hd⟩

theorem PendS.pre {t₁ t₂} (h : PendS t₁ t₂) {c₁ c₂ : List SEv} (hc : Sup c₁ c₂) :
    PendS (c₁ ++ t₁) (c₂ ++ t₂) := by
  obtain ⟨p₁, p₂, d, q, hp, rfl, rfl, hd⟩ := h
  exact ⟨c₁ ++ p₁, c₂ ++ p₂, d, q, hc.app hp, by simp, by simp, hd⟩

/-- O lado que falhou se recupera (no `atomic`) sem nada observável: depois, os dois seguem
relacionados. -/
theorem PendS.close {t₁ t₂} (h : PendS t₁ t₂) {c₁ c₂ : List SEv} (hc : Sup c₁ c₂) :
    Sup (t₁ ++ c₁) (t₂ ++ c₂) := by
  obtain ⟨p₁, p₂, d, q, hp, rfl, rfl, hd⟩ := h
  simpa using hp.app (Sup.errL q hd hc)

/-- Uma falha pendente já é uma supressão. -/
theorem PendS.sup {t₁ t₂} (h : PendS t₁ t₂) : Sup t₁ t₂ := by
  simpa using h.close (c₁ := []) (c₂ := []) .nil

theorem PendS.closeR {t₁ t₂} (h : PendS t₁ t₂) {c₁ c₂ : List SEv} (hc : Sup c₂ c₁) :
    Sup (t₂ ++ c₂) (t₁ ++ c₁) := by
  obtain ⟨p₁, p₂, d, q, hp, rfl, rfl, hd⟩ := h
  have hp' : Sup p₂ p₁ := by
    clear hc hd q
    induction hp with
    | nil => exact .nil
    | cons e _ ih => exact .cons e ih
    | aud s₁ s₂ h₁ h₂ hne => exact .aud _ _ h₂ h₁ (Ne.symm hne)
    | errL q hd _ ih => exact .errR q hd ih
    | errR q hd _ ih => exact .errL q hd ih
  simpa using hp'.app (Sup.errR q hd hc)

theorem Sup.symm {a b : List SEv} (h : Sup a b) : Sup b a := by
  induction h with
  | nil => exact .nil
  | cons e _ ih => exact .cons e ih
  | aud s₁ s₂ h₁ h₂ hne => exact .aud _ _ h₂ h₁ (Ne.symm hne)
  | errL q hd _ ih => exact .errR q hd ih
  | errR q hd _ ih => exact .errL q hd ih

/-- `Sup` é mais forte que o teorema publicado: igualdade ou divergência numa decisão. -/
theorem Sup.eq_or_ediv {a b : List SEv} (h : Sup a b) : a = b ∨ EDiv .int a b := by
  induction h with
  | nil => exact .inl rfl
  | cons e _ ih =>
    rcases ih with rfl | hE
    · exact .inl rfl
    · exact .inr (by simpa using hE.pre [e])
  | aud s₁ s₂ _ _ hne => exact .inr ⟨rfl, [], _, _, s₁, s₂, rfl, rfl, trivial, trivial, hne⟩
  | errL q hd _ _ =>
    exact .inr ⟨rfl, [], _, _, _, _, rfl, rfl, trivial, trivial, fun h => hd (by cases h; rfl)⟩
  | errR q hd _ _ =>
    exact .inr ⟨rfl, [], _, _, _, _, rfl, rfl, trivial, trivial, fun h => hd (by cases h; rfl)⟩

/-- Sem decisões no traço (o observador de confidencialidade), `Sup` é igualdade. -/
theorem Sup.eq_of_noEnd {a b : List SEv} (h : Sup a b) (ha : ∀ e ∈ a, ¬ isEnd e)
    (hb : ∀ e ∈ b, ¬ isEnd e) : a = b := by
  induction h with
  | nil => rfl
  | cons e _ ih =>
    rw [ih (fun x hx => ha x (by simp [hx])) (fun x hx => hb x (by simp [hx]))]
  | aud => exact absurd (show isEnd (.endorse _) from trivial) (ha _ List.mem_cons_self)
  | errL => exact absurd (show isEnd (.endorse .err) from trivial) (ha _ List.mem_cons_self)
  | errR => exact absurd (show isEnd (.endorse .err) from trivial) (hb _ List.mem_cons_self)

theorem Sup.eq_of_noEnd_l {a b : List SEv} (h : Sup a b) (ha : ∀ e ∈ a, ¬ isEnd e) : a = b := by
  induction h with
  | nil => rfl
  | cons e _ ih => rw [ih (fun x hx => ha x (by simp [hx]))]
  | aud => exact absurd trivial (ha _ List.mem_cons_self)
  | errL => exact absurd trivial (ha _ List.mem_cons_self)
  | errR => exact absurd trivial (ha _ List.mem_cons_self)

/-- **"Só suprime", na forma literal.** Sem decisão depois do `err`, a cauda do lado que falhou é
sufixo da cauda do outro: ele não faz nada observável que o outro não faça. -/
theorem Sup.err_suffix {d : Dec} {s r : List SEv} (h : Sup (.endorse .err :: s) (.endorse d :: r))
    (hd : d ≠ .err) (hs : ∀ e ∈ s, ¬ isEnd e) : ∃ q, r = q ++ s := by
  generalize ha : (SEv.endorse .err :: s) = x at h
  generalize hb : (SEv.endorse d :: r) = y at h
  cases h with
  | nil => cases ha
  | cons e h' => cases ha; cases hb; exact (hd rfl).elim
  | aud _ _ h₁ => cases ha; exact absurd rfl h₁
  | errL q _ h' =>
    cases ha; cases hb
    exact ⟨q, by rw [h'.eq_of_noEnd_l hs]⟩
  | errR q hd' _ => cases ha; exact absurd rfl hd'

theorem projT_conf_noEnd (c : Nat) (P : Prog) (t : List Ev) : ∀ e ∈ projT (.conf c) P t, ¬ isEnd e := by
  intro e he
  simp only [projT, List.mem_filterMap] at he
  obtain ⟨ev, _, hev⟩ := he
  cases ev with
  | call t args =>
    simp only [proj] at hev
    split at hev
    · split at hev
      · cases hev; simp [isEnd]
      · cases hev
    · cases hev
  | endorse d => simp [proj] at hev
  | query t args | xfer t args =>
    simp only [proj] at hev
    split at hev
    · split at hev
      · cases hev; simp [isEnd]
      · cases hev
    · cases hev

end Aletheia.Flow

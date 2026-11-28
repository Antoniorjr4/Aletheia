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
  | .call _ _ => False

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

end Aletheia.Flow

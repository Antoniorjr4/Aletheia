import Aletheia.Flow.Core

/-!
# E2: de onde sai o encerramento pelo tratador

Um termo sem chamada com chave com tratador (`Ex.mab = false`) nunca termina em `.abort`. O
verificador usa o fato no `atomic`: só um corpo que pode encerrar o evento faz a saída do `atomic`
depender da sonda.
-/

namespace Aletheia.Flow

theorem seq_abort {o : Out} {k : V → Out} {w : V} (h : (o.seq k).r = .abort w) :
    o.r = .abort w ∨ ∃ v, o.r = .norm v ∧ (k v).r = .abort w := by
  unfold Out.seq at h
  split at h
  · next v hv => exact .inr ⟨v, hv, h⟩
  · next r hr => exact .inl h

theorem forL_no_abort {ev : Env → Ex → Out} {ρ x b} (hb : ∀ v w, (ev ((x, v) :: ρ) b).r ≠ .abort w) :
    ∀ vs w, (forL ev ρ x b vs).r ≠ .abort w := by
  intro vs
  induction vs with
  | nil => intro w h; cases h
  | cons v vs ih =>
    intro w h
    simp only [forL] at h
    rcases seq_abort h with h | ⟨_, _, h⟩
    · exact hb v w h
    · exact ih w h

theorem quantL_no_abort {ev : Env → Ex → Out} {ρ q x b} (hb : ∀ v w, (ev ((x, v) :: ρ) b).r ≠ .abort w) :
    ∀ vs acc w, (quantL ev ρ q x b vs acc).r ≠ .abort w := by
  intro vs
  induction vs with
  | nil => intro acc w h; cases h
  | cons v vs ih =>
    intro acc w h
    simp only [quantL] at h
    rcases seq_abort h with h | ⟨r, _, h⟩
    · exact hb v w h
    · revert h; split <;> first | (intro h; cases h) | exact ih _ w

theorem awaitL_no_abort {ev : Env → Ex → Out} {ρ c} (hb : ∀ w, (ev ρ c).r ≠ .abort w) :
    ∀ k w, (awaitL ev ρ c k).r ≠ .abort w := by
  intro k
  induction k with
  | zero => intro w h; cases h
  | succ k ih =>
    intro w h
    simp only [awaitL] at h
    rcases seq_abort h with h | ⟨r, _, h⟩
    · exact hb w h
    · revert h; split <;> first | (intro h; cases h) | exact ih w

theorem unkOut_none_no_abort (o : Orc) (t : String) (vs : List V) (pv : Nat) (reg) (w : V) :
    (unkOut o t vs pv none reg).r ≠ .abort w := by
  simp [unkOut]

theorem afterFail_abort {o P ev ρ m ob rc hf fx fb hc cx cb w}
    (h : (afterFail o P ev ρ m ob rc hf fx fb hc cx cb).r = .abort w) :
    (hf = true ∧ (ev ((fx, m) :: ρ) fb).r = .abort w) ∨
      (hc = true ∧ ∃ bad, (ev ((cx, .list bad) :: ρ) cb).r = .abort w) := by
  simp only [afterFail] at h
  split at h
  · cases h
  · split at h
    · split at h
      · next hhf => exact .inl ⟨hhf, h⟩
      · cases h
    · split at h
      · next hhc => exact .inr ⟨hhc, _, h⟩
      · cases h

/-! ## O desfecho de `TimeoutUnknown` -/

theorem reconL_ev (o : Orc) (t : String) (vs : List V) (e : Ev) :
    ∀ n k, ∀ x ∈ (reconL o t vs e n k).1, x = e := by
  intro n
  induction n with
  | zero => intro k x hx; cases hx
  | succ n ih =>
    intro k x hx
    simp only [reconL] at hx
    split at hx
    · simp only [List.mem_cons] at hx
      rcases hx with rfl | hx
      · rfl
      · exact ih _ x hx
    · simp at hx; exact hx

theorem reconL_some (o : Orc) (t : String) (vs : List V) (e : Ev) :
    ∀ n k, (reconL o t vs e n k).2 ≠ some .unknown := by
  intro n
  induction n with
  | zero => intro k h; cases h
  | succ n ih =>
    intro k h
    simp only [reconL] at h
    split at h
    · exact ih _ h
    · next s hs => simp only [Option.some.injEq] at h; exact hs h

/-- Os eventos de `TimeoutUnknown`: a chamada, os reenvios ou consultas, a transferência. -/
theorem unkOut_tr (o : Orc) (t : String) (vs : List V) (pv : Nat) (h : Option (Nat × V)) (reg) :
    ∀ x ∈ (unkOut o t vs pv h reg).tr, x = .call t vs ∨ x = .query t vs ∨ x = .xfer t vs := by
  have hr : ∀ fuel, ∀ x ∈ (if pv = 2 then (([] : List Ev), (none : Option St)) else
      reconL o t vs (if pv = 0 then .call t vs else .query t vs) fuel 1).1,
      x = .call t vs ∨ x = .query t vs := by
    intro fuel x hx
    split at hx
    · cases hx
    · have := reconL_ev o t vs _ fuel 1 x hx
      split at this
      · exact .inl this
      · exact .inr this
  intro x hx
  unfold unkOut at hx
  split at hx
  · simp at hx; exact .inl hx
  · next fuel w =>
    simp only at hx
    split at hx <;> simp only [List.mem_cons, List.mem_append, List.mem_singleton, List.not_mem_nil,
      or_false, or_assoc] at hx
    all_goals first
      | exact hx.elim .inl (fun h => (hr fuel x h).elim .inl (fun h => .inr (.inl h)))
      | exact hx.elim .inl (fun h => h.elim (fun h => (hr fuel x h).elim .inl (fun h => .inr (.inl h)))
          (fun h => .inr (.inr h)))

theorem unkOut_ops (o : Orc) (t : String) (vs : List V) (pv : Nat) (h : Option (Nat × V)) (reg) :
    (unkOut o t vs pv h reg).ops = reg ∨ (unkOut o t vs pv h reg).ops = [] := by
  unfold unkOut
  split
  · exact .inl rfl
  · simp only; split <;> first | exact .inl rfl | exact .inr rfl

theorem unkOut_ret (o : Orc) (t : String) (vs : List V) (pv : Nat) (h : Option (Nat × V)) (reg) (v : V) :
    (unkOut o t vs pv h reg).r ≠ .ret v := by
  unfold unkOut
  split
  · intro h; cases h
  · simp only; split <;> intro h <;> cases h

theorem unkOut_abort (o : Orc) (t : String) (vs : List V) (pv : Nat) (h : Option (Nat × V)) (reg) (w : V)
    (ha : (unkOut o t vs pv h reg).r = .abort w) : h.isSome = true := by
  cases h with
  | none => exact absurd ha (unkOut_none_no_abort o t vs pv reg w)
  | some _ => rfl

/-- **Sem chamada com chave com tratador, sem encerramento pelo tratador.** -/
theorem eval_no_abort (o : Orc) (P : Prog) : ∀ (n : Nat) (ρ : Env) (e : Ex) (w : V),
    e.mab = false → (eval o P n ρ e).r ≠ .abort w := by
  intro n
  induction n with
  | zero => intro _ _ _ _ h; cases h
  | succ n ih =>
    intro ρ e w hm h
    cases e with
    | atom a => simp only [eval] at h; split at h <;> cases h
    | let_ x e b =>
      simp only [Ex.mab, Bool.or_eq_false_iff] at hm
      simp only [eval] at h
      rcases seq_abort h with h | ⟨_, _, h⟩
      · exact ih _ _ _ hm.1 h
      · exact ih _ _ _ hm.2 h
    | prim op as => simp only [eval] at h; split at h <;> (try split at h) <;> cases h
    | call t as =>
      simp only [eval] at h
      split at h
      · split at h
        · split at h
          · split at h <;> cases h
          · cases h
        · cases h
      · cases h
    | ite c t f =>
      simp only [Ex.mab, Bool.or_eq_false_iff] at hm
      simp only [eval] at h
      split at h
      · exact ih _ _ _ hm.1 h
      · exact ih _ _ _ hm.2 h
      · cases h
    | ret a => simp only [eval] at h; split at h <;> cases h
    | infer m as => simp only [eval] at h; split at h <;> cases h
    | sample d =>
      simp only [eval] at h
      split at h
      · split at h <;> cases h
      · cases h
    | refine x xd d pol k els body =>
      simp only [Ex.mab, Bool.or_eq_false_iff] at hm
      simp only [eval] at h
      split at h
      · split at h
        · cases h
        · exact ih _ _ _ hm.2 h
        · rcases seq_abort h with h | ⟨_, _, h⟩
          · exact ih _ _ _ hm.1 h
          · exact ih _ _ _ hm.2 h
      · cases h
    | atomic rc body hf fx fb hc cx cb =>
      simp only [Ex.mab, Bool.or_eq_false_iff] at hm
      obtain ⟨⟨hmb, hmf⟩, hmc⟩ := hm
      simp only [eval] at h
      split at h
      · cases h
      · cases h
      · cases h
      · rcases afterFail_abort h with ⟨_, h⟩ | ⟨_, _, h⟩
        · exact ih _ _ _ hmf h
        · exact ih _ _ _ hmc h
      · next hb => exact ih _ _ _ hmb hb
    | await s c =>
      simp only [Ex.mab] at hm
      simp only [eval] at h
      exact awaitL_no_abort (fun w => ih _ _ w hm) _ _ h
    | for_ y xs b =>
      simp only [Ex.mab] at hm
      simp only [eval] at h
      split at h
      · exact forL_no_abort (fun v w => ih _ _ w hm) _ _ h
      · cases h
    | quant q y xs b =>
      simp only [Ex.mab] at hm
      simp only [eval] at h
      split at h
      · exact quantL_no_abort (fun v w => ih _ _ w hm) _ _ _ h
      · cases h
    | kcall t as pv hh =>
      simp only [Ex.mab, Option.isSome_eq_false_iff, Option.isNone_iff_eq_none] at hm
      subst hm
      simp only [eval] at h
      split at h
      · split at h
        · split at h
          · exact unkOut_none_no_abort o t _ pv _ w h
          · split at h
            · split at h <;> cases h
            · cases h
        · cases h
      · cases h

end Aletheia.Flow

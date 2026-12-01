import Aletheia.Flow.NISupAtomicL

/-! # Decisão 1: `ni_atomic_D` em arquivo próprio

O corpo divergiu. Em arquivo próprio por memória (E2); os arquivos do `atomic` se importam em cadeia para que
o `lake` não os compile ao mesmo tempo. -/

namespace Aletheia.Flow.S

set_option maxHeartbeats 4000000 in
theorem ni_atomic_D (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (rc body : Ex) (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex)
    (hN : atomicNoRet (.atomic rc body hf fx fb hc cx cb) = true)
    (h : chk P capt Γ κ (.atomic rc body hf fx fb hc cx cb) = some r) (hlow : LowEq O Γ ρ₁ ρ₂)
    (hcaseD : ∀ rb, chk P true Γ κ body = some rb → Div O P rb (eval o P n ρ₁ body) (eval o P n ρ₂ body)) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.atomic rc body hf fx fb hc cx cb)) (eval o P (n + 1) ρ₂ (.atomic rc body hf fx fb hc cx cb)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [atomicNoRet, Bool.and_eq_true] at hN
  obtain ⟨⟨⟨⟨hRb, hNrc⟩, hNb⟩, hNfb⟩, hNcb⟩ := hN
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨rb, hbody, h⟩ := h
  split at h
  · next hall =>
    simp only [Option.bind_eq_some_iff, Option.some.injEq] at h
    obtain ⟨rp, hp, h⟩ := h
    split at h
    case isFalse => cases h
    simp only [Option.bind_eq_some_iff, Option.some.injEq] at h
    obtain ⟨rf, hrf, rcf, hrcf, rfl⟩ := h
    -- E2: com `atomicNoRet`, o corpo não encerra pelo tratador
    have hmb : body.mab = false := noRet_mab body hRb
    have nab₁ : ∀ w, (eval o P n ρ₁ body).r ≠ .abort w := fun w => eval_no_abort o P n ρ₁ body w hmb
    have nab₂ : ∀ w, (eval o P n ρ₂ body).r ≠ .abort w := fun w => eval_no_abort o P n ρ₂ body w hmb
    have _ := nab₁
    have _ := nab₂
    rw [if_neg (by rw [hmb]; exact Bool.false_ne_true), L.join_bot]
    have hall' : ∀ e ∈ rb.cs, siteOk (κ ⋓ rb.x.dec) e.1 e.2.1 = true := fun e he => by
      have := List.all_eq_true.mp hall e he; simpa using this
    have hkck : L.le (κ ⋓ rb.x.dec) (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs) := by
      simp [L.le]; omega
    have hcsW := (chk_cs P _ _ _ _ _ hrf).app (chk_cs P _ _ _ _ _ hrcf)
    -- a cauda do ramo de falha, sob o contexto da decisão de recuperação
    have tail : ∀ (ρ : Env) (m : V) (ob : Out), Bound Γ ρ → ∃ t : Out,
        afterFail o P (eval o P n) ρ m ob rc hf fx fb hc cx cb =
          ⟨t.r, ob.tr ++ (compL o P ob.ops).1 ++ (eval o P n ρ rc).tr ++ t.tr, t.ops⟩ ∧
        C1 O P (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)
          ⟨rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret, rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓
            (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)⟩ (rf.cs ++ rcf.cs) t := by
      intro ρ m ob hb
      obtain ⟨t, ht, hk⟩ := afterFail_shape o P (eval o P n) ρ m ob rc hf fx fb hc cx cb
      refine ⟨t, ht, ?_⟩
      rcases hk with rfl | ⟨bad, rfl⟩ | ⟨htr, hops, hr⟩
      · exact (conf _ _ _ _ _ _ hrf (hb.cons fx _ m)).weak (by simp [L.le]; omega)
          (by simp [L.le]; omega) (fun e he => List.mem_append_left _ he)
      · exact (conf _ _ _ _ _ _ hrcf (hb.cons cx _ _)).weak (by simp [L.le]; omega)
          (by simp [L.le]; omega) (fun e he => List.mem_append_right _ he)
      · refine ⟨fun _ => by rw [htr]; rfl, fun v hv => ?_, fun _ _ => L.le_join_r _ _,
          by rw [hops]; exact OpsIn.nil _ _, fun v hv => ?_⟩
        · rcases hr with h' | ⟨m', h'⟩ <;> rw [h'] at hv <;> cases hv
        · rcases hr with h' | ⟨m', h'⟩ <;> rw [h'] at hv <;> cases hv
    have pq : ∀ (ρ : Env) (ob : Out), Bound Γ ρ → OpsIn P rb.cs ob.ops → ¬ low O (κ ⋓ rb.x.dec) →
        projT O P (compL o P ob.ops).1 = [] ∧ projT O P (eval o P n ρ rc).tr = [] := by
      intro ρ ob hb hin hk
      exact ⟨by rw [projT_compL, projOps_quiet_site hin hall' hk]; rfl,
        (conf _ _ _ _ _ _ hp hb).quiet hk⟩
    have cB₁ := conf _ _ _ _ _ _ hbody hlow.b₁
    have cB₂ := conf _ _ _ _ _ _ hbody hlow.b₂
    have hWl : ∀ y, L.le (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)
        (y ⋓ (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)) := fun _ => L.le_join_r _ _
    -- um lado falhou com a decisão não visível: a cauda dele é silenciosa
    have side : ∀ {ρ : Env} {m : V} {ob : Out}, Bound Γ ρ → OpsIn P rb.cs ob.ops →
        ¬ low O (κ ⋓ rb.x.dec) → ∃ t : Out,
        afterFail o P (eval o P n) ρ m ob rc hf fx fb hc cx cb =
          ⟨t.r, ob.tr ++ (compL o P ob.ops).1 ++ (eval o P n ρ rc).tr ++ t.tr, t.ops⟩ ∧
        projT O P (ob.tr ++ (compL o P ob.ops).1 ++ (eval o P n ρ rc).tr ++ t.tr) = projT O P ob.tr ∧
        C1 O P (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)
          ⟨rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret, rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓
            (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)⟩ (rf.cs ++ rcf.cs) t := by
      intro ρ m ob hb hin hk
      obtain ⟨t, ht, ct⟩ := tail ρ m ob hb
      obtain ⟨q1, q2⟩ := pq ρ ob hb hin hk
      exact ⟨t, ht, by simp [q1, q2, ct.quiet (not_low_up hkck hk)], ct⟩
    have hcase := hcaseD rb hbody
    have hE := hcase
    rcases hE with ⟨hO, hS⟩ | hP | hP
    · obtain ⟨s₁, e₁⟩ := eval_atomic_tr o P n ρ₁ rc body hf fx fb hc cx cb
      obtain ⟨s₂, e₂⟩ := eval_atomic_tr o P n ρ₂ rc body hf fx fb hc cx cb
      exact .inr (.inl (.inl ⟨hO, by rw [e₁, e₂, projT_append, projT_append]; exact hS.app _ _⟩))
    · -- falha do provedor pendente no corpo, do lado 1: o `atomic` a fecha
      have hk : ¬ low O (κ ⋓ rb.x.dec) := not_low_up (L.le_trans (X.dec_fail _) (L.le_join_r _ _)) hP.hi
      have hsup := hP.tr.sup
      have hf₁ := hP.fail
      simp only [eval]
      cases e₁ : (eval o P n ρ₁ body).r with
      | norm _ => rw [e₁] at hf₁; exact hf₁.elim
      | abort _ => rw [e₁] at hf₁; exact hf₁.elim
      | ret _ => rw [e₁] at hf₁; exact hf₁.elim
      | oof => rw [e₁] at hf₁; exact hf₁.elim
      | fail m₁ =>
        cases e₂ : (eval o P n ρ₂ body).r with
        | oof => exact .inr (.inr (.inr (.inr rfl)))
        | abort w₂ => exact absurd e₂ (nab₂ w₂)
        | ret v₂ => exact absurd e₂ (eval_NR o P n ρ₂ body hRb v₂)
        | norm v₂ =>
            have hkr := not_low_up hkck hk
            obtain ⟨t, ht, hq, ct⟩ := side (m := m₁) hlow.b₁ cB₁.opsin hk
            dsimp only; rw [ht]
            refine .inl ⟨by rw [hq]; exact hsup, fun hd => absurd (low_of_le
              (by simp [X.dec, L.le]; omega) hd) hkr, fun hl => ?_, ?_⟩
            · simp [ops_nil ct.opsin hcsW hkr hl]
            · cases et : t.r with
              | norm _ => exact fun hl => absurd (low_of_le (hWl _) hl) hkr
              | ret w => exact not_low_up (ct.dret w et) hkr
              | fail _ => exact fun hl => absurd (low_of_le (ct.dfail _ et) hl) hkr
              | oof => trivial
              | abort w => exact not_low_up (ct.dab w et) hkr
        | fail m₂ =>
            obtain ⟨t₁, ht₁, ct₁⟩ := tail ρ₁ m₁ _ hlow.b₁
            obtain ⟨t₂, ht₂, ct₂⟩ := tail ρ₂ m₂ _ hlow.b₂
            have hkr := not_low_up hkck hk
            obtain ⟨q1₁, q2₁⟩ := pq ρ₁ _ hlow.b₁ cB₁.opsin hk
            obtain ⟨q1₂, q2₂⟩ := pq ρ₂ _ hlow.b₂ cB₂.opsin hk
            dsimp only; rw [ht₁, ht₂]
            have hpre : Sup (projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
                (eval o P n ρ₁ rc).tr)) (projT O P ((eval o P n ρ₂ body).tr ++
                (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr)) := by
              simp only [projT_append, q1₁, q2₁, q1₂, q2₂, List.append_nil]; exact hsup
            exact Agree.prefixS hpre (Agree.quiet ct₁ ct₂ hcsW hkr
              (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkr))
    · -- o simétrico: a falha pendente é do lado 2
      have hk : ¬ low O (κ ⋓ rb.x.dec) := not_low_up (L.le_trans (X.dec_fail _) (L.le_join_r _ _)) hP.hi
      have hsup := hP.tr.sup.symm
      have hf₂ := hP.fail
      simp only [eval]
      cases e₂ : (eval o P n ρ₂ body).r with
      | norm _ => rw [e₂] at hf₂; exact hf₂.elim
      | abort _ => rw [e₂] at hf₂; exact hf₂.elim
      | ret _ => rw [e₂] at hf₂; exact hf₂.elim
      | oof => rw [e₂] at hf₂; exact hf₂.elim
      | fail m₂ =>
        cases e₁ : (eval o P n ρ₁ body).r with
        | oof => exact .inr (.inr (.inr (.inl rfl)))
        | abort w₁ => exact absurd e₁ (nab₁ w₁)
        | ret v₁ => exact absurd e₁ (eval_NR o P n ρ₁ body hRb v₁)
        | norm v₁ =>
            have hkr := not_low_up hkck hk
            obtain ⟨t, ht, hq, ct⟩ := side (m := m₂) hlow.b₂ cB₂.opsin hk
            dsimp only; rw [ht]
            refine .inl ⟨by rw [hq]; exact hsup, fun hd => absurd (low_of_le
              (by simp [X.dec, L.le]; omega) hd) hkr, fun hl => ?_, ?_⟩
            · simp [ops_nil ct.opsin hcsW hkr hl]
            · cases et : t.r with
              | norm _ => exact fun hl => absurd (low_of_le (hWl _) hl) hkr
              | ret w => exact not_low_up (ct.dret w et) hkr
              | fail _ => exact fun hl => absurd (low_of_le (ct.dfail _ et) hl) hkr
              | oof => trivial
              | abort w => exact not_low_up (ct.dab w et) hkr
        | fail m₁ =>
            obtain ⟨t₁, ht₁, ct₁⟩ := tail ρ₁ m₁ _ hlow.b₁
            obtain ⟨t₂, ht₂, ct₂⟩ := tail ρ₂ m₂ _ hlow.b₂
            have hkr := not_low_up hkck hk
            obtain ⟨q1₁, q2₁⟩ := pq ρ₁ _ hlow.b₁ cB₁.opsin hk
            obtain ⟨q1₂, q2₂⟩ := pq ρ₂ _ hlow.b₂ cB₂.opsin hk
            dsimp only; rw [ht₁, ht₂]
            have hpre : Sup (projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
                (eval o P n ρ₁ rc).tr)) (projT O P ((eval o P n ρ₂ body).tr ++
                (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr)) := by
              simp only [projT_append, q1₁, q2₁, q1₂, q2₂, List.append_nil]; exact hsup
            exact Agree.prefixS hpre (Agree.quiet ct₁ ct₂ hcsW hkr
              (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkr))
  · cases h

end Aletheia.Flow.S

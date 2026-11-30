import Aletheia.Flow.NIAtomicR

/-! # Ciclo 2: não-interferência no `atomic`, corpo do lado 1 em `F`

Em arquivo próprio por memória: o `atomic` com o encerramento pelo tratador (E2) não cabe num
processo só. Os quatro arquivos se importam em cadeia para que o `lake` não os compile ao mesmo
tempo (cada um usa perto de 6 GB). -/

namespace Aletheia.Flow

set_option maxHeartbeats 4000000 in
/-- `ni_atomic`, um desfecho do corpo do lado 1 (partido por memória, E2). -/
theorem ni_atomic_F (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ → Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (rc body : Ex) (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex)
    (h : chk P capt Γ κ (.atomic rc body hf fx fb hc cx cb) = some r) (hlow : LowEq O Γ ρ₁ ρ₂)
    (rb₀ : Res) (hb₀ : chk P true Γ κ body = some rb₀)
    (hL : Lock O P rb₀ (eval o P n ρ₁ body) (eval o P n ρ₂ body))
    (m₁ : V) (e₁ : (eval o P n ρ₁ body).r = .fail m₁) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.atomic rc body hf fx fb hc cx cb)) (eval o P (n + 1) ρ₂ (.atomic rc body hf fx fb hc cx cb)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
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
    -- E2: o corpo só encerra pelo tratador se pode (`Ex.mab`); aí a saída depende de `kr`
    have hmabI : ∀ w ρ, (eval o P n ρ body).r = .abort w →
        L.le (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)
          (if body.mab = true then κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs else L.bot) := by
      intro w ρ hw
      have hm : body.mab = true := by
        cases hm : body.mab
        · exact absurd hw (eval_no_abort o P n ρ body w hm)
        · rfl
      rw [if_pos hm]; exact L.le_refl _
    generalize (if body.mab = true then κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs else L.bot) = I
      at hmabI ⊢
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
          ⟨rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓ I, rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓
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
          ⟨rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓ I, rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓
            (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)⟩ (rf.cs ++ rcf.cs) t := by
      intro ρ m ob hb hin hk
      obtain ⟨t, ht, ct⟩ := tail ρ m ob hb
      obtain ⟨q1, q2⟩ := pq ρ ob hb hin hk
      exact ⟨t, ht, by simp [q1, q2, ct.quiet (not_low_up hkck hk)], ct⟩
    -- E2: a cauda de um encerramento pelo tratador no corpo
    have tailA : ∀ (ρ : Env) (w : V) (ob : Out), Bound Γ ρ → L.le (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs) I → ∃ t : Out,
        afterAbort o P (eval o P n) ρ w ob rc hc cx cb =
          ⟨t.r, ob.tr ++ (compL o P ob.ops).1 ++ (eval o P n ρ rc).tr ++ t.tr, t.ops⟩ ∧
        C1 O P (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)
          ⟨rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓ I, rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓
            (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)⟩ (rf.cs ++ rcf.cs) t := by
      intro ρ w ob hb hI
      obtain ⟨t, ht, hk⟩ := afterAbort_shape o P (eval o P n) ρ w ob rc hc cx cb
      refine ⟨t, ht, ?_⟩
      rcases hk with ⟨bad, rfl⟩ | ⟨htr, hops, hr⟩
      · exact (conf _ _ _ _ _ _ hrcf (hb.cons cx _ _)).weak (by simp [L.le]; omega)
          (by simp [L.le]; omega) (fun e he => List.mem_append_right _ he)
      · refine ⟨fun _ => by rw [htr]; rfl, fun v hv => ?_, fun _ _ => L.le_join_r _ _,
          by rw [hops]; exact OpsIn.nil _ _, fun _ _ => L.le_trans hI (L.le_join_r _ _)⟩
        rcases hr with h' | h' | ⟨m', h'⟩ <;> rw [h'] at hv <;> cases hv
    have sideA : ∀ {ρ : Env} {w : V} {ob : Out}, Bound Γ ρ → OpsIn P rb.cs ob.ops →
        ¬ low O (κ ⋓ rb.x.dec) → L.le (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs) I → ∃ t : Out,
        afterAbort o P (eval o P n) ρ w ob rc hc cx cb =
          ⟨t.r, ob.tr ++ (compL o P ob.ops).1 ++ (eval o P n ρ rc).tr ++ t.tr, t.ops⟩ ∧
        projT O P (ob.tr ++ (compL o P ob.ops).1 ++ (eval o P n ρ rc).tr ++ t.tr) = projT O P ob.tr ∧
        C1 O P (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)
          ⟨rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓ I, rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓
            (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)⟩ (rf.cs ++ rcf.cs) t := by
      intro ρ w ob hb hin hk hI
      obtain ⟨t, ht, ct⟩ := tailA ρ w ob hb hI
      obtain ⟨q1, q2⟩ := pq ρ ob hb hin hk
      exact ⟨t, ht, by simp [q1, q2, ct.quiet (not_low_up hkck hk)], ct⟩
    have hrb : rb = rb₀ := Option.some.inj (hbody.symm.trans hb₀)
    subst hrb
    obtain ⟨htr, hpo, hop, hrel⟩ := hL
    simp only [eval]
    rw [e₁]
    cases e₂ : (eval o P n ρ₂ body).r with
    | oof => exact .inr (.inr (.inr (.inr rfl)))
    | norm v₂ =>
      simp only [RelR, e₁, e₂] at hrel
      have hk : ¬ low O (κ ⋓ rb.x.dec) :=
        not_low_up (L.le_trans (X.dec_fail _) (L.le_join_r _ _)) hrel
      have hkr := not_low_up hkck hk
      obtain ⟨t, ht, hq, ct⟩ := side (m := m₁) hlow.b₁ cB₁.opsin hk
      dsimp only; rw [ht]
      refine .inl ⟨by rw [hq]; exact htr, fun hd => absurd (low_of_le
        (by simp [X.dec, L.le]; omega) hd) hkr, fun hl => ?_, ?_⟩
      · simp [ops_nil ct.opsin hcsW hkr hl]
      · cases et : t.r with
        | norm _ => exact fun hl => absurd (low_of_le (hWl _) hl) hkr
        | ret w => exact not_low_up (ct.dret w et) hkr
        | fail _ => exact fun hl => absurd (low_of_le (ct.dfail _ et) hl) hkr
        | oof => trivial
        | abort w => exact not_low_up (ct.dab w et) hkr
    | ret v₂ =>
      simp only [RelR, e₁, e₂] at hrel
      have hk : ¬ low O (κ ⋓ rb.x.dec) :=
        not_low_up (L.le_trans (X.dec_ret _) (L.le_join_r _ _)) hrel
      have hkr := not_low_up hkck hk
      have hW : ¬ low O (rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓ I) :=
        not_low_up (by simp [L.le]; omega) hrel
      obtain ⟨t, ht, hq, ct⟩ := side (m := m₁) hlow.b₁ cB₁.opsin hk
      dsimp only; rw [ht]
      refine .inl ⟨by rw [hq]; exact htr, fun hd => absurd (low_of_le
        (by simp [X.dec, L.le]; omega) hd) hkr, fun hl => ?_, ?_⟩
      · simp [ops_nil ct.opsin hcsW hkr hl]
      · cases et : t.r with
        | norm _ => exact hW
        | ret w => trivial
        | fail _ => exact hW
        | oof => trivial
        | abort w => exact hW
    | fail m₂ =>
      simp only [RelR, e₁, e₂] at hrel
      obtain ⟨t₁, ht₁, ct₁⟩ := tail ρ₁ m₁ _ hlow.b₁
      obtain ⟨t₂, ht₂, ct₂⟩ := tail ρ₂ m₂ _ hlow.b₂
      by_cases hk : low O (κ ⋓ rb.x.dec)
      · have hdl : low O rb.x.dec := ((low_join _ _ _).mp hk).2
        have hcl : projT O P (compL o P (eval o P n ρ₁ body).ops).1 =
            projT O P (compL o P (eval o P n ρ₂ body).ops).1 := by
          rw [projT_compL, projT_compL, hpo hdl]
        rcases ih _ _ _ _ _ _ _ hp hlow with ⟨htrp, _, _, hrelp⟩ | hEp | ⟨hcp, _⟩ | hop'
        · have hpre : projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
              (eval o P n ρ₁ rc).tr) = projT O P ((eval o P n ρ₂ body).tr ++
              (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr) := by
            simp only [projT_append]; rw [htr, hcl, htrp]
          by_cases hp₁ : (eval o P n ρ₁ rc).r = .oof
          · exact .inr (.inr (.inr (.inl (afterFail_oof hp₁))))
          by_cases hp₂ : (eval o P n ρ₂ rc).r = .oof
          · exact .inr (.inr (.inr (.inr (afterFail_oof hp₂))))
          by_cases hkr : low O (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)
          · have hkr1 := (low_join _ _ _).mp hkr
            have hkr2 := (low_join _ _ _).mp hkr1.1
            have hkr3 := (low_join _ _ _).mp hkr2.1
            obtain ⟨po, pk, pb⟩ := probe_same hrelp hkr3.2 hkr2.2 hp₁ hp₂
            have hops := hop hkr1.2
            have hm : m₁ = m₂ := hrel (low_of_le (X.dec_fail _) hdl)
            subst hm
            rcases afterFail_lock (o := o) (P := P) (m₁ := m₁) (m₂ := m₁) (hf := hf) (fx := fx)
                (fb := fb) (hc := hc) (cx := cx) (cb := cb) hops po pk pb with
              hoo | ⟨a₁, a₂⟩ | ⟨a₁, a₂⟩ | ⟨bad, a₁, a₂⟩ | ⟨bad, a₁, a₂⟩
            · exact .inr (.inr (.inr (.inl hoo)))
            · dsimp only; rw [a₁, a₂]
              exact (Agree.prefix hpre (ih _ _ _ _ _ _ _ hrf (hlow.cons fx _ (fun _ => rfl)))).weak
                (by simp [L.le]; omega) (by simp [L.le]; omega) (by simp [L.le]; omega)
                (by rw [lcompOf_append]; exact L.le_join_l _ _)
            · dsimp only; rw [a₁, a₂]; exact .inl ⟨hpre, fun _ => rfl, fun _ => rfl, fun _ => rfl⟩
            · dsimp only; rw [a₁, a₂]
              exact (Agree.prefix hpre (ih _ _ _ _ _ _ _ hrcf (hlow.cons cx _ (fun _ => rfl)))).weak
                (by simp [L.le]; omega) (by simp [L.le]; omega) (by simp [L.le]; omega)
                (by rw [lcompOf_append]; exact L.le_join_r _ _)
            · dsimp only; rw [a₁, a₂]; exact .inl ⟨hpre, fun _ => rfl, fun _ => rfl, fun _ => rfl⟩
          · dsimp only; rw [ht₁, ht₂]
            exact Agree.prefix hpre (Agree.quiet ct₁ ct₂ hcsW hkr
              (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkr))
        · dsimp only; rw [ht₁, ht₂]
          refine .inr (.inl ?_)
          simp only [projT_append]; rw [htr, hcl]
          exact (hEp.pre _).app _ _
        · cases hcp
        · rcases hop' with hop' | hop'
          · exact .inr (.inr (.inr (.inl (afterFail_oof hop'))))
          · exact .inr (.inr (.inr (.inr (afterFail_oof hop'))))
      · have hkr := not_low_up hkck hk
        obtain ⟨q1₁, q2₁⟩ := pq ρ₁ _ hlow.b₁ cB₁.opsin hk
        obtain ⟨q1₂, q2₂⟩ := pq ρ₂ _ hlow.b₂ cB₂.opsin hk
        dsimp only; rw [ht₁, ht₂]
        have hpre : projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
            (eval o P n ρ₁ rc).tr) = projT O P ((eval o P n ρ₂ body).tr ++
            (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr) := by
          simp only [projT_append, q1₁, q2₁, q1₂, q2₂]; rw [htr]
        exact Agree.prefix hpre (Agree.quiet ct₁ ct₂ hcsW hkr
          (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkr))
    | abort w₂ =>
      simp only [RelR, e₁, e₂] at hrel
      have hk : ¬ low O (κ ⋓ rb.x.dec) :=
        not_low_up (L.le_trans (X.dec_ret _) (L.le_join_r _ _)) hrel
      have hkr := not_low_up hkck hk
      obtain ⟨t₁, ht₁, ct₁⟩ := tail ρ₁ m₁ _ hlow.b₁
      obtain ⟨t₂, ht₂, ct₂⟩ := tailA ρ₂ w₂ _ hlow.b₂ (hmabI w₂ ρ₂ e₂)
      obtain ⟨q1₁, q2₁⟩ := pq ρ₁ _ hlow.b₁ cB₁.opsin hk
      obtain ⟨q1₂, q2₂⟩ := pq ρ₂ _ hlow.b₂ cB₂.opsin hk
      dsimp only; rw [ht₁, ht₂]
      have hpre : projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
          (eval o P n ρ₁ rc).tr) = projT O P ((eval o P n ρ₂ body).tr ++
          (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr) := by
        simp only [projT_append, q1₁, q2₁, q1₂, q2₂]; rw [htr]
      exact Agree.prefix hpre (Agree.quiet ct₁ ct₂ hcsW hkr
        (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkr))
  · cases h

end Aletheia.Flow

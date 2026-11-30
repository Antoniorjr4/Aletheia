import Aletheia.Flow.NISupBase

/-! # Decisão 1: `ni_atomic_LFF` em arquivo próprio

O corpo falhou dos dois lados, em passo. Em arquivo próprio por memória (E2); os arquivos do `atomic` se importam em cadeia para que
o `lake` não os compile ao mesmo tempo. -/

namespace Aletheia.Flow.S

set_option maxHeartbeats 4000000 in
theorem ni_atomic_LFF (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (rc body : Ex) (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex)
    (hN : atomicNoRet (.atomic rc body hf fx fb hc cx cb) = true)
    (h : chk P capt Γ κ (.atomic rc body hf fx fb hc cx cb) = some r) (hlow : LowEq O Γ ρ₁ ρ₂)
    (hcaseL : ∀ rb, chk P true Γ κ body = some rb → Lock O P rb (eval o P n ρ₁ body) (eval o P n ρ₂ body))
    (m₁ m₂ : V) (e₁ : (eval o P n ρ₁ body).r = .fail m₁) (e₂ : (eval o P n ρ₂ body).r = .fail m₂) :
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
    have hcase := hcaseL rb hbody
    obtain ⟨htr, hpo, hop, hrel⟩ := hcase
    simp only [eval]
    rw [e₁, e₂]
    simp only [RelR, e₁, e₂] at hrel
    obtain ⟨t₁, ht₁, ct₁⟩ := tail ρ₁ m₁ _ hlow.b₁
    obtain ⟨t₂, ht₂, ct₂⟩ := tail ρ₂ m₂ _ hlow.b₂
    by_cases hk : low O (κ ⋓ rb.x.dec)
    · have hdl : low O rb.x.dec := ((low_join _ _ _).mp hk).2
      have hcl : projT O P (compL o P (eval o P n ρ₁ body).ops).1 =
          projT O P (compL o P (eval o P n ρ₂ body).ops).1 := by
        rw [projT_compL, projT_compL, hpo hdl]
      rcases ih _ _ _ _ _ _ _ hNrc hp hlow with ⟨htrp, _, _, hrelp⟩ | hEp | ⟨hcp, _⟩ | hop'
      · have hpre : Sup (projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
            (eval o P n ρ₁ rc).tr)) (projT O P ((eval o P n ρ₂ body).tr ++
            (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr)) := by
          simp only [projT_append]; exact (htr.app (Sup.of_eq hcl)).app htrp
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
            exact (Agree.prefixS hpre (ih _ _ _ _ _ _ _ hNfb hrf (hlow.cons fx _ (fun _ => rfl)))).weak
              (by simp [L.le]; omega) (by simp [L.le]; omega) (by simp [L.le]; omega)
              (by rw [lcompOf_append]; exact L.le_join_l _ _)
          · dsimp only; rw [a₁, a₂]; exact .inl ⟨hpre, fun _ => rfl, fun _ => rfl, fun _ => rfl⟩
          · dsimp only; rw [a₁, a₂]
            exact (Agree.prefixS hpre (ih _ _ _ _ _ _ _ hNcb hrcf (hlow.cons cx _ (fun _ => rfl)))).weak
              (by simp [L.le]; omega) (by simp [L.le]; omega) (by simp [L.le]; omega)
              (by rw [lcompOf_append]; exact L.le_join_r _ _)
          · dsimp only; rw [a₁, a₂]; exact .inl ⟨hpre, fun _ => rfl, fun _ => rfl, fun _ => rfl⟩
        · dsimp only; rw [ht₁, ht₂]
          exact Agree.prefixS hpre (Agree.quiet ct₁ ct₂ hcsW hkr
            (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkr))
      · dsimp only; rw [ht₁, ht₂]
        have hbc : Sup (projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1))
            (projT O P ((eval o P n ρ₂ body).tr ++ (compL o P (eval o P n ρ₂ body).ops).1)) := by
          simp only [projT_append]; exact htr.app (Sup.of_eq hcl)
        rcases hEp with ⟨hO, hS⟩ | hP | hP
        · have := (hS.pre hbc).app (projT O P t₁.tr) (projT O P t₂.tr)
          exact .inr (.inl (.inl ⟨hO, by simpa only [projT_append, List.append_assoc] using this⟩))
        · -- a sonda falhou de um lado com a decisão não visível: as caudas são silenciosas
          have hkp : ¬ low O (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs) :=
            not_low_up (L.le_trans (X.dec_fail _) (by simp [L.le]; omega)) hP.hi
          have hpre : Sup (projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
              (eval o P n ρ₁ rc).tr)) (projT O P ((eval o P n ρ₂ body).tr ++
              (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr)) := by
            rw [projT_append O P _ (eval o P n ρ₁ rc).tr, projT_append O P _ (eval o P n ρ₂ rc).tr]; exact hbc.app hP.tr.sup
          exact Agree.prefixS hpre (Agree.quiet ct₁ ct₂ hcsW hkp
            (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkp))
        · have hkp : ¬ low O (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs) :=
            not_low_up (L.le_trans (X.dec_fail _) (by simp [L.le]; omega)) hP.hi
          have hpre : Sup (projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
              (eval o P n ρ₁ rc).tr)) (projT O P ((eval o P n ρ₂ body).tr ++
              (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr)) := by
            rw [projT_append O P _ (eval o P n ρ₁ rc).tr, projT_append O P _ (eval o P n ρ₂ rc).tr]; exact hbc.app hP.tr.sup.symm
          exact Agree.prefixS hpre (Agree.quiet ct₁ ct₂ hcsW hkp
            (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkp))
      · cases hcp
      · rcases hop' with hop' | hop'
        · exact .inr (.inr (.inr (.inl (afterFail_oof hop'))))
        · exact .inr (.inr (.inr (.inr (afterFail_oof hop'))))
    · have hkr := not_low_up hkck hk
      obtain ⟨q1₁, q2₁⟩ := pq ρ₁ _ hlow.b₁ cB₁.opsin hk
      obtain ⟨q1₂, q2₂⟩ := pq ρ₂ _ hlow.b₂ cB₂.opsin hk
      dsimp only; rw [ht₁, ht₂]
      have hpre : Sup (projT O P ((eval o P n ρ₁ body).tr ++ (compL o P (eval o P n ρ₁ body).ops).1 ++
          (eval o P n ρ₁ rc).tr)) (projT O P ((eval o P n ρ₂ body).tr ++
          (compL o P (eval o P n ρ₂ body).ops).1 ++ (eval o P n ρ₂ rc).tr)) := by
        simp only [projT_append, q1₁, q2₁, q1₂, q2₂, List.append_nil]; exact htr
      exact Agree.prefixS hpre (Agree.quiet ct₁ ct₂ hcsW hkr
        (fun _ _ _ _ hl => absurd (low_of_le (hWl _) hl) hkr))
  · cases h

end Aletheia.Flow.S

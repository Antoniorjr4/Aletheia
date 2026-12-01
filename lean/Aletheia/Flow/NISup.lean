import Aletheia.Flow.NISupAtomicD

/-! # Decisão 1: a falha do provedor só suprime (duas execuções)

Uma cópia da prova de `NI.lean` (namespace `Aletheia.Flow.S`), com um invariante mais forte: os
traços vistos estão em `Sup` (`Lemmas.lean`) em vez de iguais ou divergentes numa decisão qualquer.
A diferença está no evento `err` do `refine` (o modelo falhou, ou o operando não é rascunho,
R0105): o publicado deixa o traço livre depois dele; aqui, o lado que falhou só pode ter o que
`Sup` permite. O verificador (`chk`), a semântica (`eval`), o observador e as hipóteses
(`Resp`, `LowEq`, `Normal`) são os de `NI.lean`, mais `atomicNoRet` (`NoRet.lean`). O teorema
publicado e `NI.lean` não mudam. A prova é copiada, e não generalizada no lugar, para que o
publicado continue com a prova revisada. Os lemas estão em `NISupBase.lean` e o `atomic` em
`NISupAtomic*.lean`, por memória (E2). -/

namespace Aletheia.Flow.S

set_option maxHeartbeats 4000000 in
theorem ni_atomic (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (rc body : Ex) (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex)
    (hN : atomicNoRet (.atomic rc body hf fx fb hc cx cb) = true)
    (h : chk P capt Γ κ (.atomic rc body hf fx fb hc cx cb) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.atomic rc body hf fx fb hc cx cb)) (eval o P (n + 1) ρ₂ (.atomic rc body hf fx fb hc cx cb)) := by
  have h0 := h
  have _ := hR
  simp only [atomicNoRet, Bool.and_eq_true] at hN
  have hN' : atomicNoRet (.atomic rc body hf fx fb hc cx cb) = true := by
    simp only [atomicNoRet, Bool.and_eq_true]; exact hN
  obtain ⟨⟨⟨⟨_, _⟩, hNb⟩, _⟩, _⟩ := hN
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨rb, hbody, _⟩ := h
  have uniq : ∀ rb', chk P true Γ κ body = some rb' → rb' = rb := fun rb' h' => by
    rw [hbody] at h'; cases h'; rfl
  rcases ih _ _ _ _ _ _ _ hNb hbody hlow with hL | hE | ⟨hc', _⟩ | ho
  · exact ni_atomic_L O o P hR n ih capt Γ κ r ρ₁ ρ₂ rc body hf fx fb hc cx cb hN' h0 hlow
      (fun rb' h' => uniq rb' h' ▸ hL)
  · exact ni_atomic_D O o P hR n ih capt Γ κ r ρ₁ ρ₂ rc body hf fx fb hc cx cb hN' h0 hlow
      (fun rb' h' => uniq rb' h' ▸ hE)
  · cases hc'
  · rcases ho with ho | ho
    · exact .inr (.inr (.inr (.inl (eval_atomic_oof o P n ρ₁ rc body hf fx fb hc cx cb ho))))
    · exact .inr (.inr (.inr (.inr (eval_atomic_oof o P n ρ₂ rc body hf fx fb hc cx cb ho))))

set_option maxHeartbeats 4000000 in
theorem ni_await (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (s : String) (c : Ex)
    (hN : atomicNoRet (.await s c) = true)
    (h : chk P capt Γ κ (.await s c) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.await s c)) (eval o P (n + 1) ρ₂ (.await s c)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [atomicNoRet] at hN
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨k4, hk4, rc, hrc, h⟩ := h
  split at h
  · next hfix =>
    cases h
    have hfx : L.le (κ ⋓ rc.l ⋓ rc.x.cont capt) k4 := L.leb_iff.mp hfix
    have hc : L.le (rc.x.cont capt) k4 := L.le_trans (L.le_join_r _ _) hfx
    have hlk : L.le rc.l k4 := L.le_trans (by simp [L.le]; omega) hfx
    have hcs := chk_cs P _ _ _ _ _ hrc
    simp only [eval]
    by_cases hKl : low O k4
    · exact Agree.awaitL (ih _ _ _ _ _ _ _ hN hrc hlow) (conf _ _ _ _ _ _ hrc hlow.b₁)
        (conf _ _ _ _ _ _ hrc hlow.b₂) hcs hc (low_of_le hlk hKl) _
    · exact Agree.quiet (C1.awaitL (L.le_refl _) (conf _ _ _ _ _ _ hrc hlow.b₁) _)
        (C1.awaitL (L.le_refl _) (conf _ _ _ _ _ _ hrc hlow.b₂) _) hcs hKl
        (fun u₁ u₂ e₁ e₂ _ => by rw [awaitL_unit _ _ e₁, awaitL_unit _ _ e₂])
  · cases h

set_option maxHeartbeats 4000000 in
theorem ni_for_ (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (y : String) (xs : At) (b : Ex)
    (hN : atomicNoRet (.for_ y xs b) = true)
    (h : chk P capt Γ κ (.for_ y xs b) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.for_ y xs b)) (eval o P (n + 1) ρ₂ (.for_ y xs b)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [atomicNoRet] at hN
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨ll, hll, k4, hk4, rc, hrc, h⟩ := h
  split at h
  · next hfix =>
    cases h
    obtain ⟨v₁, v₂, h₁, h₂, hv⟩ := At.ev_low hlow hll
    have hfx : L.le (κ ⋓ ll ⋓ rc.x.cont capt) k4 := L.leb_iff.mp hfix
    have hc : L.le (rc.x.cont capt) k4 := L.le_trans (L.le_join_r _ _) hfx
    have hlk : L.le ll k4 := L.le_trans (by simp [L.le]; omega) hfx
    have hcs := chk_cs P _ _ _ _ _ hrc
    simp only [eval, h₁, h₂]
    by_cases hKl : low O k4
    · rw [hv (low_of_le hlk hKl)]
      split
      · exact Agree.forL (rb := rc) (fun w => ih _ _ _ _ _ _ _ hN hrc (hlow.cons y ll (fun _ => rfl)))
          (fun w => conf _ _ _ _ _ _ hrc (hlow.b₁.cons y ll w))
          (fun w => conf _ _ _ _ _ _ hrc (hlow.b₂.cons y ll w)) hcs hc _
      · exact Agree.refl _
    · have side : ∀ (w : V) (ρ : Env), Bound Γ ρ → C1 O P k4 ⟨rc.x.ret, rc.x.fail ⋓ k4⟩ rc.cs
          (match some w with
            | some (.list vs) => forL (eval o P n) ρ y b vs
            | _ => failOut (.str "R0103")) := by
        intro w ρ hb; split
        · exact C1.forL (L.le_refl _) (fun u => conf _ _ _ _ _ _ hrc (hb.cons y ll u)) _
        · exact C1.failOut _ (L.le_join_r _ _)
      have unit : ∀ (w : V) (ρ : Env) (u : V), (match some w with
            | some (.list vs) => forL (eval o P n) ρ y b vs
            | _ => failOut (.str "R0103")).r = .norm u → u = .unit := by
        intro w ρ u hu; split at hu
        · exact forL_unit _ _ hu
        · simp at hu
      exact Agree.quiet (side v₁ ρ₁ hlow.b₁) (side v₂ ρ₂ hlow.b₂) hcs hKl
        (fun u₁ u₂ e₁ e₂ _ => by rw [unit _ _ _ e₁, unit _ _ _ e₂])
  · cases h

set_option maxHeartbeats 4000000 in
theorem ni_quant (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (q : QOp) (y : String) (xs : At) (b : Ex)
    (hN : atomicNoRet (.quant q y xs b) = true)
    (h : chk P capt Γ κ (.quant q y xs b) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.quant q y xs b)) (eval o P (n + 1) ρ₂ (.quant q y xs b)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [atomicNoRet] at hN
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨ll, hll, k4, hk4, rc, hrc, h⟩ := h
  split at h
  · next hfix =>
    cases h
    obtain ⟨v₁, v₂, h₁, h₂, hv⟩ := At.ev_low hlow hll
    have hfx : L.le (κ ⋓ ll ⋓ rc.l ⋓ rc.x.cont capt) k4 := L.leb_iff.mp hfix
    have hc : L.le (rc.x.cont capt) k4 := L.le_trans (L.le_join_r _ _) hfx
    have hlk : L.le ll k4 := L.le_trans (by simp [L.le]; omega) hfx
    have hlb : L.le rc.l k4 := L.le_trans (by simp [L.le]; omega) hfx
    have hcs := chk_cs P _ _ _ _ _ hrc
    simp only [eval, h₁, h₂]
    by_cases hKl : low O k4
    · rw [hv (low_of_le hlk hKl)]
      split
      · exact Agree.quantL (rb := rc) (fun w => ih _ _ _ _ _ _ _ hN hrc (hlow.cons y ll (fun _ => rfl)))
          (fun w => conf _ _ _ _ _ _ hrc (hlow.b₁.cons y ll w))
          (fun w => conf _ _ _ _ _ _ hrc (hlow.b₂.cons y ll w)) hcs hc (low_of_le hlb hKl) _ _
      · exact Agree.refl _
    · have side : ∀ (w : V) (ρ : Env), Bound Γ ρ →
          C1 O P k4 ⟨rc.x.ret, rc.x.fail ⋓ k4 ⋓ rc.l⟩ rc.cs
          (match some w with
            | some (.list vs) => quantL (eval o P n) ρ q y b vs 0
            | _ => failOut (.str "R0103")) := by
        intro w ρ hb; split
        · exact C1.quantL (L.le_refl _) (fun u => conf _ _ _ _ _ _ hrc (hb.cons y ll u)) _ _
        · exact C1.failOut _ (by simp [L.le]; omega)
      exact Agree.quiet (side v₁ ρ₁ hlow.b₁) (side v₂ ρ₂ hlow.b₂) hcs hKl
        (fun _ _ _ _ hl => absurd (low_of_le (L.le_join_r _ _) hl) hKl)
  · cases h

set_option maxHeartbeats 4000000 in
/-- **E2.** A chamada com chave, como em `Aletheia.Flow.ni_kcall`: sem `err`, os traços são iguais. -/
theorem ni_kcall (O : Obs) (o : Orc) (P : Prog) (n : Nat)
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (t : String) (as : List At) (pv : Nat)
    (hh : Option (Nat × V)) (h : chk P capt Γ κ (.kcall t as pv hh) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.kcall t as pv hh)) (eval o P (n + 1) ρ₂ (.kcall t as pv hh)) := by
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨td, htd, ls, hls, cs, hcs, h⟩ := h
  split at h
  · next hok =>
    cases h
    simp only [Bool.and_eq_true] at hok
    obtain ⟨_, hok2⟩ := hok
    obtain ⟨vs₁, vs₂, e₁, e₂, hr⟩ := evAll_low hlow hls
    by_cases hj : low O (L.joins ls)
    · have := hr.eq_of_low hj; subst this
      simp only [eval, e₁, e₂, htd]; exact Agree.refl _
    · have hk' : ¬ low O (κ ⋓ L.joins ls) := not_low_up (L.le_join_r _ _) hj
      have hsc : seenCall O td = false := unseen_of_high hok2 (L.le_refl _) hk'
      obtain ⟨tr₁, op₁, nr₁, no₁, ab₁⟩ := eval_kcall_shape o P n ρ₁ t as pv hh td vs₁ e₁ htd
      obtain ⟨tr₂, op₂, nr₂, no₂, ab₂⟩ := eval_kcall_shape o P n ρ₂ t as pv hh td vs₂ e₂ htd
      have hops : low O (lcompOf cs) → cs = [] := by
        intro hl
        unfold compCs at hcs
        split at hcs
        · cases hcs; rfl
        · split at hcs
          · split at hcs
            · cases hcs
              simp [lcompOf, L.joins, low_join] at hl
              exact absurd ((low_join _ _ _).mpr ⟨hl.1.2, hl.1.1⟩) hk'
            · cases hcs
          · cases hcs
      have hcomp : low O (lcompOf cs) → td.comp = none := by
        intro hl; have := hops hl; subst this
        unfold compCs at hcs
        split at hcs
        · assumption
        · split at hcs
          · split at hcs <;> cases hcs
          · cases hcs
      refine .inl ⟨by rw [projT_keyed_none htd hsc vs₁ _ tr₁, projT_keyed_none htd hsc vs₂ _ tr₂]; exact .nil,
        fun hd => absurd (low_of_le (L.le_join_r _ _) hd) hk', fun hl => ?_, ?_⟩
      · have hreg : ∀ vs, regOf td t vs = [] := fun vs => by simp [regOf, hcomp hl]
        rcases op₁ with a₁ | a₁ <;> rcases op₂ with a₂ | a₂ <;> rw [a₁, a₂] <;> simp [hreg]
      · have hl : ¬ low O (retLab td ls ⋓ L.joins ls) := not_low_up (L.le_join_r _ _) hj
        dsimp only
        cases a : (eval o P (n + 1) ρ₁ (.kcall t as pv hh)).r <;>
          cases b : (eval o P (n + 1) ρ₂ (.kcall t as pv hh)).r <;> simp only [RelR]
        all_goals first
          | trivial
          | exact fun h' => absurd h' hl
          | exact fun h' => absurd h' hk'
          | exact hk'
          | exact absurd a (nr₁ _)
          | exact absurd b (nr₂ _)
          | exact absurd a no₁
          | exact absurd b no₂
          | (rw [if_pos (ab₁ _ a)]; exact hk')
          | (rw [if_pos (ab₂ _ b)]; exact hk')
  · cases h

set_option maxHeartbeats 4000000 in
/-- **Não-interferência do verificador de fluxo**, para cada observador. -/
theorem ni (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) : ∀ (n : Nat) (capt : Bool) (Γ : Ctx)
    (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env), atomicNoRet e = true → chk P capt Γ κ e = some r →
    LowEq O Γ ρ₁ ρ₂ → Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e) := by
  intro n
  induction n with
  | zero => intro _ _ _ _ _ _ _ _ _ _; exact .inr (.inr (.inr (.inl rfl)))
  | succ n ih =>
    intro capt Γ κ e r ρ₁ ρ₂ hN h hlow
    have conf := confine O o P n
    cases e with
    | atom a =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨l, hl, rfl⟩ := h
      obtain ⟨v₁, v₂, h₁, h₂, hv⟩ := At.ev_low hlow hl
      simp only [eval, h₁, h₂]
      exact Agree.leaf hv
    | let_ x e b =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨r1, h1, r2, h2, rfl⟩ := h
      simp only [eval]
      simp only [atomicNoRet, Bool.and_eq_true] at hN
      exact Agree.seq (ih _ _ _ _ _ _ _ hN.1 h1 hlow) (fun v₁ v₂ hv => ih _ _ _ _ _ _ _ hN.2 h2 (hlow.cons x r1.l hv))
        (fun v => conf _ _ _ _ _ _ h2 (hlow.b₁.cons x r1.l v))
        (fun v => conf _ _ _ _ _ _ h2 (hlow.b₂.cons x r1.l v))
        (chk_cs P _ _ _ _ _ h2) (L.le_join_r _ _)
    | prim op as =>
      exact ni_prim O o P hR n ih capt Γ κ r ρ₁ ρ₂ op as hN h hlow
    | call t as =>
      exact ni_call O o P hR n ih capt Γ κ r ρ₁ ρ₂ t as hN h hlow
    | ite c t f =>
      exact ni_ite O o P hR n ih capt Γ κ r ρ₁ ρ₂ c t f hN h hlow
    | ret a =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨l, hl, rfl⟩ := h
      obtain ⟨v₁, v₂, h₁, h₂, _⟩ := At.ev_low hlow hl
      simp only [eval, h₁, h₂]
      exact Agree.leaf trivial
    | infer m as =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨ls, hls, rfl⟩ := h
      obtain ⟨vs₁, vs₂, e₁, e₂, hr⟩ := evAll_low hlow hls
      simp only [eval, e₁, e₂]
      refine Agree.leaf (fun hl => ?_)
      cases O with
      | int => simp [low] at hl
      | conf c => rw [hr.eq_of_low (by simpa [low] using hl)]
    | sample d =>
      exact ni_sample O o P hR n ih capt Γ κ r ρ₁ ρ₂ d hN h hlow
    | refine x xd d pol k els body =>
      exact ni_refine O o P hR n ih capt Γ κ r ρ₁ ρ₂ x xd d pol k els body hN h hlow
    | atomic rc body hf fx fb hc cx cb =>
      exact ni_atomic O o P hR n ih capt Γ κ r ρ₁ ρ₂ rc body hf fx fb hc cx cb hN h hlow
    | await s c =>
      exact ni_await O o P hR n ih capt Γ κ r ρ₁ ρ₂ s c hN h hlow
    | for_ y xs b =>
      exact ni_for_ O o P hR n ih capt Γ κ r ρ₁ ρ₂ y xs b hN h hlow
    | quant q y xs b =>
      exact ni_quant O o P hR n ih capt Γ κ r ρ₁ ρ₂ q y xs b hN h hlow
    | kcall t as pv hh =>
      exact ni_kcall O o P n capt Γ κ r ρ₁ ρ₂ t as pv hh h hlow

end Aletheia.Flow.S

namespace Aletheia.Flow.S

/-- **Decisão 1: a falha do provedor só suprime.** Sob as hipóteses do teorema publicado
(`Aletheia.Flow.flow_integrity`: as mesmas constantes `chk`, `Resp`, `LowEq`, `Normal`) e mais uma,
conferível no termo (nenhum `return` no corpo de um `atomic`, `atomicNoRet`; desde a E2, também
nenhuma chamada com chave com tratador de `TimeoutUnknown` ali, porque o encerramento pelo tratador
sai do `atomic` como um `return`), os dois traços vistos
pelo observador de integridade estão em `Sup`:

- iguais; ou iguais até um par de decisões auditadas (`acc`/`exh`) diferentes, depois do qual o
  resto é livre, como no publicado; ou
- num ponto em que um lado tem `err` e o outro uma decisão auditada `d`, o outro tem um bloco `q`
  a mais e, depois dele, os dois seguem relacionados por `Sup`.

O que isso diz e o que não diz: no ponto do `err`, a falha não abre divergência livre. Se o lado
que falhou não tem decisão depois do `err`, a cauda dele é um sufixo literal da cauda do outro
(`Sup.err_suffix`): ele não faz nada observável que o outro não faça. Com decisões depois do `err`, o bloco `q` é
existencial: o enunciado não o amarra ao resto do `atomic` interrompido, e um par de decisões
diferentes mais adiante volta a liberar o resto, como no publicado. Amarrar `q` exigiria marcas no
traço, isto é, mudar o `eval`. -/
theorem flow_integrity_sup (o : Orc) (P : Prog) (hR : Resp o P) {Γ : Ctx} {e : Ex} {r : Res}
    (h : chk P false Γ L.bot e = some r) (hN : atomicNoRet e = true) {ρ₁ ρ₂ : Env}
    (hl : LowEq .int Γ ρ₁ ρ₂) (n : Nat)
    (h₁ : Normal (eval o P n ρ₁ e).r) (h₂ : Normal (eval o P n ρ₂ e).r) :
    Sup (projT .int P (eval o P n ρ₁ e).tr) (projT .int P (eval o P n ρ₂ e).tr) := by
  rcases ni .int o P hR n false Γ L.bot e r ρ₁ ρ₂ hN h hl with
    ⟨ht, _⟩ | (⟨_, hS⟩ | hP | hP) | ⟨_, hf | hf⟩ | ho | ho
  · exact ht
  · exact hS.sup
  · have hf := hP.fail
    cases e₁ : (eval o P n ρ₁ e).r <;> rw [e₁] at hf h₁ <;> first | exact hf.elim | exact h₁.elim
  · have hf := hP.fail
    cases e₂ : (eval o P n ρ₂ e).r <;> rw [e₂] at hf h₂ <;> first | exact hf.elim | exact h₂.elim
  · cases e₁ : (eval o P n ρ₁ e).r <;> rw [e₁] at hf h₁ <;> first | exact hf.elim | exact h₁.elim
  · cases e₂ : (eval o P n ρ₂ e).r <;> rw [e₂] at hf h₂ <;> first | exact hf.elim | exact h₂.elim
  · rw [ho] at h₁; exact h₁.elim
  · rw [ho] at h₂; exact h₂.elim

/-- A supressão implica o enunciado do teorema publicado. -/
theorem flow_integrity_sup_implica (o : Orc) (P : Prog) (hR : Resp o P) {Γ : Ctx} {e : Ex} {r : Res}
    (h : chk P false Γ L.bot e = some r) (hN : atomicNoRet e = true) {ρ₁ ρ₂ : Env}
    (hl : LowEq .int Γ ρ₁ ρ₂) (n : Nat)
    (h₁ : Normal (eval o P n ρ₁ e).r) (h₂ : Normal (eval o P n ρ₂ e).r) :
    projT .int P (eval o P n ρ₁ e).tr = projT .int P (eval o P n ρ₂ e).tr ∨
      EDiv .int (projT .int P (eval o P n ρ₁ e).tr) (projT .int P (eval o P n ρ₂ e).tr) :=
  (flow_integrity_sup o P hR h hN hl n h₁ h₂).eq_or_ediv

end Aletheia.Flow.S

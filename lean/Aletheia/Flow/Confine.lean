import Aletheia.Flow.Lemmas
import Aletheia.Flow.Abort

/-! # Ciclo 2: confinamento (uma execução)

Sob um contexto que o observador não vê (`¬ low O κ`), nenhum evento observável acontece; e toda
saída abrupta tomada depende do contexto. São os fatos de uma execução só que o teorema de duas
execuções usa quando as duas tomam caminhos diferentes. -/

namespace Aletheia.Flow

/-! ## Sítios -/

theorem zip_mem_of_mem {α β : Type} {p : α} {ps : List α} {ls : List β} (h : p ∈ ps)
    (hl : ps.length = ls.length) : ∃ l, (p, l) ∈ ps.zip ls := by
  induction ps generalizing ls with
  | nil => cases h
  | cons a as ih =>
    cases ls with
    | nil => simp at hl
    | cons b bs =>
      simp at h hl
      rcases h with rfl | h
      · exact ⟨b, by simp⟩
      · obtain ⟨l, hl'⟩ := ih h hl; exact ⟨l, by simp [hl']⟩

theorem le_occ (κ : L) (td : Tool) (ls : List L) : L.le κ (occ κ td ls) := by
  unfold occ; split
  · exact L.le_join_l _ _
  · exact L.le_refl _

/-- Uma chamada que o observador vê só acontece sob um contexto que ele vê. -/
theorem seen_low {O : Obs} {k : L} {td : Tool} {ls : List L} (h : siteOk k td ls = true)
    (hs : seenCall O td = true) : low O (occ k td ls) := by
  simp only [siteOk, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true] at h
  obtain ⟨⟨h1, h2⟩, h3⟩ := h
  cases O with
  | int =>
    simp only [seenCall] at hs
    rw [if_pos hs] at h1
    simpa [low] using h1
  | conf o =>
    simp only [seenCall, List.any_eq_true, decide_eq_true_eq] at hs
    obtain ⟨p, hp, hpo⟩ := hs
    obtain ⟨l, hl⟩ := zip_mem_of_mem hp h3
    have := h2 (p, l) hl
    simp only [Bool.and_eq_true, decide_eq_true_eq] at this
    simp only [low]; omega

theorem unseen_of_high {O : Obs} {κ k : L} {td : Tool} {ls : List L} (h : siteOk k td ls = true)
    (hk : L.le κ k) (hκ : ¬ low O κ) : seenCall O td = false := by
  cases hs : seenCall O td
  · rfl
  · exact absurd (low_of_le (L.le_trans hk (le_occ k td ls)) (seen_low h hs)) hκ

theorem proj_call_none {O P t} {td : Tool} (ht : P.tool t = some td) (hs : seenCall O td = false)
    (vs : List V) : proj O P (.call t vs) = none := by
  simp [proj, ht, hs]

/-- E2: os eventos de uma chamada com chave que o observador não vê. -/
theorem projT_keyed_none {O P t} {td : Tool} (ht : P.tool t = some td) (hs : seenCall O td = false)
    (vs : List V) : ∀ tr : List Ev, (∀ x ∈ tr, x = .call t vs ∨ x = .query t vs ∨ x = .xfer t vs) →
      projT O P tr = [] := by
  intro tr htr
  unfold projT
  rw [List.filterMap_eq_nil_iff]
  intro x hx
  rcases htr x hx with rfl | rfl | rfl <;> simp [proj, ht, hs]

/-! ## Os sítios compensáveis do verificador -/

def CsOk (κ : L) (cs : List (Tool × List L × L)) : Prop :=
  ∀ e ∈ cs, siteOk e.2.2 e.1 e.2.1 = true ∧ L.le κ e.2.2

theorem CsOk.mono {κ κ' cs} (h : CsOk κ' cs) (hk : L.le κ κ') : CsOk κ cs :=
  fun e he => ⟨(h e he).1, L.le_trans hk (h e he).2⟩

theorem CsOk.app {κ a b} (ha : CsOk κ a) (hb : CsOk κ b) : CsOk κ (a ++ b) := by
  intro e he; rcases List.mem_append.mp he with h | h
  · exact ha e h
  · exact hb e h

theorem iter4_le {f : L → Option L} {base k0 k : L} (hf : ∀ k' k'', f k' = some k'' → L.le base k'')
    (h : iter4 f k0 = some k) : L.le base k := by
  simp only [iter4, Option.bind_eq_bind, Option.bind_eq_some_iff] at h
  obtain ⟨_, _, _, _, k3, _, h4⟩ := h
  exact hf k3 k h4

theorem chk_cs (P : Prog) : ∀ (e : Ex) (capt : Bool) (Γ : Ctx) (κ : L) (r : Res),
    chk P capt Γ κ e = some r → CsOk κ r.cs := by
  intro e
  induction e with
  | atom a =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨_, _, rfl⟩ := h; intro e he; cases he
  | let_ x e b ihe ihb =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨r1, h1, r2, h2, rfl⟩ := h
    exact (ihe _ _ _ _ h1).app ((ihb _ _ _ _ h2).mono (L.le_join_l _ _))
  | prim op as =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨_, _, rfl⟩ := h; intro e he; cases he
  | call t as =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨td, htd, ls, hls, cs, hcs, h⟩ := h
    split at h
    · cases h
      unfold compCs at hcs
      split at hcs
      · cases hcs; intro e he; cases he
      · split at hcs
        · split at hcs
          · next hok => cases hcs; intro e he; simp at he; subst he; exact ⟨hok, L.le_refl _⟩
          · cases hcs
        · cases hcs
    · cases h
  | ite c t f iht ihf =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨_, _, rt, ht, rf, hf, rfl⟩ := h
    exact ((iht _ _ _ _ ht).mono (L.le_join_l _ _)).app ((ihf _ _ _ _ hf).mono (L.le_join_l _ _))
  | ret a =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨_, _, rfl⟩ := h; intro e he; cases he
  | infer m as =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨_, _, rfl⟩ := h; intro e he; cases he
  | sample d =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨_, _, rfl⟩ := h; intro e he; cases he
  | refine x xd d pol k els body ihe ihb =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨ld, _, h⟩ := h
    split at h
    · simp only [Option.bind_eq_some_iff, Option.some.injEq] at h
      obtain ⟨re, he, rb, hb, rfl⟩ := h
      have hkv : L.le κ ⟨κ.a, max κ.b ld.b⟩ := by simp [L.le]; omega
      exact ((ihe _ _ _ _ he).mono hkv).app ((ihb _ _ _ _ hb).mono (L.le_trans hkv (L.le_join_l _ _)))
    · cases h
  | atomic rc body hf fx fb hc cx cb ihr ihb ihf ihc =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨rb, _, h⟩ := h
    split at h
    · simp only [Option.bind_eq_some_iff, Option.some.injEq] at h
      obtain ⟨rp, _, h⟩ := h
      split at h
      · simp only [Option.bind_eq_some_iff, Option.some.injEq] at h
        obtain ⟨rf, h1, rcf, h2, rfl⟩ := h
        exact ((ihf _ _ _ _ h1).mono (by simp [L.le]; omega)).app ((ihc _ _ _ _ h2).mono (by simp [L.le]; omega))
      · cases h
    · cases h
  | await _ c ih =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨k4, hk4, rc, hrc, h⟩ := h
    split at h
    · cases h
      have : L.le κ k4 := iter4_le (fun k' k'' hf => by
        simp only [Option.bind_eq_some_iff, Option.some.injEq] at hf
        obtain ⟨_, _, rfl⟩ := hf; simp [L.le]; omega) hk4
      exact (ih _ _ _ _ hrc).mono this
    · cases h
  | for_ x xs b ih =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨ll, _, k4, hk4, rc, hrc, h⟩ := h
    split at h
    · cases h
      have : L.le κ k4 := iter4_le (fun k' k'' hf => by
        simp only [Option.bind_eq_some_iff, Option.some.injEq] at hf
        obtain ⟨_, _, rfl⟩ := hf; simp [L.le]; omega) hk4
      exact (ih _ _ _ _ hrc).mono this
    · cases h
  | quant q x xs b ih =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨ll, _, k4, hk4, rc, hrc, h⟩ := h
    split at h
    · cases h
      have : L.le κ k4 := iter4_le (fun k' k'' hf => by
        simp only [Option.bind_eq_some_iff, Option.some.injEq] at hf
        obtain ⟨_, _, rfl⟩ := hf; simp [L.le]; omega) hk4
      exact (ih _ _ _ _ hrc).mono this
    · cases h
  | kcall t as pv hh =>
    intro capt Γ κ r h
    simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
    obtain ⟨td, htd, ls, hls, cs, hcs, h⟩ := h
    split at h
    · cases h
      unfold compCs at hcs
      split at hcs
      · cases hcs; intro e he; cases he
      · split at hcs
        · split at hcs
          · next hok => cases hcs; intro e he; simp at he; subst he; exact ⟨hok, L.le_refl _⟩
          · cases hcs
        · cases hcs
    · cases h

/-! ## Confinamento dinâmico -/

def OpsIn (P : Prog) (cs : List (Tool × List L × L)) (ops : List (String × List V)) : Prop :=
  ∀ op ∈ ops, ∃ c cd ls k, (P.tool op.1).bind (·.comp) = some c ∧ P.tool c = some cd ∧ (cd, ls, k) ∈ cs

theorem OpsIn.nil (P cs) : OpsIn P cs [] := fun _ h => by cases h
theorem OpsIn.app {P cs a b} (ha : OpsIn P cs a) (hb : OpsIn P cs b) : OpsIn P cs (a ++ b) := by
  intro op h; rcases List.mem_append.mp h with h | h
  · exact ha op h
  · exact hb op h
theorem OpsIn.sub {P cs cs' ops} (h : OpsIn P cs ops) (hs : ∀ e ∈ cs, e ∈ cs') : OpsIn P cs' ops := by
  intro op hop; obtain ⟨c, cd, ls, k, h1, h2, h3⟩ := h op hop; exact ⟨c, cd, ls, k, h1, h2, hs _ h3⟩

theorem projOps_quiet {O P cs ops κ} (hin : OpsIn P cs ops) (hcs : CsOk κ cs) (hκ : ¬ low O κ) :
    projOps O P ops = [] := by
  unfold projOps
  rw [List.filterMap_eq_nil_iff]
  intro ⟨t, vs⟩ hop
  obtain ⟨c, cd, ls, k, h1, h2, h3⟩ := hin (t, vs) hop
  have hu := unseen_of_high (hcs _ h3).1 (hcs _ h3).2 hκ
  simp only at h1 hu ⊢
  rw [h1]; simp [proj, h2, hu]

/-- Os fatos de uma execução sob o contexto `κ`, com resumo `x` e sítios `cs`. -/
structure C1 (O : Obs) (P : Prog) (κ : L) (x : X) (cs : List (Tool × List L × L)) (out : Out) : Prop where
  quiet : ¬ low O κ → projT O P out.tr = []
  dret : ∀ v, out.r = .ret v → L.le κ x.ret
  dfail : ∀ m, out.r = .fail m → L.le κ x.fail
  opsin : OpsIn P cs out.ops
  /-- E2: o encerramento pelo tratador conta como `return` -/
  dab : ∀ v, out.r = .abort v → L.le κ x.ret

theorem C1.down {O P κ κ' x cs out} (h : C1 O P κ' x cs out) (hk : L.le κ κ') : C1 O P κ x cs out :=
  ⟨fun hl => h.quiet (fun h' => hl (low_of_le hk h')),
   fun v hv => L.le_trans hk (h.dret v hv), fun m hm => L.le_trans hk (h.dfail m hm), h.opsin,
   fun v hv => L.le_trans hk (h.dab v hv)⟩

theorem C1.weak {O P κ x x' cs cs' out} (h : C1 O P κ x cs out) (hr : L.le x.ret x'.ret)
    (hf : L.le x.fail x'.fail) (hs : ∀ e ∈ cs, e ∈ cs') : C1 O P κ x' cs' out :=
  ⟨h.quiet, fun v hv => L.le_trans (h.dret v hv) hr, fun m hm => L.le_trans (h.dfail m hm) hf,
   h.opsin.sub hs, fun v hv => L.le_trans (h.dab v hv) hr⟩

theorem C1.leaf {O P κ x cs} (r : R) (hr : ∀ v, r = .ret v → L.le κ x.ret)
    (hf : ∀ m, r = .fail m → L.le κ x.fail)
    (ha : ∀ v, r = .abort v → L.le κ x.ret := by intro _ h; cases h) : C1 O P κ x cs ⟨r, [], []⟩ :=
  ⟨fun _ => rfl, hr, hf, OpsIn.nil _ _, ha⟩

theorem C1.norm {O P κ x cs} (v : V) : C1 O P κ x cs ⟨.norm v, [], []⟩ :=
  C1.leaf _ (fun _ h => by cases h) (fun _ h => by cases h)

theorem C1.failOut {O P κ x cs} (m : V) (hf : L.le κ x.fail) : C1 O P κ x cs (failOut m) :=
  C1.leaf _ (fun _ h => by cases h) (fun _ _ => hf)

theorem C1.seq {O P κ κ' x₁ x₂ cs₁ cs₂} {o : Out} {k : V → Out} (h₁ : C1 O P κ x₁ cs₁ o)
    (h₂ : ∀ v, o.r = .norm v → C1 O P κ' x₂ cs₂ (k v)) (hk : L.le κ κ') :
    C1 O P κ (x₁.join x₂) (cs₁ ++ cs₂) (o.seq k) := by
  unfold Out.seq
  split
  · next v hv =>
    have h₂ := (h₂ v hv).down hk
    refine ⟨fun hl => ?_, fun w hw => ?_, fun m hm => ?_, ?_, fun w hw => ?_⟩
    · simp [h₁.quiet hl, h₂.quiet hl]
    · exact L.le_trans (h₂.dret w hw) (L.le_join_r _ _)
    · exact L.le_trans (h₂.dfail m hm) (L.le_join_r _ _)
    · exact (h₁.opsin.sub (fun e he => List.mem_append_left _ he)).app
        (h₂.opsin.sub (fun e he => List.mem_append_right _ he))
    · exact L.le_trans (h₂.dab w hw) (L.le_join_r _ _)
  · next r hr =>
    refine ⟨h₁.quiet, fun w hw => ?_, fun m hm => ?_, h₁.opsin.sub (fun e he => List.mem_append_left _ he),
      fun w hw => ?_⟩
    · exact L.le_trans (h₁.dret w hw) (L.le_join_l _ _)
    · exact L.le_trans (h₁.dfail m hm) (L.le_join_l _ _)
    · exact L.le_trans (h₁.dab w hw) (L.le_join_l _ _)

theorem C1.forL {O P κ K : _} {x : X} {cs} {ev : Env → Ex → Out} {ρ : Env} {y : String} {b : Ex}
    (hK : L.le κ K) (hb : ∀ v, C1 O P K x cs (ev ((y, v) :: ρ) b)) :
    ∀ vs, C1 O P κ ⟨x.ret, x.fail ⋓ K⟩ cs (forL ev ρ y b vs) := by
  intro vs
  induction vs with
  | nil => exact C1.norm _
  | cons v vs ih =>
    simp only [Aletheia.Flow.forL]
    exact (C1.seq ((hb v).down hK) (fun _ _ => ih) (L.le_refl κ)).weak (by simp [X.join, L.le]) (by simp [X.join, L.le]; omega)
      (fun e he => by rcases List.mem_append.mp he with h | h <;> exact h)

theorem C1.quantL {O P κ K : _} {x : X} {lb : L} {cs} {ev : Env → Ex → Out} {ρ : Env} {q : QOp}
    {y : String} {b : Ex} (hK : L.le κ K) (hb : ∀ v, C1 O P K x cs (ev ((y, v) :: ρ) b)) :
    ∀ vs acc, C1 O P κ ⟨x.ret, x.fail ⋓ K ⋓ lb⟩ cs (quantL ev ρ q y b vs acc) := by
  intro vs
  induction vs with
  | nil => intro acc; exact C1.norm _
  | cons v vs ih =>
    intro acc
    have hf : L.le κ (x.fail ⋓ K ⋓ lb) := L.le_trans hK (by simp [L.le]; omega)
    simp only [Aletheia.Flow.quantL]
    refine (C1.seq (x₂ := ⟨x.ret, x.fail ⋓ K ⋓ lb⟩) (cs₂ := cs) ((hb v).down hK) (fun r _ => ?_)
      (L.le_refl κ)).weak (by simp [X.join, L.le]) (by simp [X.join, L.le]; omega)
      (fun e he => by rcases List.mem_append.mp he with h | h <;> exact h)
    split
    · exact C1.norm _
    · exact C1.norm _
    · exact ih acc
    · exact ih acc
    · exact ih _
    · exact C1.failOut _ hf

theorem C1.awaitL {O P κ K : _} {x : X} {lc : L} {cs} {ev : Env → Ex → Out} {ρ : Env} {c : Ex}
    (hK : L.le κ K) (hb : C1 O P K x cs (ev ρ c)) :
    ∀ k, C1 O P κ ⟨x.ret, x.fail ⋓ K ⋓ lc⟩ cs (awaitL ev ρ c k) := by
  have hf : L.le κ (x.fail ⋓ K ⋓ lc) := L.le_trans hK (by simp [L.le]; omega)
  intro k
  induction k with
  | zero => exact C1.failOut _ hf
  | succ k ih =>
    simp only [Aletheia.Flow.awaitL]
    refine (C1.seq (x₂ := ⟨x.ret, x.fail ⋓ K ⋓ lc⟩) (cs₂ := cs) (hb.down hK) (fun r _ => ?_)
      (L.le_refl κ)).weak (by simp [X.join, L.le]) (by simp [X.join, L.le]; omega)
      (fun e he => by rcases List.mem_append.mp he with h | h <;> exact h)
    split
    · exact C1.norm _
    · exact ih
    · exact C1.failOut _ hf

theorem C1.pre {O P κ x cs} {pre : List Ev} {oh : Out} (hpre : ¬ low O κ → projT O P pre = [])
    (h : C1 O P κ x cs oh) : C1 O P κ x cs ⟨oh.r, pre ++ oh.tr, oh.ops⟩ :=
  ⟨fun hl => by simp [hpre hl, h.quiet hl], h.dret, h.dfail, h.opsin, h.dab⟩

theorem C1.only {O P κ x cs} {pre : List Ev} (r : R) (hpre : ¬ low O κ → projT O P pre = [])
    (hr : ∀ v, r = .ret v → L.le κ x.ret) (hf : ∀ m, r = .fail m → L.le κ x.fail)
    (ha : ∀ v, r = .abort v → L.le κ x.ret := by intro _ h; cases h) :
    C1 O P κ x cs ⟨r, pre, []⟩ := ⟨hpre, hr, hf, OpsIn.nil _ _, ha⟩

theorem C1.endorse {O P κ x cs} {o : Out} (d : Dec) (hκ : κ.a ≤ 1) (h : C1 O P κ x cs o) :
    C1 O P κ x cs ⟨o.r, .endorse d :: o.tr, o.ops⟩ := by
  refine ⟨fun hl => ?_, h.dret, h.dfail, h.opsin, h.dab⟩
  cases O with
  | int => exact absurd (show low .int κ by simp [low]; omega) hl
  | conf _ => simp [proj, h.quiet hl]

theorem endorse_quiet {O P κ} (d : Dec) (hκ : κ.a ≤ 1) : ¬ low O κ → projT O P [.endorse d] = [] := by
  intro hl
  cases O with
  | int => exact absurd (show low .int κ by simp [low]; omega) hl
  | conf _ => simp [proj]

theorem loop_le {κ base : L} {g : L → Option L} {k : L} (hb : L.le κ base)
    (hg : ∀ k' k'', g k' = some k'' → L.le base k'') (h : iter4 g base = some k) : L.le κ k :=
  L.le_trans hb (iter4_le hg h)

/-- **Confinamento.** Sob um contexto que o observador não vê, nada observável acontece; e toda
saída tomada depende do contexto. -/
theorem confine (O : Obs) (o : Orc) (P : Prog) : ∀ (n : Nat) (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex)
    (r : Res) (ρ : Env), chk P capt Γ κ e = some r → Bound Γ ρ → C1 O P κ r.x r.cs (eval o P n ρ e) := by
  intro n
  induction n with
  | zero => intro _ _ _ _ _ _ _ _; exact ⟨fun _ => rfl, (fun _ h => by cases h), (fun _ h => by cases h), OpsIn.nil _ _,
    (fun _ h => by cases h)⟩
  | succ n ih =>
    intro capt Γ κ e r ρ h hb
    cases e with
    | atom a =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨l, hl, rfl⟩ := h
      obtain ⟨v, hv⟩ := At.ev_some hb hl
      simp only [eval, hv]; exact C1.norm v
    | let_ x e b =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨r1, h1, r2, h2, rfl⟩ := h
      simp only [eval]
      exact C1.seq (ih _ _ _ _ _ _ h1 hb) (fun v _ => ih _ _ _ _ _ _ h2 (hb.cons x r1.l v)) (L.le_join_l _ _)
    | prim op as =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨ls, hls, rfl⟩ := h
      obtain ⟨vs, hvs, _⟩ := evAll_some hb hls
      simp only [eval, hvs]
      split
      · exact C1.norm _
      · exact C1.failOut _ (L.le_join_l _ _)
    | call t as =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨td, htd, ls, hls, cs, hcs, h⟩ := h
      split at h
      · next hok =>
        cases h
        obtain ⟨vs, hvs, _⟩ := evAll_some hb hls
        simp only [eval, hvs, htd]
        have hq : ¬ low O κ → projT O P [.call t vs] = [] := fun hl => by
          simp [proj_call_none htd (unseen_of_high hok (L.le_refl _) hl)]
        -- a operação compensável fica registrada se foi aplicada, aceita ou não pelo runtime
        have hreg : OpsIn P cs (match td.comp with | some _ => [(t, vs)] | none => []) := by
          unfold compCs at hcs
          split at hcs
          · next hc => simp only [hc]; exact OpsIn.nil _ _
          · next c hc =>
            simp only [hc]
            split at hcs
            · next cd hcd =>
              split at hcs
              · cases hcs
                intro op hop; simp at hop; subst hop
                exact ⟨c, cd, ls, κ, by simp [htd, hc], hcd, by simp⟩
              · cases hcs
            · cases hcs
        split
        · split
          · split
            · exact ⟨hq, (fun _ h => by cases h), (fun _ h => by cases h), hreg, (fun _ h => by cases h)⟩
            · exact ⟨hq, (fun _ h => by cases h), (fun _ _ => L.le_join_l _ _), hreg, (fun _ h => by cases h)⟩
          · exact ⟨hq, (fun _ h => by cases h), (fun _ _ => L.le_join_l _ _), OpsIn.nil _ _, (fun _ h => by cases h)⟩
        · exact C1.failOut _ (L.le_join_l _ _)
      · cases h
    | ite c t f =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨lc, hlc, rt, ht, rf, hf, rfl⟩ := h
      obtain ⟨v, hv⟩ := At.ev_some hb hlc
      simp only [eval, hv]
      have hk : L.le κ (κ ⋓ lc) := L.le_join_l _ _
      split
      · exact ((ih _ _ _ _ _ _ ht hb).down hk).weak (L.le_join_l _ _) (by simp [L.le]; omega)
          (fun e he => List.mem_append_left _ he)
      · exact ((ih _ _ _ _ _ _ hf hb).down hk).weak (L.le_join_r _ _) (by simp [L.le]; omega)
          (fun e he => List.mem_append_right _ he)
      · exact C1.failOut _ (by simp [L.le]; omega)
    | ret a =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨l, hl, rfl⟩ := h
      obtain ⟨v, hv⟩ := At.ev_some hb hl
      simp only [eval, hv]
      exact C1.leaf _ (fun _ _ => L.le_refl _) (fun _ h => by cases h)
    | infer m as =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨ls, hls, rfl⟩ := h
      obtain ⟨vs, hvs, _⟩ := evAll_some hb hls
      simp only [eval, hvs]; exact C1.norm _
    | sample d =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨ld, hld, rfl⟩ := h
      obtain ⟨v, hv⟩ := At.ev_some hb hld
      simp only [eval, hv]
      have hf : L.le κ (κ ⋓ ⟨2, ld.b⟩) := L.le_join_l _ _
      split
      · split
        · exact C1.norm _
        · exact C1.failOut _ hf
        · exact C1.failOut _ hf
      · exact C1.failOut _ hf
    | refine x xd d pol k els body =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨ld, hld, h⟩ := h
      split at h
      · next hka =>
        simp only [Option.bind_eq_some_iff, Option.some.injEq] at h
        obtain ⟨re, he, rb, hbd, rfl⟩ := h
        obtain ⟨v, hv⟩ := At.ev_some hb hld
        simp only [eval, hv]
        have hkv : L.le κ ⟨κ.a, max κ.b ld.b⟩ := by simp [L.le]; omega
        have hkb : L.le κ (⟨κ.a, max κ.b ld.b⟩ ⋓ re.x.cont capt) := L.le_trans hkv (L.le_join_l _ _)
        have hfail : L.le κ (re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ) := L.le_join_r _ _
        split
        · split
          · exact C1.only _ (endorse_quiet _ hka) (fun _ h => by cases h) (fun _ _ => hfail)
          · next v' dr _ =>
            have hB := (ih _ _ _ _ _ _ hbd ((hb.cons x _ v').cons xd _ dr)).down hkb
            exact (hB.endorse _ hka).weak (L.le_join_r _ _) (by simp [L.le]; omega)
              (fun e he => List.mem_append_right _ he)
          · have hE := ((ih _ _ _ _ _ _ he hb).down hkv).endorse .exh hka
            exact (C1.seq hE (fun w _ => ih _ _ _ _ _ _ hbd ((hb.cons x _ w).cons xd _ _)) hkb).weak
              (by simp [X.join, L.le]) (by simp [X.join, L.le]; omega) (fun e he => he)
        · exact C1.only _ (endorse_quiet _ hka) (fun _ h => by cases h) (fun _ _ => hfail)
      · cases h
    | atomic rc body hf fx fb hc cx cb =>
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
        have hB := ih _ _ _ _ _ _ hbody hb
        have hkc : L.le κ (κ ⋓ rb.x.dec) := L.le_join_l _ _
        have hkr : L.le κ (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs) := by simp [L.le]; omega
        have hX : L.le κ (rb.x.fail ⋓ rf.x.fail ⋓ rcf.x.fail ⋓ (κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs)) :=
          L.le_trans hkr (L.le_join_r _ _)
        have hRet : L.le rb.x.ret (rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓
            (if body.mab then κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs else L.bot)) :=
          L.le_trans (L.le_trans (L.le_join_l _ _) (L.le_join_l _ _)) (L.le_join_l _ _)
        have hRf : L.le rf.x.ret (rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓
            (if body.mab then κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs else L.bot)) :=
          L.le_trans (L.le_trans (L.le_join_r _ _) (L.le_join_l _ _)) (L.le_join_l _ _)
        have hRcf : L.le rcf.x.ret (rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret ⋓
            (if body.mab then κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs else L.bot)) :=
          L.le_trans (L.le_join_r _ _) (L.le_join_l _ _)
        generalize (if body.mab = true then κ ⋓ rb.x.dec ⋓ rp.l ⋓ rp.x.dec ⋓ lcompOf rb.cs else L.bot) = I
          at hRet hRf hRcf ⊢
        simp only [eval]
        rcases hr : (eval o P n ρ body).r with v | v | m | _ | w
        · simp only []
          exact C1.only (.norm v) hB.quiet (fun _ h => by cases h) (fun _ h => by cases h) (fun _ h => by cases h)
        · simp only []
          exact C1.only (.ret v) hB.quiet (fun _ _ => L.le_trans (hB.dret v hr) hRet)
            (fun _ h => by cases h) (fun _ h => by cases h)
        · simp only []
          simp only [afterFail]
          generalize hcl : compL o P (eval o P n ρ body).ops = cl
          obtain ⟨ctr, bad⟩ := cl
          have hP := (ih _ _ _ _ _ _ hp hb).down hkc
          have hpre : ¬ low O κ → projT O P ((eval o P n ρ body).tr ++ ctr ++ (eval o P n ρ rc).tr) = [] := by
            intro hl
            have hct : projT O P ctr = [] := by
              have := projT_compL O P o (eval o P n ρ body).ops
              rw [hcl] at this; rw [this, projOps_quiet hB.opsin (chk_cs P _ _ _ _ _ hbody) hl]; rfl
            simp [hB.quiet hl, hct, hP.quiet hl]
          simp only
          repeat' split
          all_goals first
            | (refine C1.only _ hpre ?_ (fun _ _ => hX) ?_ <;> intro _ h <;> cases h)
            | (refine (C1.pre hpre ((ih _ _ _ _ _ _ hrf (hb.cons fx _ m)).down hkr)).weak hRf ?_
                (fun e he => List.mem_append_left _ he); simp [L.le]; omega)
            | (refine (C1.pre hpre ((ih _ _ _ _ _ _ hrcf (hb.cons cx _ _)).down hkr)).weak hRcf ?_
                (fun e he => List.mem_append_right _ he); simp [L.le]; omega)
        · simp only []
          exact C1.only .oof hB.quiet (fun _ h => by cases h) (fun _ h => by cases h) (fun _ h => by cases h)
        · simp only []
          simp only [afterAbort]
          generalize hcl : compL o P (eval o P n ρ body).ops = cl
          obtain ⟨ctr, bad⟩ := cl
          have hP := (ih _ _ _ _ _ _ hp hb).down hkc
          have hpre : ¬ low O κ → projT O P ((eval o P n ρ body).tr ++ ctr ++ (eval o P n ρ rc).tr) = [] := by
            intro hl
            have hct : projT O P ctr = [] := by
              have := projT_compL O P o (eval o P n ρ body).ops
              rw [hcl] at this; rw [this, projOps_quiet hB.opsin (chk_cs P _ _ _ _ _ hbody) hl]; rfl
            simp [hB.quiet hl, hct, hP.quiet hl]
          simp only
          repeat' split
          all_goals first
            | (refine C1.only _ hpre ?_ (fun _ _ => hX) ?_ <;> intro _ h <;> cases h <;> done)
            | (refine C1.only _ hpre ?_ ?_ (fun _ _ => L.le_trans (hB.dab w hr) hRet) <;> intro _ h <;> cases h <;> done)
            | (refine (C1.pre hpre ((ih _ _ _ _ _ _ hrcf (hb.cons cx _ _)).down hkr)).weak hRcf ?_
                (fun e he => List.mem_append_right _ he); simp [L.le]; omega)
      · cases h
    | await s c =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨k4, hk4, rc, hrc, h⟩ := h
      split at h
      · cases h
        simp only [eval]
        have hK : L.le κ k4 := loop_le (L.le_refl κ) (fun k' k'' hf => by
          simp only [Option.bind_eq_some_iff, Option.some.injEq] at hf
          obtain ⟨_, _, rfl⟩ := hf; simp [L.le]; omega) hk4
        exact C1.awaitL hK (ih _ _ _ _ _ _ hrc hb) _
      · cases h
    | for_ x xs b =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨ll, hll, k4, hk4, rc, hrc, h⟩ := h
      split at h
      · cases h
        obtain ⟨v, hv⟩ := At.ev_some hb hll
        simp only [eval, hv]
        have hK : L.le κ k4 := loop_le (L.le_join_l κ ll) (fun k' k'' hf => by
          simp only [Option.bind_eq_some_iff, Option.some.injEq] at hf
          obtain ⟨_, _, rfl⟩ := hf; simp [L.le]; omega) hk4
        split
        · exact C1.forL hK (fun w => ih _ _ _ _ _ _ hrc (hb.cons _ _ w)) _
        · exact C1.failOut _ (L.le_trans hK (L.le_join_r _ _))
      · cases h
    | quant q x xs b =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨ll, hll, k4, hk4, rc, hrc, h⟩ := h
      split at h
      · cases h
        obtain ⟨v, hv⟩ := At.ev_some hb hll
        simp only [eval, hv]
        have hK : L.le κ k4 := loop_le (L.le_join_l κ ll) (fun k' k'' hf => by
          simp only [Option.bind_eq_some_iff, Option.some.injEq] at hf
          obtain ⟨_, _, rfl⟩ := hf; simp [L.le]; omega) hk4
        split
        · exact C1.quantL hK (fun w => ih _ _ _ _ _ _ hrc (hb.cons _ _ w)) _ _
        · exact C1.failOut _ (L.le_trans hK (by simp [L.le]; omega))
      · cases h
    | kcall t as pv hh =>
      simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
      obtain ⟨td, htd, ls, hls, cs, hcs, h⟩ := h
      split at h
      · next hok =>
        cases h
        simp only [Bool.and_eq_true] at hok
        obtain ⟨hok1, _⟩ := hok
        obtain ⟨vs, hvs, _⟩ := evAll_some hb hls
        simp only [eval, hvs, htd]
        have hq : ¬ low O κ → projT O P [.call t vs] = [] := fun hl => by
          simp [proj_call_none htd (unseen_of_high hok1 (L.le_refl _) hl)]
        have hreg : OpsIn P cs (regOf td t vs) := by
          unfold compCs at hcs
          unfold regOf
          split at hcs
          · next hc => simp only [hc]; exact OpsIn.nil _ _
          · next c hc =>
            simp only [hc]
            split at hcs
            · next cd hcd =>
              split at hcs
              · cases hcs
                intro op hop; simp at hop; subst hop
                exact ⟨c, cd, ls, κ, by simp [htd, hc], hcd, by simp⟩
              · cases hcs
            · cases hcs
        have hfl : L.le κ (κ ⋓ L.joins ls) := L.le_join_l _ _
        generalize regOf td t vs = reg at hreg ⊢
        by_cases hrq : (!td.req || o.req t vs) = true
        · rw [if_pos hrq]
          by_cases hu : o.unk t vs = true
          · rw [if_pos hu]
            refine ⟨fun hl => projT_keyed_none htd (unseen_of_high hok1 (L.le_refl _) hl) vs _
              (unkOut_tr o t vs pv hh _), fun v hv => absurd hv (unkOut_ret o t vs pv hh _ v),
              fun _ _ => hfl, ?_, fun w hw => ?_⟩
            · rcases unkOut_ops o t vs pv hh reg with he | he
              · rw [he]; exact hreg
              · rw [he]; exact OpsIn.nil _ _
            · simp only [unkOut_abort o t vs pv hh _ w hw, if_true]; exact hfl
          · rw [if_neg hu]
            cases o.tool t vs with
            | some v =>
              simp only []
              by_cases hk : o.ack t vs = true
              · rw [if_pos hk]
                exact ⟨hq, (fun _ h => by cases h), (fun _ h => by cases h), hreg, (fun _ h => by cases h)⟩
              · rw [if_neg hk]
                exact ⟨hq, (fun _ h => by cases h), (fun _ _ => hfl), hreg, (fun _ h => by cases h)⟩
            | none => exact ⟨hq, (fun _ h => by cases h), (fun _ _ => hfl), OpsIn.nil _ _, (fun _ h => by cases h)⟩
        · rw [if_neg hrq]; exact C1.failOut _ (L.le_join_l _ _)
      · cases h

end Aletheia.Flow

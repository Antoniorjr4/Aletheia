import Aletheia.Flow.NI
import Aletheia.Flow.NoRet

/-! # Decisão 1: a falha do provedor só suprime (duas execuções)

Uma cópia da prova de `NI.lean` (namespace `Aletheia.Flow.S`), com um invariante mais forte: os
traços vistos estão em `Sup` (`Lemmas.lean`) em vez de iguais ou divergentes numa decisão qualquer.
A diferença está no evento `err` do `refine` (o modelo falhou, ou o operando não é rascunho,
R0105): o publicado deixa o traço livre depois dele; aqui, o lado que falhou só pode ter o que
`Sup` permite. O verificador (`chk`), a semântica (`eval`), o observador e as hipóteses
(`Resp`, `LowEq`, `Normal`) são os de `NI.lean`, mais `atomicNoRet` (`NoRet.lean`). O teorema
publicado e `NI.lean` não mudam. A prova é copiada, e não generalizada no lugar, para que o
publicado continue com a prova revisada. -/

namespace Aletheia.Flow.S

/-! ## Sem `return`, sem saída por `return` (o único uso de `atomicNoRet`) -/

/-- O desfecho não é um `return`. -/
def NR (o : Out) : Prop := ∀ v, o.r ≠ .ret v

theorem NR.seq {o : Out} {k : V → Out} (h : NR o) (hk : ∀ v, NR (k v)) : NR (o.seq k) := by
  intro w
  unfold Out.seq
  cases e : o.r with
  | norm v => exact hk v w
  | ret v => exact absurd e (h v)
  | fail _ => simp
  | oof => simp

theorem NR.failOut (m : V) : NR (failOut m) := by intro _; simp [Aletheia.Flow.failOut]

theorem NR.forL {ev : Env → Ex → Out} {b : Ex} (h : ∀ ρ, NR (ev ρ b)) (ρ : Env) (x : String) :
    ∀ vs, NR (Aletheia.Flow.forL ev ρ x b vs)
  | [] => by intro _; simp [Aletheia.Flow.forL]
  | v :: vs => by
    unfold Aletheia.Flow.forL
    exact (h _).seq (fun _ => NR.forL h ρ x vs)

theorem NR.quantL {ev : Env → Ex → Out} {b : Ex} (h : ∀ ρ, NR (ev ρ b)) (ρ : Env) (q : QOp)
    (x : String) : ∀ vs acc, NR (Aletheia.Flow.quantL ev ρ q x b vs acc)
  | [], acc => by intro _; simp [Aletheia.Flow.quantL]
  | v :: vs, acc => by
    unfold Aletheia.Flow.quantL
    refine (h _).seq (fun r => ?_)
    split
    · intro _; simp
    · intro _; simp
    · exact NR.quantL h _ _ _ _ _
    · exact NR.quantL h _ _ _ _ _
    · exact NR.quantL h _ _ _ _ _
    · exact NR.failOut _

theorem NR.awaitL {ev : Env → Ex → Out} {c : Ex} (h : ∀ ρ, NR (ev ρ c)) (ρ : Env) :
    ∀ k, NR (Aletheia.Flow.awaitL ev ρ c k)
  | 0 => NR.failOut _
  | k + 1 => by
    unfold Aletheia.Flow.awaitL
    refine (h _).seq (fun r => ?_)
    split
    · intro _; simp
    · exact NR.awaitL h ρ k
    · exact NR.failOut _

theorem NR.afterFail {o : Orc} {P : Prog} {ev : Env → Ex → Out} {fb cb : Ex}
    (hfb : ∀ ρ, NR (ev ρ fb)) (hcb : ∀ ρ, NR (ev ρ cb)) (ρ : Env) (m : V) (ob : Out) (rc : Ex)
    (hf : Bool) (fx : String) (hc : Bool) (cx : String) :
    NR (Aletheia.Flow.afterFail o P ev ρ m ob rc hf fx fb hc cx cb) := by
  intro w
  unfold Aletheia.Flow.afterFail
  dsimp only
  repeat' split
  all_goals first | exact hfb _ w | exact hcb _ w | simp

/-- Sem `return`, a execução não sai por `return`. -/
theorem eval_NR (o : Orc) (P : Prog) : ∀ (n : Nat) (ρ : Env) (e : Ex), noRet e = true →
    NR (eval o P n ρ e) := by
  intro n
  induction n with
  | zero => intro _ _ _ _; simp [eval]
  | succ n ih =>
    intro ρ e he
    cases e with
    | atom a => intro _; simp only [eval]; split <;> simp [Aletheia.Flow.failOut]
    | let_ x e b =>
      simp only [noRet, Bool.and_eq_true] at he
      simp only [eval]; exact (ih _ _ he.1).seq (fun _ => ih _ _ he.2)
    | prim op as =>
      intro _; simp only [eval]; split
      · simp [Aletheia.Flow.failOut]
      · split <;> simp [Aletheia.Flow.failOut]
    | call t as =>
      intro _; simp only [eval]; split
      · split
        · split
          · split <;> simp
          · simp
        · simp [Aletheia.Flow.failOut]
      · simp [Aletheia.Flow.failOut]
    | ite c t f =>
      simp only [noRet, Bool.and_eq_true] at he
      simp only [eval]; split
      · exact ih _ _ he.1
      · exact ih _ _ he.2
      · exact NR.failOut _
    | ret a => simp [noRet] at he
    | infer m as => intro _; simp only [eval]; split <;> simp [Aletheia.Flow.failOut]
    | sample d =>
      intro _; simp only [eval]; split
      · split <;> simp [Aletheia.Flow.failOut]
      · simp [Aletheia.Flow.failOut]
    | refine x xd d pol k els body =>
      simp only [noRet, Bool.and_eq_true] at he
      simp only [eval]; split
      · split
        · intro _; simp
        · intro w; exact ih _ _ he.2 w
        · refine NR.seq (o := ⟨_, _, _⟩) (fun w => ?_) (fun _ => ih _ _ he.2)
          exact ih _ _ he.1 w
      · intro _; simp
    | atomic rc body hf fx fb hc cx cb =>
      simp only [noRet, Bool.and_eq_true] at he
      obtain ⟨⟨hb, hfb⟩, hcb⟩ := he
      intro w; simp only [eval]
      split
      · simp
      · next v e => exact absurd e (ih _ _ hb v)
      · simp
      · exact NR.afterFail (fun _ => ih _ _ hfb) (fun _ => ih _ _ hcb) _ _ _ _ _ _ _ _ w
    | await s c =>
      simp only [noRet] at he
      simp only [eval]; exact NR.awaitL (fun _ => ih _ _ he) _ _
    | for_ x xs b =>
      simp only [noRet] at he
      simp only [eval]; split
      · exact NR.forL (fun _ => ih _ _ he) _ _ _
      · exact NR.failOut _
    | quant q x xs b =>
      simp only [noRet] at he
      simp only [eval]; split
      · exact NR.quantL (fun _ => ih _ _ he) _ _ _ _ _
      · exact NR.failOut _

/-! ## Relação entre os desfechos -/

def RelR (O : Obs) (l : L) (x : X) : R → R → Prop
  | .norm v₁, .norm v₂ => low O l → v₁ = v₂
  | .fail m₁, .fail m₂ => low O x.fail → m₁ = m₂
  | .ret _, .ret _ => True
  | .oof, _ => True
  | _, .oof => True
  | .norm _, .ret _ => ¬ low O x.ret
  | .ret _, .norm _ => ¬ low O x.ret
  | .norm _, .fail _ => ¬ low O x.fail
  | .fail _, .norm _ => ¬ low O x.fail
  | .ret _, .fail _ => ¬ low O x.ret
  | .fail _, .ret _ => ¬ low O x.ret

def isFail : R → Prop
  | .fail _ => True
  | _ => False

/-- As duas execuções em passo: eventos vistos relacionados por `Sup` (iguais, ou com uma falha do
provedor que só suprimiu), desfechos relacionados. -/
structure Lock (O : Obs) (P : Prog) (r : Res) (o₁ o₂ : Out) : Prop where
  tr : Sup (projT O P o₁.tr) (projT O P o₂.tr)
  pops : low O r.x.dec → projOps O P o₁.ops = projOps O P o₂.ops
  ops : low O (lcompOf r.cs) → o₁.ops = o₂.ops
  rel : RelR O r.l r.x o₁.r o₂.r

/-- O lado 1 falhou logo depois de uma falha do provedor (`err`), com a decisão de falhar não
visível; o lado 2 tomou uma decisão auditada no mesmo ponto e continuou. -/
structure PendL (O : Obs) (P : Prog) (r : Res) (o₁ o₂ : Out) : Prop where
  int : O = .int
  fail : isFail o₁.r
  hi : ¬ low O r.x.fail
  tr : PendS (projT O P o₁.tr) (projT O P o₂.tr)

/-- O simétrico: o lado 2 falhou. -/
structure PendR (O : Obs) (P : Prog) (r : Res) (o₁ o₂ : Out) : Prop where
  int : O = .int
  fail : isFail o₂.r
  hi : ¬ low O r.x.fail
  tr : PendS (projT O P o₂.tr) (projT O P o₁.tr)

/-- Divergência: numa decisão auditada (o resto é livre), ou uma falha do provedor pendente. -/
def Div (O : Obs) (P : Prog) (r : Res) (o₁ o₂ : Out) : Prop :=
  (O = .int ∧ EDivS (projT O P o₁.tr) (projT O P o₂.tr)) ∨ PendL O P r o₁ o₂ ∨ PendR O P r o₁ o₂

def Agree (O : Obs) (P : Prog) (capt : Bool) (r : Res) (o₁ o₂ : Out) : Prop :=
  Lock O P r o₁ o₂ ∨ Div O P r o₁ o₂ ∨
  (capt = false ∧ (isFail o₁.r ∨ isFail o₂.r)) ∨ (o₁.r = .oof ∨ o₂.r = .oof)

/-! ## Lemas de rótulo -/

theorem X.dec_ret (x : X) : L.le x.ret x.dec := L.le_join_l _ _
theorem X.dec_fail (x : X) : L.le x.fail x.dec := L.le_join_r _ _

theorem not_low_up {O : Obs} {a b : L} (h : L.le a b) (ha : ¬ low O a) : ¬ low O b :=
  fun hb => ha (low_of_le h hb)

theorem RelR.mono {O l l' x x' r₁ r₂} (h : RelR O l x r₁ r₂) (hl : L.le l l') (hr : L.le x.ret x'.ret)
    (hf : L.le x.fail x'.fail) : RelR O l' x' r₁ r₂ := by
  have hd : L.le x.dec x'.dec := by simp [X.dec, L.le] at *; omega
  cases r₁ <;> cases r₂ <;> simp only [RelR] at h ⊢
  all_goals first
    | exact fun h' => h (low_of_le hl h')
    | exact fun h' => h (low_of_le hf h')
    | exact not_low_up hr h
    | exact not_low_up hf h
    | exact not_low_up hd h
    | trivial

theorem RelR.refl (O l x) : ∀ r, RelR O l x r r
  | .norm _ => fun _ => rfl
  | .fail _ => fun _ => rfl
  | .ret _ => trivial
  | .oof => trivial

/-- Quando um lado saiu por `return` com dependência que o observador não vê. -/
theorem RelR.ret_r {O l x} (h : ¬ low O x.ret) (r : R) (v : V) : RelR O l x r (.ret v) := by
  cases r <;> simp only [RelR] <;> first | exact h | trivial
theorem RelR.ret_l {O l x} (h : ¬ low O x.ret) (r : R) (v : V) : RelR O l x (.ret v) r := by
  cases r <;> simp only [RelR] <;> first | exact h | trivial
/-- O lado que continua, contra o lado que falhou com dependência não visível. -/
theorem RelR.fail_r' {O l x κ} {r : R} (h : ¬ low O x.fail) (hk : ¬ low O κ)
    (hret : ∀ w, r = .ret w → L.le κ x.ret) (m : V) : RelR O l x r (.fail m) := by
  cases r with
  | norm _ => exact h
  | ret w => exact not_low_up (hret w rfl) hk
  | fail _ => exact fun h' => absurd h' h
  | oof => trivial
theorem RelR.fail_l' {O l x κ} {r : R} (h : ¬ low O x.fail) (hk : ¬ low O κ)
    (hret : ∀ w, r = .ret w → L.le κ x.ret) (m : V) : RelR O l x (.fail m) r := by
  cases r with
  | norm _ => exact h
  | ret w => exact not_low_up (hret w rfl) hk
  | fail _ => exact fun h' => absurd h' h
  | oof => trivial

theorem lcompOf_append (a b : List (Tool × List L × L)) : lcompOf (a ++ b) = lcompOf a ⋓ lcompOf b := by
  induction a with
  | nil =>
    show lcompOf b = L.bot ⋓ lcompOf b
    cases lcompOf b; simp [L.join, L.bot]
  | cons e a ih =>
    simp only [lcompOf, List.map, List.cons_append, L.joins] at ih ⊢
    rw [ih]; simp [L.join, Nat.max_assoc]

theorem le_lcompOf {cs : List (Tool × List L × L)} {e} (h : e ∈ cs) : L.le e.2.2 (lcompOf cs) :=
  L.le_trans (L.le_join_r _ _) (L.le_joins (List.mem_map.mpr ⟨e, h, rfl⟩))

theorem ops_nil {O P cs ops κ} (hin : OpsIn P cs ops) (hcs : CsOk κ cs) (hκ : ¬ low O κ)
    (hl : low O (lcompOf cs)) : ops = [] := by
  cases ops with
  | nil => rfl
  | cons op _ =>
    obtain ⟨_, _, ls, k, _, _, h3⟩ := hin op (by simp)
    exact absurd (low_of_le (L.le_trans (hcs _ h3).2 (le_lcompOf h3)) hl) hκ

/-! ## Combinadores -/

/-- Dois trechos silenciosos: sob um contexto que o observador não vê. -/
theorem Agree.quiet {O P capt r o₁ o₂ κh} (h₁ : C1 O P κh r.x r.cs o₁) (h₂ : C1 O P κh r.x r.cs o₂)
    (hcs : CsOk κh r.cs) (hκ : ¬ low O κh)
    (hv : ∀ v₁ v₂, o₁.r = .norm v₁ → o₂.r = .norm v₂ → low O r.l → v₁ = v₂) :
    Agree O P capt r o₁ o₂ := by
  refine .inl ⟨by rw [h₁.quiet hκ, h₂.quiet hκ]; exact .nil, fun _ => ?_, fun hl => ?_, ?_⟩
  · rw [projOps_quiet h₁.opsin hcs hκ, projOps_quiet h₂.opsin hcs hκ]
  · rw [ops_nil h₁.opsin hcs hκ hl, ops_nil h₂.opsin hcs hκ hl]
  · have hr₁ := h₁.dret; have hr₂ := h₂.dret; have hf₁ := h₁.dfail; have hf₂ := h₂.dfail
    cases e₁ : o₁.r <;> cases e₂ : o₂.r <;> simp only [RelR]
    all_goals first
      | trivial
      | exact hv _ _ e₁ e₂
      | exact fun h => absurd (low_of_le (hf₁ _ e₁) h) hκ
      | exact not_low_up (hr₁ _ e₁) hκ
      | exact not_low_up (hr₂ _ e₂) hκ
      | exact not_low_up (hf₁ _ e₁) hκ
      | exact not_low_up (hf₂ _ e₂) hκ
      | exact not_low_up (L.le_trans (hr₁ _ e₁) (X.dec_ret _)) hκ
      | exact not_low_up (L.le_trans (hf₁ _ e₁) (X.dec_fail _)) hκ

theorem seq_tr (o : Out) (k : V → Out) : ∃ s, (o.seq k).tr = o.tr ++ s := by
  unfold Out.seq; split
  · exact ⟨_, rfl⟩
  · exact ⟨[], by simp⟩

theorem seq_fail {o : Out} (k : V → Out) (h : isFail o.r) : isFail (o.seq k).r := by
  unfold Out.seq; split
  · next v hv => rw [hv] at h; cases h
  · exact h

theorem seq_oof {o : Out} (k : V → Out) (h : o.r = .oof) : (o.seq k).r = .oof := by
  unfold Out.seq; split
  · next v hv => rw [hv] at h; cases h
  · exact h

theorem seq_of_fail {o : Out} (k : V → Out) (h : isFail o.r) : o.seq k = o := by
  obtain ⟨r, tr, ops⟩ := o
  cases r <;> simp_all [Out.seq, isFail]

/-- `Div` só depende do desfecho e do traço: com prefixos relacionados por `Sup`, continua. -/
theorem Div.pre' {O P r o₁ o₂ o₁' o₂'} (h : Div O P r o₁ o₂) {p₁ p₂ : List SEv} (ha : Sup p₁ p₂)
    (h₁ : projT O P o₁'.tr = p₁ ++ projT O P o₁.tr) (h₂ : projT O P o₂'.tr = p₂ ++ projT O P o₂.tr)
    (hr₁ : o₁'.r = o₁.r) (hr₂ : o₂'.r = o₂.r) : Div O P r o₁' o₂' := by
  rcases h with ⟨hO, hE⟩ | ⟨hO, hf, hi, hp⟩ | ⟨hO, hf, hi, hp⟩
  · exact .inl ⟨hO, by rw [h₁, h₂]; exact hE.pre ha⟩
  · exact .inr (.inl ⟨hO, by rw [hr₁]; exact hf, hi, by rw [h₁, h₂]; exact hp.pre ha⟩)
  · exact .inr (.inr ⟨hO, by rw [hr₂]; exact hf, hi, by rw [h₁, h₂]; exact hp.pre ha.symm⟩)

theorem Div.weak {O P r r' o₁ o₂} (h : Div O P r o₁ o₂) (hf : L.le r.x.fail r'.x.fail) :
    Div O P r' o₁ o₂ := by
  rcases h with h | ⟨hO, hf', hi, hp⟩ | ⟨hO, hf', hi, hp⟩
  · exact .inl h
  · exact .inr (.inl ⟨hO, hf', not_low_up hf hi, hp⟩)
  · exact .inr (.inr ⟨hO, hf', not_low_up hf hi, hp⟩)

/-- Depois de uma divergência, o resto: o lado que falhou não continua; o outro, sim. -/
theorem Div.seq {O P r r'} {o₁ o₂ : Out} {k₁ k₂ : V → Out} (h : Div O P r o₁ o₂)
    (hf : L.le r.x.fail r'.x.fail) : Div O P r' (o₁.seq k₁) (o₂.seq k₂) := by
  obtain ⟨s₁, e₁⟩ := seq_tr o₁ k₁; obtain ⟨s₂, e₂⟩ := seq_tr o₂ k₂
  rcases h with ⟨hO, hE⟩ | ⟨hO, hf', hi, hp⟩ | ⟨hO, hf', hi, hp⟩
  · exact .inl ⟨hO, by rw [e₁, e₂, projT_append, projT_append]; exact hE.app _ _⟩
  · rw [seq_of_fail k₁ hf']
    exact .inr (.inl ⟨hO, hf', not_low_up hf hi, by rw [e₂, projT_append]; exact hp.ext _⟩)
  · rw [seq_of_fail k₂ hf']
    exact .inr (.inr ⟨hO, hf', not_low_up hf hi, by rw [e₁, projT_append]; exact hp.ext _⟩)

/-- Agree depois de uma divergência, falha não capturada ou combustível esgotado no primeiro trecho. -/
theorem Agree.seq_early {O P capt} {r r' : Res} {o₁ o₂ : Out} {k₁ k₂ : V → Out}
    (hfl : L.le r.x.fail r'.x.fail)
    (h : Div O P r o₁ o₂ ∨ (capt = false ∧ (isFail o₁.r ∨ isFail o₂.r)) ∨
      (o₁.r = .oof ∨ o₂.r = .oof)) :
    Agree O P capt r' (o₁.seq k₁) (o₂.seq k₂) := by
  rcases h with h | ⟨hc, h | h⟩ | h | h
  · exact .inr (.inl (h.seq hfl))
  · exact .inr (.inr (.inl ⟨hc, .inl (seq_fail _ h)⟩))
  · exact .inr (.inr (.inl ⟨hc, .inr (seq_fail _ h)⟩))
  · exact .inr (.inr (.inr (.inl (seq_oof _ h))))
  · exact .inr (.inr (.inr (.inr (seq_oof _ h))))

theorem RelR.mono_nn {O l l' x x' r₁ r₂} (h : RelR O l x r₁ r₂)
    (hn : ∀ v₁ v₂, r₁ = .norm v₁ → r₂ = .norm v₂ → False) (hr : L.le x.ret x'.ret)
    (hf : L.le x.fail x'.fail) : RelR O l' x' r₁ r₂ := by
  have hd : L.le x.dec x'.dec := by simp [X.dec, L.le] at *; omega
  cases r₁ <;> cases r₂ <;> simp only [RelR] at h ⊢
  all_goals first
    | exact (hn _ _ rfl rfl).elim
    | exact fun h' => h (low_of_le hf h')
    | exact not_low_up hr h
    | exact not_low_up hf h
    | exact not_low_up hd h
    | trivial

theorem le_cont_ret (capt : Bool) (x : X) : L.le x.ret (x.cont capt) := by
  unfold X.cont; split
  · exact X.dec_ret x
  · exact L.le_refl _

theorem le_join_ret (x₁ x₂ : X) : L.le x₁.ret (x₁.join x₂).ret := L.le_join_l _ _
theorem le_join_fail (x₁ x₂ : X) : L.le x₁.fail (x₁.join x₂).fail := L.le_join_l _ _
theorem le_join_dec₁ (x₁ x₂ : X) : L.le x₁.dec (x₁.join x₂).dec := by simp [X.dec, X.join, L.le]; omega
theorem le_join_dec₂ (x₁ x₂ : X) : L.le x₂.dec (x₁.join x₂).dec := by simp [X.dec, X.join, L.le]; omega

/-- **Sequência.** A continuação é conferida sob um contexto que contém a dependência das saídas
do primeiro trecho. -/
theorem Agree.seq {O P capt} {l₁ l₂ : L} {x₁ x₂ : X} {cs₁ cs₂} {κ₂ : L} {o₁ o₂ : Out}
    {k₁ k₂ : V → Out}
    (hA : Agree O P capt ⟨l₁, x₁, cs₁⟩ o₁ o₂)
    (hK : ∀ v₁ v₂, (low O l₁ → v₁ = v₂) → Agree O P capt ⟨l₂, x₂, cs₂⟩ (k₁ v₁) (k₂ v₂))
    (hC₁ : ∀ v, C1 O P κ₂ x₂ cs₂ (k₁ v)) (hC₂ : ∀ v, C1 O P κ₂ x₂ cs₂ (k₂ v))
    (hcs : CsOk κ₂ cs₂) (hc : L.le (x₁.cont capt) κ₂) :
    Agree O P capt ⟨l₂, x₁.join x₂, cs₁ ++ cs₂⟩ (o₁.seq k₁) (o₂.seq k₂) := by
  refine hA.elim (fun hL => ?_) (fun h => Agree.seq_early (r := ⟨l₁, x₁, cs₁⟩) (le_join_fail x₁ x₂) h)
  obtain ⟨htr, hpo, hop, hrel⟩ := hL
  simp only at htr hpo hop hrel
  -- o primeiro trecho saiu de forma diferente: a continuação é silenciosa
  have quietK : ∀ v, ¬ low O (x₁.cont capt) → projT O P (k₁ v).tr = [] ∧ projT O P (k₂ v).tr = [] ∧
      (low O (lcompOf cs₂) → (k₁ v).ops = [] ∧ (k₂ v).ops = []) := by
    intro v hn
    have hk : ¬ low O κ₂ := not_low_up hc hn
    exact ⟨(hC₁ v).quiet hk, (hC₂ v).quiet hk,
      fun hl => ⟨ops_nil (hC₁ v).opsin hcs hk hl, ops_nil (hC₂ v).opsin hcs hk hl⟩⟩
  have lc : low O (lcompOf (cs₁ ++ cs₂)) → low O (lcompOf cs₁) ∧ low O (lcompOf cs₂) := by
    rw [lcompOf_append, low_join]; exact id
  cases e₁ : o₁.r with
  | oof => exact Agree.seq_early (r := ⟨l₁, x₁, cs₁⟩) (le_join_fail x₁ x₂) (.inr (.inr (.inl e₁)))
  | norm v₁ =>
    cases e₂ : o₂.r with
    | oof => exact Agree.seq_early (r := ⟨l₁, x₁, cs₁⟩) (le_join_fail x₁ x₂) (.inr (.inr (.inr e₂)))
    | norm v₂ =>
      simp only [RelR, e₁, e₂] at hrel
      simp only [Out.seq, e₁, e₂]
      rcases hK v₁ v₂ hrel with ⟨h2tr, h2po, h2op, h2rel⟩ | hE | ⟨hc', hf⟩ | ho
      · refine .inl ⟨by simp only [projT_append]; exact htr.app h2tr, fun hd => ?_, fun hl => ?_, ?_⟩
        · simp [hpo (low_of_le (le_join_dec₁ _ _) hd), h2po (low_of_le (le_join_dec₂ _ _) hd)]
        · rw [hop (lc hl).1, h2op (lc hl).2]
        · exact h2rel.mono (L.le_refl _) (L.le_join_r _ _) (L.le_join_r _ _)
      · exact .inr (.inl ((hE.weak (r' := ⟨l₂, x₁.join x₂, cs₁ ++ cs₂⟩) (L.le_join_r _ _)).pre' htr
          (by simp only [projT_append]) (by simp only [projT_append]) rfl rfl))
      · exact .inr (.inr (.inl ⟨hc', hf⟩))
      · exact .inr (.inr (.inr ho))
    | ret v₂ =>
      simp only [RelR, e₁, e₂] at hrel
      have hn : ¬ low O (x₁.cont capt) := not_low_up (le_cont_ret capt x₁) hrel
      obtain ⟨q₁, _, qo⟩ := quietK v₁ hn
      simp only [Out.seq, e₁, e₂]
      refine .inl ⟨by simp only [projT_append, q₁, List.append_nil]; exact htr, fun hd => ?_, fun hl => ?_, ?_⟩
      · exact absurd (low_of_le (L.le_trans (X.dec_ret _) (le_join_dec₁ _ _)) hd) hrel
      · rw [hop (lc hl).1, (qo (lc hl).2).1]; simp
      · exact RelR.ret_r (not_low_up (le_join_ret _ _) hrel) _ _
    | fail m₂ =>
      simp only [RelR, e₁, e₂] at hrel
      cases capt
      · exact .inr (.inr (.inl ⟨rfl, .inr (seq_fail _ (by rw [e₂]; trivial))⟩))
      · have hn : ¬ low O (x₁.cont true) := not_low_up (by unfold X.cont; exact X.dec_fail _) hrel
        obtain ⟨q₁, _, qo⟩ := quietK v₁ hn
        simp only [Out.seq, e₁, e₂]
        refine .inl ⟨by simp only [projT_append, q₁, List.append_nil]; exact htr, fun hd => ?_, fun hl => ?_, ?_⟩
        · exact absurd (low_of_le (L.le_trans (X.dec_fail _) (le_join_dec₁ _ _)) hd) hrel
        · rw [hop (lc hl).1, (qo (lc hl).2).1]; simp
        · exact RelR.fail_r' (not_low_up (le_join_fail _ _) hrel) (not_low_up hc hn)
            (fun w hw => L.le_trans ((hC₁ v₁).dret w hw) (L.le_join_r _ _)) _
  | ret v₁ =>
    cases e₂ : o₂.r with
    | oof => exact Agree.seq_early (r := ⟨l₁, x₁, cs₁⟩) (le_join_fail x₁ x₂) (.inr (.inr (.inr e₂)))
    | norm v₂ =>
      simp only [RelR, e₁, e₂] at hrel
      have hn : ¬ low O (x₁.cont capt) := not_low_up (le_cont_ret capt x₁) hrel
      obtain ⟨_, q₂, qo⟩ := quietK v₂ hn
      simp only [Out.seq, e₁, e₂]
      refine .inl ⟨by simp only [projT_append, q₂, List.append_nil]; exact htr, fun hd => ?_, fun hl => ?_, ?_⟩
      · exact absurd (low_of_le (L.le_trans (X.dec_ret _) (le_join_dec₁ _ _)) hd) hrel
      · rw [hop (lc hl).1, (qo (lc hl).2).2]; simp
      · exact RelR.ret_l (not_low_up (le_join_ret _ _) hrel) _ _
    | _ =>
      simp only [Out.seq, e₁, e₂]
      refine .inl ⟨htr, fun hd => hpo (low_of_le (le_join_dec₁ _ _) hd), fun hl => hop (lc hl).1, ?_⟩
      rw [e₁, e₂] at hrel
      exact hrel.mono_nn (fun _ _ h _ => by cases h) (le_join_ret _ _) (le_join_fail _ _)
  | fail m₁ =>
    cases e₂ : o₂.r with
    | oof => exact Agree.seq_early (r := ⟨l₁, x₁, cs₁⟩) (le_join_fail x₁ x₂) (.inr (.inr (.inr e₂)))
    | norm v₂ =>
      simp only [RelR, e₁, e₂] at hrel
      cases capt
      · exact .inr (.inr (.inl ⟨rfl, .inl (seq_fail _ (by rw [e₁]; trivial))⟩))
      · have hn : ¬ low O (x₁.cont true) := not_low_up (by unfold X.cont; exact X.dec_fail _) hrel
        obtain ⟨_, q₂, qo⟩ := quietK v₂ hn
        simp only [Out.seq, e₁, e₂]
        refine .inl ⟨by simp only [projT_append, q₂, List.append_nil]; exact htr, fun hd => ?_, fun hl => ?_, ?_⟩
        · exact absurd (low_of_le (L.le_trans (X.dec_fail _) (le_join_dec₁ _ _)) hd) hrel
        · rw [hop (lc hl).1, (qo (lc hl).2).2]; simp
        · exact RelR.fail_l' (not_low_up (le_join_fail _ _) hrel) (not_low_up hc hn)
            (fun w hw => L.le_trans ((hC₂ v₂).dret w hw) (L.le_join_r _ _)) _
    | _ =>
      simp only [Out.seq, e₁, e₂]
      refine .inl ⟨htr, fun hd => hpo (low_of_le (le_join_dec₁ _ _) hd), fun hl => hop (lc hl).1, ?_⟩
      rw [e₁, e₂] at hrel
      exact hrel.mono_nn (fun _ _ h _ => by cases h) (le_join_ret _ _) (le_join_fail _ _)

theorem Agree.weak {O P capt l l' x x' cs cs' o₁ o₂} (h : Agree O P capt ⟨l, x, cs⟩ o₁ o₂)
    (hl : L.le l l') (hr : L.le x.ret x'.ret) (hf : L.le x.fail x'.fail)
    (hc : L.le (lcompOf cs) (lcompOf cs')) : Agree O P capt ⟨l', x', cs'⟩ o₁ o₂ := by
  have hd : L.le x.dec x'.dec := by simp [X.dec, L.le] at *; omega
  rcases h with ⟨h1, h2, h3, h4⟩ | h | h
  · exact .inl ⟨h1, fun hd' => h2 (low_of_le hd hd'), fun hl' => h3 (low_of_le hc hl'), h4.mono hl hr hf⟩
  · exact .inr (.inl (h.weak hf))
  · exact .inr (.inr h)

theorem Agree.refl {O P capt r} (o : Out) : Agree O P capt r o o :=
  .inl ⟨Sup.refl _, fun _ => rfl, fun _ => rfl, RelR.refl _ _ _ _⟩

/-! ## Chamadas -/

theorem agree_of_low {O : Obs} {f : Prm → Bool} : ∀ {ps : List Prm} {ls vs₁ vs₂}, Rel3 O ls vs₁ vs₂ →
    low O (L.joins (((ps.zip ls).filter fun q => f q.1).map (·.2))) → agreeAt f ps vs₁ vs₂
  | [], _, _, _, _, _ => trivial
  | _ :: _, _, _, _, .nil, _ => trivial
  | p :: ps, _ :: _, _ :: _, _ :: _, .cons hv hr, hl => by
    simp only [List.zip_cons_cons, List.filter_cons] at hl
    split at hl
    · next hp =>
      simp only [List.map_cons, L.joins, low_join] at hl
      exact ⟨fun _ => hv hl.1, agree_of_low hr hl.2⟩
    · next hp => exact ⟨fun h => absurd h hp, agree_of_low hr hl⟩

theorem call_val {O : Obs} {o : Orc} {P : Prog} {t : String} {td : Tool} {ls vs₁ vs₂ v₁ v₂}
    (hR : Resp o P) (ht : P.tool t = some td) (hr : Rel3 O ls vs₁ vs₂) (hl : low O (retLab td ls))
    (h₁ : o.tool t vs₁ = some v₁) (h₂ : o.tool t vs₂ = some v₂) : v₁ = v₂ := by
  have same : vs₁ = vs₂ → v₁ = v₂ := fun e => by subst e; rw [h₁] at h₂; cases h₂; rfl
  cases O with
  | int =>
    simp only [low, retLab] at hl
    split at hl
    · exact same (hr.eq_of_low (by simp [low]; omega))
    · next i hi =>
      split at hl
      · exact hR t td ht _ _ _ _ h₁ h₂ (.inl ⟨i, hi, by omega, agree_of_low hr (by simp [low]; omega)⟩)
      · omega
  | conf c =>
    simp only [low, retLab] at hl
    split at hl
    · exact same (hr.eq_of_low (by simp [low]; omega))
    · next i hi =>
      split at hl
      · next hi2 => exact hR t td ht _ _ _ _ h₁ h₂ (.inr ⟨i, hi, hi2, agree_of_low hr (by simp [low]; omega)⟩)
      · exact same (hr.eq_of_low (by simp [low]; omega))

theorem seen_eq {O : Obs} : ∀ {ps : List Prm} {ls vs₁ vs₂} {k : L},
    (∀ q ∈ ps.zip ls, (match q.1.ri with | some r => decide (q.2.a ≤ r ∧ q.2.a ≤ 1) | none => true) = true ∧
      max q.2.b k.b ≤ q.1.rc) →
    Rel3 O ls vs₁ vs₂ → seenArgs O ps vs₁ = seenArgs O ps vs₂
  | [], _, _, _, _, _, _ => by cases O <;> simp [seenArgs]
  | _ :: _, _, _, _, _, _, .nil => by cases O <;> simp [seenArgs]
  | p :: ps, l :: ls, v₁ :: vs₁, v₂ :: vs₂, k, hz, .cons hv hr => by
    have h0 := hz (p, l) (by simp)
    simp only at h0
    have ih : seenArgs O ps vs₁ = seenArgs O ps vs₂ :=
      seen_eq (ps := ps) (k := k) (fun q hq => hz q (by simp [hq])) hr
    cases O with
    | int =>
      simp only [seenArgs]; rw [ih]
      cases hp : p.ri with
      | none => rfl
      | some r => simp [hp] at h0; simp [hv (by simp [low]; omega)]
    | conf c =>
      simp only [seenArgs]; rw [ih]
      split
      · simp [hv (by simp [low]; omega)]
      · rfl

theorem proj_call_eq {O P t td κ ls vs₁ vs₂} (ht : P.tool t = some td) (hok : siteOk κ td ls = true)
    (hr : Rel3 O ls vs₁ vs₂) : proj O P (.call t vs₁) = proj O P (.call t vs₂) := by
  simp only [siteOk, Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true] at hok
  simp only [proj, ht]
  rw [seen_eq (k := occ κ td ls) (fun q hq => by
    have := hok.1.2 q hq; simp only [Bool.and_eq_true, decide_eq_true_eq] at this
    refine ⟨?_, this.2⟩
    have h1 := this.1
    cases hri : q.1.ri with
    | none => rfl
    | some r => rw [hri] at h1; simp only [decide_eq_true_eq] at h1 ⊢; omega) hr]

theorem Agree.leaf {O P capt r} {r₁ r₂ : R} (h : RelR O r.l r.x r₁ r₂) :
    Agree O P capt r ⟨r₁, [], []⟩ ⟨r₂, [], []⟩ := .inl ⟨.nil, fun _ => rfl, fun _ => rfl, h⟩

theorem RelR.high {O l x r₁ r₂} (hl : ¬ low O l) (hf : ¬ low O x.fail) (h₁ : ∀ v, r₁ ≠ .ret v)
    (h₂ : ∀ v, r₂ ≠ .ret v) : RelR O l x r₁ r₂ := by
  cases r₁ <;> cases r₂ <;> simp only [RelR]
  all_goals first
    | trivial
    | exact fun h => absurd h hl
    | exact fun h => absurd h hf
    | exact hf
    | exact absurd rfl (h₁ _)
    | exact absurd rfl (h₂ _)

theorem nr_norm (v : V) : ∀ w, R.norm v ≠ .ret w := fun _ h => by cases h
theorem nr_fail (m : V) : ∀ w, R.fail m ≠ .ret w := fun _ h => by cases h

@[simp] theorem failOut_eq (m : V) : failOut m = ⟨.fail m, [], []⟩ := rfl

theorem lcomp_dup (cs : List (Tool × List L × L)) : L.le (lcompOf (cs ++ cs)) (lcompOf cs) := by
  rw [lcompOf_append]; simp [L.le]

theorem Agree.forL {O P capt} {ev₁ ev₂ : Env → Ex → Out} {ρ₁ ρ₂ : Env} {y : String} {b : Ex} {K : L}
    {rb : Res}
    (hB : ∀ v, Agree O P capt rb (ev₁ ((y, v) :: ρ₁) b) (ev₂ ((y, v) :: ρ₂) b))
    (hC₁ : ∀ v, C1 O P K rb.x rb.cs (ev₁ ((y, v) :: ρ₁) b))
    (hC₂ : ∀ v, C1 O P K rb.x rb.cs (ev₂ ((y, v) :: ρ₂) b))
    (hcs : CsOk K rb.cs) (hc : L.le (rb.x.cont capt) K) :
    ∀ vs, Agree O P capt ⟨L.bot, ⟨rb.x.ret, rb.x.fail ⋓ K⟩, rb.cs⟩
      (forL ev₁ ρ₁ y b vs) (forL ev₂ ρ₂ y b vs) := by
  intro vs
  induction vs with
  | nil => exact Agree.refl _
  | cons v vs ih =>
    simp only [Aletheia.Flow.forL]
    exact (Agree.seq (l₁ := rb.l) (x₁ := rb.x) (cs₁ := rb.cs) (hB v) (fun _ _ _ => ih)
      (fun _ => C1.forL (L.le_refl K) hC₁ vs) (fun _ => C1.forL (L.le_refl K) hC₂ vs) hcs hc).weak
      (L.le_refl _) (by simp [X.join, L.le]) (by simp [X.join, L.le]; omega) (lcomp_dup _)

theorem Agree.quantL {O P capt} {ev₁ ev₂ : Env → Ex → Out} {ρ₁ ρ₂ : Env} {q : QOp} {y : String}
    {b : Ex} {K ll : L} {rb : Res}
    (hB : ∀ v, Agree O P capt rb (ev₁ ((y, v) :: ρ₁) b) (ev₂ ((y, v) :: ρ₂) b))
    (hC₁ : ∀ v, C1 O P K rb.x rb.cs (ev₁ ((y, v) :: ρ₁) b))
    (hC₂ : ∀ v, C1 O P K rb.x rb.cs (ev₂ ((y, v) :: ρ₂) b))
    (hcs : CsOk K rb.cs) (hc : L.le (rb.x.cont capt) K) (hlb : low O rb.l) :
    ∀ vs acc, Agree O P capt ⟨ll ⋓ rb.l ⋓ K, ⟨rb.x.ret, rb.x.fail ⋓ K ⋓ rb.l⟩, rb.cs⟩
      (quantL ev₁ ρ₁ q y b vs acc) (quantL ev₂ ρ₂ q y b vs acc) := by
  intro vs
  induction vs with
  | nil => intro acc; exact Agree.refl _
  | cons v vs ih =>
    intro acc
    simp only [Aletheia.Flow.quantL]
    refine (Agree.seq (l₁ := rb.l) (x₁ := rb.x) (cs₁ := rb.cs) (l₂ := ll ⋓ rb.l ⋓ K)
      (x₂ := ⟨rb.x.ret, rb.x.fail ⋓ K ⋓ rb.l⟩) (cs₂ := rb.cs) (κ₂ := K) (hB v) (fun w₁ w₂ hw => ?_)
      (fun _ => ?_) (fun _ => ?_) hcs hc).weak
      (L.le_refl _) (by simp [X.join, L.le]) (by simp [X.join, L.le]; omega) (lcomp_dup _)
    · have := hw hlb; subst this
      split
      · exact Agree.refl _
      · exact Agree.refl _
      · exact ih acc
      · exact ih acc
      · exact ih _
      · exact Agree.refl _
    · split
      · exact C1.norm _
      · exact C1.norm _
      · exact C1.quantL (L.le_refl K) hC₁ vs acc
      · exact C1.quantL (L.le_refl K) hC₁ vs acc
      · exact C1.quantL (L.le_refl K) hC₁ vs _
      · exact C1.failOut _ (by simp [L.le]; omega)
    · split
      · exact C1.norm _
      · exact C1.norm _
      · exact C1.quantL (L.le_refl K) hC₂ vs acc
      · exact C1.quantL (L.le_refl K) hC₂ vs acc
      · exact C1.quantL (L.le_refl K) hC₂ vs _
      · exact C1.failOut _ (by simp [L.le]; omega)

theorem Agree.awaitL {O P capt} {ev₁ ev₂ : Env → Ex → Out} {ρ₁ ρ₂ : Env} {c : Ex} {K : L} {rb : Res}
    (hB : Agree O P capt rb (ev₁ ρ₁ c) (ev₂ ρ₂ c))
    (hC₁ : C1 O P K rb.x rb.cs (ev₁ ρ₁ c)) (hC₂ : C1 O P K rb.x rb.cs (ev₂ ρ₂ c))
    (hcs : CsOk K rb.cs) (hc : L.le (rb.x.cont capt) K) (hlb : low O rb.l) :
    ∀ k, Agree O P capt ⟨L.bot, ⟨rb.x.ret, rb.x.fail ⋓ K ⋓ rb.l⟩, rb.cs⟩
      (awaitL ev₁ ρ₁ c k) (awaitL ev₂ ρ₂ c k) := by
  intro k
  induction k with
  | zero => exact Agree.refl _
  | succ k ih =>
    simp only [Aletheia.Flow.awaitL]
    refine (Agree.seq (l₁ := rb.l) (x₁ := rb.x) (cs₁ := rb.cs) (l₂ := L.bot)
      (x₂ := ⟨rb.x.ret, rb.x.fail ⋓ K ⋓ rb.l⟩) (cs₂ := rb.cs) (κ₂ := K) hB (fun w₁ w₂ hw => ?_)
      (fun _ => ?_) (fun _ => ?_) hcs hc).weak
      (L.le_refl _) (by simp [X.join, L.le]) (by simp [X.join, L.le]; omega) (lcomp_dup _)
    · have := hw hlb; subst this
      split
      · exact Agree.refl _
      · exact ih
      · exact Agree.refl _
    · split
      · exact C1.norm _
      · exact C1.awaitL (L.le_refl K) hC₁ k
      · exact C1.failOut _ (by simp [L.le]; omega)
    · split
      · exact C1.norm _
      · exact C1.awaitL (L.le_refl K) hC₂ k
      · exact C1.failOut _ (by simp [L.le]; omega)

theorem forL_unit {ev : Env → Ex → Out} {ρ y b} : ∀ vs v, (forL ev ρ y b vs).r = .norm v → v = .unit
  | [], v, h => by simp [Aletheia.Flow.forL] at h; exact h.symm
  | w :: vs, v, h => by
    simp only [Aletheia.Flow.forL, Out.seq] at h
    split at h
    · exact forL_unit vs v h
    · next r hr => rw [h] at hr; exact absurd hr (by intro h'; exact (by simp_all))

theorem awaitL_unit {ev : Env → Ex → Out} {ρ c} : ∀ k v, (awaitL ev ρ c k).r = .norm v → v = .unit
  | 0, v, h => by simp [Aletheia.Flow.awaitL, failOut] at h
  | k + 1, v, h => by
    simp only [Aletheia.Flow.awaitL, Out.seq] at h
    split at h
    · split at h
      · simp at h; exact h.symm
      · exact awaitL_unit k v h
      · simp [failOut] at h
    · next r hr => rw [h] at hr; exact absurd hr (by intro h'; exact (by simp_all))

theorem Agree.cons {O P capt r o₁ o₂} (e : Ev) (h : Agree O P capt r o₁ o₂) :
    Agree O P capt r ⟨o₁.r, e :: o₁.tr, o₁.ops⟩ ⟨o₂.r, e :: o₂.tr, o₂.ops⟩ := by
  rcases h with ⟨h1, h2, h3, h4⟩ | h | h | h
  · refine .inl ⟨?_, h2, h3, h4⟩
    show Sup (projT O P (e :: o₁.tr)) (projT O P (e :: o₂.tr))
    rw [projT_cons, projT_cons]; exact h1.pre _
  · exact .inr (.inl (h.pre' (Sup.refl _) (projT_cons O P e o₁.tr) (projT_cons O P e o₂.tr) rfl rfl))
  · exact .inr (.inr (.inl h))
  · exact .inr (.inr (.inr h))

theorem eval_refine_cases (o : Orc) (P : Prog) (n : Nat) (ρ : Env) (x xd : String) (d : At)
    (pol : String) (k : Nat) (els body : Ex) :
    (∃ m, eval o P (n + 1) ρ (.refine x xd d pol k els body) = ⟨.fail m, [.endorse .err], []⟩) ∨
    (∃ v dr, eval o P (n + 1) ρ (.refine x xd d pol k els body) =
      ⟨(eval o P n ((xd, dr) :: (x, v) :: ρ) body).r, .endorse (.acc v) ::
        (eval o P n ((xd, dr) :: (x, v) :: ρ) body).tr, (eval o P n ((xd, dr) :: (x, v) :: ρ) body).ops⟩) ∨
    (eval o P (n + 1) ρ (.refine x xd d pol k els body) =
      (⟨(eval o P n ρ els).r, .endorse .exh :: (eval o P n ρ els).tr, (eval o P n ρ els).ops⟩ : Out).seq
        fun v => eval o P n ((xd, .list []) :: (x, v) :: ρ) body) := by
  simp only [eval]
  split
  · split
    · exact .inl ⟨_, rfl⟩
    · exact .inr (.inl ⟨_, _, rfl⟩)
    · exact .inr (.inr rfl)
  · exact .inl ⟨_, rfl⟩

theorem endorse_head (P : Prog) (d : Dec) (o : Out) (k : V → Out) :
    ∃ t, projT .int P ((⟨o.r, .endorse d :: o.tr, o.ops⟩ : Out).seq k).tr = .endorse d :: t := by
  obtain ⟨s, hs⟩ := seq_tr (⟨o.r, .endorse d :: o.tr, o.ops⟩ : Out) k
  exact ⟨projT .int P o.tr ++ projT .int P s, by rw [hs]; simp [proj]⟩

theorem ediv_head {P : Prog} {t₁ t₂ : List Ev} {d₁ d₂ : Dec} {s₁ s₂ : List SEv}
    (h₁ : projT .int P t₁ = .endorse d₁ :: s₁) (h₂ : projT .int P t₂ = .endorse d₂ :: s₂)
    (hne : SEv.endorse d₁ ≠ SEv.endorse d₂) : EDiv .int (projT .int P t₁) (projT .int P t₂) :=
  ⟨rfl, [], .endorse d₁, .endorse d₂, s₁, s₂, by simp [h₁], by simp [h₂], trivial, trivial, hne⟩

theorem edivS_head {P : Prog} {t₁ t₂ : List Ev} {d₁ d₂ : Dec} {s₁ s₂ : List SEv}
    (h₁ : projT .int P t₁ = .endorse d₁ :: s₁) (h₂ : projT .int P t₂ = .endorse d₂ :: s₂)
    (n₁ : d₁ ≠ .err) (n₂ : d₂ ≠ .err) (hne : SEv.endorse d₁ ≠ SEv.endorse d₂) :
    EDivS (projT .int P t₁) (projT .int P t₂) :=
  ⟨[], [], d₁, d₂, s₁, s₂, .nil, by simp [h₁], by simp [h₂], n₁, n₂, hne⟩

theorem pend_head {P : Prog} {t₁ t₂ : List Ev} {d : Dec} {s : List SEv}
    (h₁ : projT .int P t₁ = [.endorse .err]) (h₂ : projT .int P t₂ = .endorse d :: s) (hd : d ≠ .err) :
    PendS (projT .int P t₁) (projT .int P t₂) :=
  ⟨[], [], d, s, .nil, by simp [h₁], by simp [h₂], hd⟩

theorem head_err (P : Prog) : projT .int P [.endorse .err] = [.endorse .err] := by simp [proj]
theorem head_acc (P : Prog) (v : V) (t : List Ev) :
    projT .int P (.endorse (.acc v) :: t) = .endorse (.acc v) :: projT .int P t := by simp [proj]

/-! ## `atomic` -/

theorem projOps_quiet_site {O P cs ops K} (hin : OpsIn P cs ops)
    (hall : ∀ e ∈ cs, siteOk K e.1 e.2.1 = true) (hK : ¬ low O K) : projOps O P ops = [] := by
  unfold projOps
  rw [List.filterMap_eq_nil_iff]
  intro ⟨t, vs⟩ hop
  obtain ⟨c, cd, ls, k, h1, h2, h3⟩ := hin (t, vs) hop
  have hu := unseen_of_high (hall _ h3) (L.le_refl K) hK
  simp only at h1 hu ⊢
  rw [h1]; simp [proj, h2, hu]

theorem Agree.prefixS {O P capt r} {a₁ a₂ : List Ev} {t₁ t₂ : Out}
    (ha : Sup (projT O P a₁) (projT O P a₂)) (h : Agree O P capt r t₁ t₂) :
    Agree O P capt r ⟨t₁.r, a₁ ++ t₁.tr, t₁.ops⟩ ⟨t₂.r, a₂ ++ t₂.tr, t₂.ops⟩ := by
  rcases h with ⟨h1, h2, h3, h4⟩ | h | h | h
  · exact .inl ⟨by simp only [projT_append]; exact ha.app h1, h2, h3, h4⟩
  · exact .inr (.inl (h.pre' ha (by simp only [projT_append]) (by simp only [projT_append]) rfl rfl))
  · exact .inr (.inr (.inl h))
  · exact .inr (.inr (.inr h))

theorem Agree.prefix {O P capt r} {a₁ a₂ : List Ev} {t₁ t₂ : Out} (ha : projT O P a₁ = projT O P a₂)
    (h : Agree O P capt r t₁ t₂) :
    Agree O P capt r ⟨t₁.r, a₁ ++ t₁.tr, t₁.ops⟩ ⟨t₂.r, a₂ ++ t₂.tr, t₂.ops⟩ :=
  Agree.prefixS (Sup.of_eq ha) h

theorem afterFail_shape (o : Orc) (P : Prog) (ev : Env → Ex → Out) (ρ : Env) (m : V) (ob : Out)
    (rc : Ex) (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex) :
    ∃ t : Out, afterFail o P ev ρ m ob rc hf fx fb hc cx cb =
      ⟨t.r, ob.tr ++ (compL o P ob.ops).1 ++ (ev ρ rc).tr ++ t.tr, t.ops⟩ ∧
      (t = ev ((fx, m) :: ρ) fb ∨ (∃ bad, t = ev ((cx, .list bad) :: ρ) cb) ∨
        (t.tr = [] ∧ t.ops = [] ∧ (t.r = .oof ∨ ∃ m', t.r = .fail m'))) := by
  unfold afterFail
  simp only
  split
  · exact ⟨⟨.oof, [], []⟩, by simp, .inr (.inr ⟨rfl, rfl, .inl rfl⟩)⟩
  · split
    · split
      · exact ⟨_, rfl, .inl rfl⟩
      · exact ⟨⟨.fail m, [], []⟩, by simp, .inr (.inr ⟨rfl, rfl, .inr ⟨_, rfl⟩⟩)⟩
    · split
      · exact ⟨_, rfl, .inr (.inl ⟨_, rfl⟩)⟩
      · exact ⟨⟨.fail (.list ((compL o P ob.ops).2 ++ probeBad (ev ρ rc).r)), [], []⟩, by simp,
          .inr (.inr ⟨rfl, rfl, .inr ⟨_, rfl⟩⟩)⟩

theorem afterFail_lock {o P} {ev₁ ev₂ : Env → Ex → Out} {ρ₁ ρ₂ : Env} {m₁ m₂ : V} {ob₁ ob₂ : Out}
    {rc : Ex} {hf : Bool} {fx : String} {fb : Ex} {hc : Bool} {cx : String} {cb : Ex}
    (hops : ob₁.ops = ob₂.ops) (hoof : probeOof (ev₁ ρ₁ rc).r = probeOof (ev₂ ρ₂ rc).r)
    (hok : probeOk (ev₁ ρ₁ rc).r = probeOk (ev₂ ρ₂ rc).r)
    (hbad : probeBad (ev₁ ρ₁ rc).r = probeBad (ev₂ ρ₂ rc).r) :
    (afterFail o P ev₁ ρ₁ m₁ ob₁ rc hf fx fb hc cx cb).r = .oof ∨
    (afterFail o P ev₁ ρ₁ m₁ ob₁ rc hf fx fb hc cx cb =
        ⟨(ev₁ ((fx, m₁) :: ρ₁) fb).r, ob₁.tr ++ (compL o P ob₁.ops).1 ++ (ev₁ ρ₁ rc).tr ++
          (ev₁ ((fx, m₁) :: ρ₁) fb).tr, (ev₁ ((fx, m₁) :: ρ₁) fb).ops⟩ ∧
      afterFail o P ev₂ ρ₂ m₂ ob₂ rc hf fx fb hc cx cb =
        ⟨(ev₂ ((fx, m₂) :: ρ₂) fb).r, ob₂.tr ++ (compL o P ob₂.ops).1 ++ (ev₂ ρ₂ rc).tr ++
          (ev₂ ((fx, m₂) :: ρ₂) fb).tr, (ev₂ ((fx, m₂) :: ρ₂) fb).ops⟩) ∨
    (afterFail o P ev₁ ρ₁ m₁ ob₁ rc hf fx fb hc cx cb =
        ⟨.fail m₁, ob₁.tr ++ (compL o P ob₁.ops).1 ++ (ev₁ ρ₁ rc).tr, []⟩ ∧
      afterFail o P ev₂ ρ₂ m₂ ob₂ rc hf fx fb hc cx cb =
        ⟨.fail m₂, ob₂.tr ++ (compL o P ob₂.ops).1 ++ (ev₂ ρ₂ rc).tr, []⟩) ∨
    (∃ bad, afterFail o P ev₁ ρ₁ m₁ ob₁ rc hf fx fb hc cx cb =
        ⟨(ev₁ ((cx, .list bad) :: ρ₁) cb).r, ob₁.tr ++ (compL o P ob₁.ops).1 ++ (ev₁ ρ₁ rc).tr ++
          (ev₁ ((cx, .list bad) :: ρ₁) cb).tr, (ev₁ ((cx, .list bad) :: ρ₁) cb).ops⟩ ∧
      afterFail o P ev₂ ρ₂ m₂ ob₂ rc hf fx fb hc cx cb =
        ⟨(ev₂ ((cx, .list bad) :: ρ₂) cb).r, ob₂.tr ++ (compL o P ob₂.ops).1 ++ (ev₂ ρ₂ rc).tr ++
          (ev₂ ((cx, .list bad) :: ρ₂) cb).tr, (ev₂ ((cx, .list bad) :: ρ₂) cb).ops⟩) ∨
    (∃ bad, afterFail o P ev₁ ρ₁ m₁ ob₁ rc hf fx fb hc cx cb =
        ⟨.fail (.list bad), ob₁.tr ++ (compL o P ob₁.ops).1 ++ (ev₁ ρ₁ rc).tr, []⟩ ∧
      afterFail o P ev₂ ρ₂ m₂ ob₂ rc hf fx fb hc cx cb =
        ⟨.fail (.list bad), ob₂.tr ++ (compL o P ob₂.ops).1 ++ (ev₂ ρ₂ rc).tr, []⟩) := by
  unfold afterFail
  simp only
  rw [hops, hoof, hok, hbad]
  by_cases h1 : probeOof (ev₂ ρ₂ rc).r = true
  · exact .inl (by simp [h1])
  · simp only [h1, Bool.false_eq_true, ↓reduceIte]
    by_cases h2 : ((compL o P ob₂.ops).2 ++ probeBad (ev₂ ρ₂ rc).r).isEmpty && probeOk (ev₂ ρ₂ rc).r
    · simp only [h2, ↓reduceIte]
      cases hf
      · exact .inr (.inr (.inl ⟨by simp, by simp⟩))
      · exact .inr (.inl ⟨by simp, by simp⟩)
    · simp only [h2, Bool.false_eq_true, ↓reduceIte]
      cases hc
      · exact .inr (.inr (.inr (.inr ⟨(compL o P ob₂.ops).2 ++ probeBad (ev₂ ρ₂ rc).r, by simp, by simp⟩)))
      · exact .inr (.inr (.inr (.inl ⟨(compL o P ob₂.ops).2 ++ probeBad (ev₂ ρ₂ rc).r, by simp, by simp⟩)))

theorem eval_atomic_tr (o P n ρ rc body hf fx fb hc cx cb) :
    ∃ s, (eval o P (n + 1) ρ (.atomic rc body hf fx fb hc cx cb)).tr = (eval o P n ρ body).tr ++ s := by
  simp only [eval]
  split
  · exact ⟨[], by simp⟩
  · exact ⟨[], by simp⟩
  · exact ⟨[], by simp⟩
  · obtain ⟨t, ht, _⟩ := afterFail_shape o P (eval o P n) ρ _ (eval o P n ρ body) rc hf fx fb hc cx cb
    rw [ht]; exact ⟨(compL o P (eval o P n ρ body).ops).1 ++ (eval o P n ρ rc).tr ++ t.tr, by simp⟩

theorem eval_atomic_oof (o P n ρ rc body hf fx fb hc cx cb) (h : (eval o P n ρ body).r = .oof) :
    (eval o P (n + 1) ρ (.atomic rc body hf fx fb hc cx cb)).r = .oof := by
  simp only [eval, h]

/-- Com todas as dependências da sonda visíveis, as duas sondas decidem igual. -/
theorem probe_same {O l x} {r₁ r₂ : R} (h : RelR O l x r₁ r₂) (hl : low O l) (hd : low O x.dec)
    (h₁ : r₁ ≠ .oof) (h₂ : r₂ ≠ .oof) :
    probeOof r₁ = probeOof r₂ ∧ probeOk r₁ = probeOk r₂ ∧ probeBad r₁ = probeBad r₂ := by
  have hr : low O x.ret := low_of_le (X.dec_ret x) hd
  have hf : low O x.fail := low_of_le (X.dec_fail x) hd
  cases r₁ <;> cases r₂ <;> simp only [RelR] at h
  all_goals first
    | exact absurd rfl h₁
    | exact absurd rfl h₂
    | exact absurd hr h
    | exact absurd hf h
    | (rw [h hl]; exact ⟨rfl, rfl, rfl⟩)
    | (rw [h hf]; exact ⟨rfl, rfl, rfl⟩)
    | exact ⟨rfl, rfl, rfl⟩

theorem afterFail_oof {o P} {ev : Env → Ex → Out} {ρ m ob rc hf fx fb hc cx cb}
    (h : (ev ρ rc).r = .oof) : (afterFail o P ev ρ m ob rc hf fx fb hc cx cb).r = .oof := by
  unfold afterFail; simp [h, probeOof]

theorem eval_sample_leaf (o : Orc) (P : Prog) (n : Nat) (ρ : Env) (d : At) :
    ∃ r, eval o P (n + 1) ρ (.sample d) = ⟨r, [], []⟩ ∧ ∀ w, r ≠ .ret w := by
  simp only [eval]
  split
  · split
    · exact ⟨_, rfl, nr_norm _⟩
    · exact ⟨_, rfl, nr_fail _⟩
    · exact ⟨_, rfl, nr_fail _⟩
  · exact ⟨_, rfl, nr_fail _⟩

theorem eval_call_shape (o : Orc) (P : Prog) (n : Nat) (ρ : Env) (t : String) (as : List At)
    (td : Tool) (vs : List V) (he : evAll ρ as = some vs) (ht : P.tool t = some td) :
    ((eval o P (n + 1) ρ (.call t as)).tr = [.call t vs] ∧ (!td.req || o.req t vs) = true ∨
      (eval o P (n + 1) ρ (.call t as)).tr = [] ∧ (!td.req || o.req t vs) = false) ∧
    ((eval o P (n + 1) ρ (.call t as)).ops = [] ∨
      (∃ c, td.comp = some c) ∧ (eval o P (n + 1) ρ (.call t as)).ops = [(t, vs)]) ∧
    ((∃ v, o.tool t vs = some v ∧ (eval o P (n + 1) ρ (.call t as)).r = .norm v) ∨
      ∃ m, (eval o P (n + 1) ρ (.call t as)).r = .fail m) := by
  simp only [eval, he, ht]
  split
  · next g =>
    cases ho : o.tool t vs with
    | some v =>
      have hreg : (match td.comp with | some _ => [(t, vs)] | none => []) = [] ∨
          (∃ c, td.comp = some c) ∧ (match td.comp with | some _ => [(t, vs)] | none => []) = [(t, vs)] := by
        cases hc : td.comp with
        | none => exact .inl rfl
        | some c => exact .inr ⟨⟨c, rfl⟩, rfl⟩
      cases ha : o.ack t vs
      · exact ⟨.inl ⟨rfl, g⟩, hreg, .inr ⟨_, rfl⟩⟩
      · exact ⟨.inl ⟨rfl, g⟩, hreg, .inl ⟨v, rfl, rfl⟩⟩
    | none => exact ⟨.inl ⟨rfl, g⟩, .inl rfl, .inr ⟨_, rfl⟩⟩
  · next g => exact ⟨.inr ⟨rfl, by simpa using g⟩, .inl rfl, .inr ⟨_, rfl⟩⟩

set_option maxHeartbeats 4000000 in
theorem ni_prim (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (op : String) (as : List At)
    (_hN : atomicNoRet (.prim op as) = true)
    (h : chk P capt Γ κ (.prim op as) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.prim op as)) (eval o P (n + 1) ρ₂ (.prim op as)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨ls, hls, rfl⟩ := h
  obtain ⟨vs₁, vs₂, e₁, e₂, hr⟩ := evAll_low hlow hls
  simp only [eval, e₁, e₂]
  by_cases hj : low O (L.joins ls)
  · have := hr.eq_of_low hj; subst this; exact Agree.refl _
  · have hfx : ¬ low O (κ ⋓ L.joins ls) := not_low_up (L.le_join_r _ _) hj
    split <;> split <;> (try simp only [failOut_eq]) <;>
      exact Agree.leaf (RelR.high hj hfx (by first | exact nr_norm _ | exact nr_fail _)
        (by first | exact nr_norm _ | exact nr_fail _))

set_option maxHeartbeats 4000000 in
theorem ni_call (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (t : String) (as : List At)
    (_hN : atomicNoRet (.call t as) = true)
    (h : chk P capt Γ κ (.call t as) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.call t as)) (eval o P (n + 1) ρ₂ (.call t as)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨td, htd, ls, hls, cs, hcs, h⟩ := h
  split at h
  · next hok =>
    cases h
    obtain ⟨vs₁, vs₂, e₁, e₂, hr⟩ := evAll_low hlow hls
    by_cases hj : low O (κ ⋓ L.joins ls)
    · have := hr.eq_of_low ((low_join _ _ _).mp hj).2; subst this
      simp only [eval, e₁, e₂, htd]; exact Agree.refl _
    · have hpe := proj_call_eq (O := O) htd hok hr
      -- com `requires`, a chamada só é vista sob contexto visível, que conteria os argumentos
      have hreq : td.req = true → proj O P (.call t vs₁) = none := by
        intro hq
        cases hs : seenCall O td
        · exact proj_call_none htd hs _
        · have := seen_low hok hs; simp only [occ, hq, if_true] at this
          exact absurd this hj
      have hops : low O (lcompOf cs) → cs = [] := by
        intro hl
        unfold compCs at hcs
        split at hcs
        · cases hcs; rfl
        · split at hcs
          · split at hcs
            · cases hcs
              simp [lcompOf, L.joins, low_join] at hl
              exact absurd ((low_join _ _ _).mpr ⟨hl.1.2, hl.1.1⟩) hj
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
      have hdec : ¬ low O (⟨L.bot, κ ⋓ L.joins ls⟩ : X).dec :=
        not_low_up (L.le_join_r _ _) hj
      obtain ⟨t₁, o₁, r₁⟩ := eval_call_shape o P n ρ₁ t as td vs₁ e₁ htd
      obtain ⟨t₂, o₂, r₂⟩ := eval_call_shape o P n ρ₂ t as td vs₂ e₂ htd
      have hreq₂ : td.req = true → proj O P (.call t vs₂) = none := fun hq => hpe ▸ hreq hq
      refine .inl ⟨Sup.of_eq ?_, fun hd => absurd hd hdec, fun hl => ?_, ?_⟩
      · rcases t₁ with ⟨a₁, g₁⟩ | ⟨a₁, g₁⟩ <;> rcases t₂ with ⟨a₂, g₂⟩ | ⟨a₂, g₂⟩ <;> rw [a₁, a₂]
        · simp [hpe]
        · have hq : td.req = true := by cases hh : td.req <;> simp_all
          simp [hreq hq]
        · have hq : td.req = true := by cases hh : td.req <;> simp_all
          simp [hreq₂ hq]
      · have hc := hcomp hl
        rcases o₁ with a₁ | ⟨⟨c, hc'⟩, _⟩
        · rcases o₂ with a₂ | ⟨⟨c, hc'⟩, _⟩
          · rw [a₁, a₂]
          · rw [hc] at hc'; cases hc'
        · rw [hc] at hc'; cases hc'
      · rcases r₁ with ⟨v₁, tv₁, a₁⟩ | ⟨m₁, a₁⟩ <;> rcases r₂ with ⟨v₂, tv₂, a₂⟩ | ⟨m₂, a₂⟩ <;>
          rw [a₁, a₂] <;> simp only [RelR]
        · exact fun hl' => call_val hR htd hr hl' tv₁ tv₂
        · exact hj
        · exact hj
        · exact fun h' => absurd h' hj
  · cases h

set_option maxHeartbeats 4000000 in
theorem ni_ite (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (c : At) (t f : Ex)
    (hN : atomicNoRet (.ite c t f) = true)
    (h : chk P capt Γ κ (.ite c t f) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.ite c t f)) (eval o P (n + 1) ρ₂ (.ite c t f)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [atomicNoRet, Bool.and_eq_true] at hN
  obtain ⟨hNt, hNf⟩ := hN
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨lc, hlc, rt, ht, rf, hf, rfl⟩ := h
  obtain ⟨v₁, v₂, h₁, h₂, hv⟩ := At.ev_low hlow hlc
  simp only [eval, h₁, h₂]
  by_cases hl : low O lc
  · have := hv hl; subst this
    split
    · exact (ih _ _ _ _ _ _ _ hNt ht hlow).weak (by simp [L.le]; omega) (L.le_join_l _ _)
        (by simp [L.le]; omega) (by rw [lcompOf_append]; exact L.le_join_l _ _)
    · exact (ih _ _ _ _ _ _ _ hNf hf hlow).weak (by simp [L.le]; omega) (L.le_join_r _ _)
        (by simp [L.le]; omega) (by rw [lcompOf_append]; exact L.le_join_r _ _)
    · exact Agree.refl _
  · -- ramos diferentes sob um contexto que o observador não vê
    have hk : ¬ low O (κ ⋓ lc) := not_low_up (L.le_join_r _ _) hl
    have ct := chk_cs P _ _ _ _ _ ht
    have cf := chk_cs P _ _ _ _ _ hf
    have hcs : CsOk (κ ⋓ lc) (rt.cs ++ rf.cs) := ct.app cf
    have side : ∀ (w : V) (ρ : Env), Bound Γ ρ → C1 O P (κ ⋓ lc)
        ⟨rt.x.ret ⋓ rf.x.ret, rt.x.fail ⋓ rf.x.fail ⋓ (κ ⋓ lc)⟩ (rt.cs ++ rf.cs)
        (match some w with
          | some (.bool true) => eval o P n ρ t
          | some (.bool false) => eval o P n ρ f
          | _ => failOut (.str "R0103")) := by
      intro w ρ hb
      split
      · exact (conf _ _ _ _ _ _ ht hb).weak (L.le_join_l _ _) (by simp [L.le]; omega)
          (fun e he => List.mem_append_left _ he)
      · exact (conf _ _ _ _ _ _ hf hb).weak (L.le_join_r _ _) (by simp [L.le]; omega)
          (fun e he => List.mem_append_right _ he)
      · exact C1.failOut _ (L.le_join_r _ _)
    exact Agree.quiet (side v₁ ρ₁ hlow.b₁) (side v₂ ρ₂ hlow.b₂) hcs hk
      (fun _ _ _ _ h' => absurd (low_of_le (L.le_join_r _ _) h') hl)

set_option maxHeartbeats 4000000 in
theorem ni_sample (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (d : At)
    (_hN : atomicNoRet (.sample d) = true)
    (h : chk P capt Γ κ (.sample d) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.sample d)) (eval o P (n + 1) ρ₂ (.sample d)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨ld, hld, rfl⟩ := h
  obtain ⟨v₁, v₂, h₁, h₂, hv⟩ := At.ev_low hlow hld
  by_cases hl : low O ⟨2, ld.b⟩
  · have : low O ld := by cases O <;> simp [low] at hl ⊢; omega
    simp only [eval, h₁, h₂]; rw [hv this]; exact Agree.refl _
  · have hfx : ¬ low O (κ ⋓ ⟨2, ld.b⟩) := not_low_up (L.le_join_r _ _) hl
    obtain ⟨r₁, e₁, n₁⟩ := eval_sample_leaf o P n ρ₁ d
    obtain ⟨r₂, e₂, n₂⟩ := eval_sample_leaf o P n ρ₂ d
    rw [e₁, e₂]; exact Agree.leaf (RelR.high hl hfx n₁ n₂)

set_option maxHeartbeats 4000000 in
theorem ni_refine (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (x xd : String) (d : At) (pol : String) (k : Nat) (els body : Ex)
    (hN : atomicNoRet (.refine x xd d pol k els body) = true)
    (h : chk P capt Γ κ (.refine x xd d pol k els body) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.refine x xd d pol k els body)) (eval o P (n + 1) ρ₂ (.refine x xd d pol k els body)) := by
  have conf := confine O o P n
  have _ := hR
  have _ := ih
  have _ := conf
  simp only [atomicNoRet, Bool.and_eq_true] at hN
  obtain ⟨hNe, hNb⟩ := hN
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨ld, hld, h⟩ := h
  split at h
  · next hka =>
    simp only [Option.bind_eq_some_iff, Option.some.injEq] at h
    obtain ⟨re, he, rb, hbd, rfl⟩ := h
    obtain ⟨w₁, w₂, h₁, h₂, hw⟩ := At.ev_low hlow hld
    have hkv : L.le κ ⟨κ.a, max κ.b ld.b⟩ := by simp [L.le]; omega
    have hkb : L.le ⟨κ.a, max κ.b ld.b⟩ (⟨κ.a, max κ.b ld.b⟩ ⋓ re.x.cont capt) := L.le_join_l _ _
    have hcsE := chk_cs P _ _ _ _ _ he
    have hcsB := chk_cs P _ _ _ _ _ hbd
    have hlx : L.le re.l (⟨max 1 re.l.a, max ld.b re.l.b⟩ ⋓ ⟨κ.a, max κ.b ld.b⟩) := by
      simp [L.le]; omega
    -- aceito o mesmo valor nas duas execuções
    have accAg : ∀ v dr₁ dr₂, (low O (⟨2, ld.b⟩ ⋓ ⟨κ.a, max κ.b ld.b⟩) → dr₁ = dr₂) →
        Agree O P capt ⟨rb.l ⋓ ⟨κ.a, max κ.b ld.b⟩,
          ⟨re.x.ret ⋓ rb.x.ret, re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ⟩, re.cs ++ rb.cs⟩
          ⟨(eval o P n ((xd, dr₁) :: (x, v) :: ρ₁) body).r, .endorse (.acc v) ::
            (eval o P n ((xd, dr₁) :: (x, v) :: ρ₁) body).tr, (eval o P n ((xd, dr₁) :: (x, v) :: ρ₁) body).ops⟩
          ⟨(eval o P n ((xd, dr₂) :: (x, v) :: ρ₂) body).r, .endorse (.acc v) ::
            (eval o P n ((xd, dr₂) :: (x, v) :: ρ₂) body).tr, (eval o P n ((xd, dr₂) :: (x, v) :: ρ₂) body).ops⟩ := by
      intro v dr₁ dr₂ hdr
      have hB := ih _ _ _ _ _ _ _ hNb hbd ((hlow.cons x _ (v₁ := v) (v₂ := v) (fun _ => rfl)).cons xd _ hdr)
      exact (Agree.cons (.endorse (.acc v)) hB).weak (L.le_join_l _ _) (L.le_join_r _ _)
        (by simp [L.le]; omega) (by rw [lcompOf_append]; exact L.le_join_r _ _)
    -- esgotado nas duas execuções
    have exhAg : Agree O P capt ⟨rb.l ⋓ ⟨κ.a, max κ.b ld.b⟩,
          ⟨re.x.ret ⋓ rb.x.ret, re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ⟩, re.cs ++ rb.cs⟩
        ((⟨(eval o P n ρ₁ els).r, .endorse .exh :: (eval o P n ρ₁ els).tr, (eval o P n ρ₁ els).ops⟩ : Out).seq
          fun v => eval o P n ((xd, .list []) :: (x, v) :: ρ₁) body)
        ((⟨(eval o P n ρ₂ els).r, .endorse .exh :: (eval o P n ρ₂ els).tr, (eval o P n ρ₂ els).ops⟩ : Out).seq
          fun v => eval o P n ((xd, .list []) :: (x, v) :: ρ₂) body) := by
      refine (Agree.seq (l₁ := re.l) (x₁ := re.x) (cs₁ := re.cs) (Agree.cons _ (ih _ _ _ _ _ _ _ hNe he hlow))
        (fun v₁ v₂ hv => ih _ _ _ _ _ _ _ hNb hbd ((hlow.cons x _ (fun hl => hv (low_of_le hlx hl))).cons xd _
          (fun _ => rfl)))
        (fun v => conf _ _ _ _ _ _ hbd ((hlow.b₁.cons x _ v).cons xd _ _))
        (fun v => conf _ _ _ _ _ _ hbd ((hlow.b₂.cons x _ v).cons xd _ _)) hcsB (L.le_join_r _ _)).weak
        (L.le_join_l _ _) (L.le_refl _) (by simp [X.join, L.le]; omega) (L.le_refl _)
    cases O with
    | int =>
      have hhigh : ¬ low .int (re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ) := by simp [low]; omega
      have hhigh' : ¬ low .int (X.dec ⟨re.x.ret ⋓ rb.x.ret, re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ⟩) :=
        not_low_up (X.dec_fail _) hhigh
      rcases eval_refine_cases o P n ρ₁ x xd d pol k els body with ⟨m₁, e₁⟩ | ⟨v₁, dr₁, e₁⟩ | e₁ <;>
        rcases eval_refine_cases o P n ρ₂ x xd d pol k els body with ⟨m₂, e₂⟩ | ⟨v₂, dr₂, e₂⟩ | e₂ <;>
        rw [e₁, e₂]
      · exact .inl ⟨Sup.refl _, fun hd => absurd hd hhigh', fun _ => rfl, fun hf => absurd hf hhigh⟩
      · -- falha do provedor de um lado, decisão auditada do outro: pendente, não divergência
        exact .inr (.inl (.inr (.inl ⟨rfl, by simp [isFail], hhigh,
          pend_head (head_err P) (head_acc P _ _) (by intro h; cases h)⟩)))
      · obtain ⟨t, ht⟩ := endorse_head P .exh (eval o P n ρ₂ els) (fun v => eval o P n ((xd, .list []) :: (x, v) :: ρ₂) body)
        exact .inr (.inl (.inr (.inl ⟨rfl, by simp [isFail], hhigh,
          pend_head (head_err P) ht (by intro h; cases h)⟩)))
      · exact .inr (.inl (.inr (.inr ⟨rfl, by simp [isFail], hhigh,
          pend_head (head_err P) (head_acc P _ _) (by intro h; cases h)⟩)))
      · by_cases hv : v₁ = v₂
        · subst hv; exact accAg v₁ dr₁ dr₂ (fun h' => by simp [low] at h'; omega)
        · exact .inr (.inl (.inl ⟨rfl, edivS_head (head_acc P _ _) (head_acc P _ _)
            (by intro h; cases h) (by intro h; cases h) (by intro h; cases h; exact hv rfl)⟩))
      · obtain ⟨t, ht⟩ := endorse_head P .exh (eval o P n ρ₂ els) (fun v => eval o P n ((xd, .list []) :: (x, v) :: ρ₂) body)
        exact .inr (.inl (.inl ⟨rfl, edivS_head (head_acc P _ _) ht
            (by intro h; cases h) (by intro h; cases h) (by intro h; cases h)⟩))
      · obtain ⟨t, ht⟩ := endorse_head P .exh (eval o P n ρ₁ els) (fun v => eval o P n ((xd, .list []) :: (x, v) :: ρ₁) body)
        exact .inr (.inl (.inr (.inr ⟨rfl, by simp [isFail], hhigh,
          pend_head (head_err P) ht (by intro h; cases h)⟩)))
      · obtain ⟨t, ht⟩ := endorse_head P .exh (eval o P n ρ₁ els) (fun v => eval o P n ((xd, .list []) :: (x, v) :: ρ₁) body)
        exact .inr (.inl (.inl ⟨rfl, edivS_head ht (head_acc P _ _)
            (by intro h; cases h) (by intro h; cases h) (by intro h; cases h)⟩))
      · exact exhAg
    | conf c =>
      by_cases hk : low (.conf c) ⟨κ.a, max κ.b ld.b⟩
      · have hld' : low (.conf c) ld := by simp [low] at hk ⊢; omega
        have := hw hld'; subst this
        simp only [eval, h₁, h₂]
        split
        · split
          · exact Agree.refl _
          · exact accAg _ _ _ (fun _ => rfl)
          · exact exhAg
        · exact Agree.refl _
      · -- o veredito depende do rascunho que o observador não vê: tudo depois é silencioso
        have side : ∀ ρ, Bound Γ ρ → C1 (.conf c) P ⟨κ.a, max κ.b ld.b⟩
            ⟨re.x.ret ⋓ rb.x.ret, re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ⟩ (re.cs ++ rb.cs)
            (eval o P (n + 1) ρ (.refine x xd d pol k els body)) := by
          intro ρ hb
          have hfail : L.le ⟨κ.a, max κ.b ld.b⟩ (re.x.fail ⋓ rb.x.fail ⋓ ⟨2, ld.b⟩ ⋓ κ) := by
            simp [L.le]; omega
          have hka' : (⟨κ.a, max κ.b ld.b⟩ : L).a ≤ 1 := hka
          rcases eval_refine_cases o P n ρ x xd d pol k els body with ⟨m, e⟩ | ⟨v, dr, e⟩ | e <;> rw [e]
          · exact C1.only _ (endorse_quiet _ hka') (fun _ h => by cases h) (fun _ _ => hfail)
          · have hB := (conf _ _ _ _ _ _ hbd ((hb.cons x _ v).cons xd _ dr)).down hkb
            exact (hB.endorse _ hka').weak (L.le_join_r _ _) (by simp [L.le]; omega)
              (fun e he => List.mem_append_right _ he)
          · have hE := (conf _ _ _ _ _ _ he hb).endorse .exh hka'
            exact (C1.seq hE (fun w _ => conf _ _ _ _ _ _ hbd ((hb.cons x _ w).cons xd _ _)) hkb).weak
              (by simp [X.join, L.le]) (by simp [X.join, L.le]; omega) (fun e he => he)
        exact Agree.quiet (side ρ₁ hlow.b₁) (side ρ₂ hlow.b₂) (hcsE.app (hcsB.mono hkb)) hk
          (fun _ _ _ _ hl => absurd (low_of_le (L.le_join_r _ _) hl) hk)
  · cases h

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
          by rw [hops]; exact OpsIn.nil _ _⟩
        rcases hr with h' | ⟨m', h'⟩ <;> rw [h'] at hv <;> cases hv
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


set_option maxHeartbeats 4000000 in
theorem ni_atomic_L (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      atomicNoRet e = true → chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ →
        Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (rc body : Ex) (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex)
    (hN : atomicNoRet (.atomic rc body hf fx fb hc cx cb) = true)
    (h : chk P capt Γ κ (.atomic rc body hf fx fb hc cx cb) = some r) (hlow : LowEq O Γ ρ₁ ρ₂)
    (hcaseL : ∀ rb, chk P true Γ κ body = some rb → Lock O P rb (eval o P n ρ₁ body) (eval o P n ρ₂ body)) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.atomic rc body hf fx fb hc cx cb)) (eval o P (n + 1) ρ₂ (.atomic rc body hf fx fb hc cx cb)) := by
  have h0 := h
  have hN0 := hN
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
          by rw [hops]; exact OpsIn.nil _ _⟩
        rcases hr with h' | ⟨m', h'⟩ <;> rw [h'] at hv <;> cases hv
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
    by_cases hff : (∃ m₁, (eval o P n ρ₁ body).r = .fail m₁) ∧ (∃ m₂, (eval o P n ρ₂ body).r = .fail m₂)
    · obtain ⟨⟨m₁, e₁⟩, ⟨m₂, e₂⟩⟩ := hff
      exact ni_atomic_LFF O o P hR n ih capt Γ κ _ ρ₁ ρ₂ rc body hf fx fb hc cx cb hN0 h0 hlow hcaseL m₁ m₂ e₁ e₂
    obtain ⟨htr, hpo, hop, hrel⟩ := hcase
    simp only [eval]
    cases e₁ : (eval o P n ρ₁ body).r with
    | oof => exact .inr (.inr (.inr (.inl rfl)))
    | norm v₁ =>
      cases e₂ : (eval o P n ρ₂ body).r with
      | oof => exact .inr (.inr (.inr (.inr rfl)))
      | norm v₂ =>
        simp only [RelR, e₁, e₂] at hrel
        exact .inl ⟨htr, fun _ => rfl, fun _ => rfl,
          fun hl => hrel (low_of_le (by simp [L.le]; omega) hl)⟩
      | ret v₂ =>
        simp only [RelR, e₁, e₂] at hrel
        exact .inl ⟨htr, fun _ => rfl, fun _ => rfl, not_low_up (by simp [L.le]; omega) hrel⟩
      | fail m₂ =>
        simp only [RelR, e₁, e₂] at hrel
        have hk : ¬ low O (κ ⋓ rb.x.dec) :=
          not_low_up (L.le_trans (X.dec_fail _) (L.le_join_r _ _)) hrel
        have hkr := not_low_up hkck hk
        obtain ⟨t, ht, hq, ct⟩ := side (m := m₂) hlow.b₂ cB₂.opsin hk
        dsimp only; rw [ht]
        refine .inl ⟨by rw [hq]; exact htr, fun hd => absurd (low_of_le
          (by simp [X.dec, L.le]; omega) hd) hkr, fun hl => ?_, ?_⟩
        · simp [ops_nil ct.opsin hcsW hkr hl]
        · cases et : t.r with
          | norm _ => exact fun hl => absurd (low_of_le (hWl _) hl) hkr
          | ret w => exact not_low_up (ct.dret w et) hkr
          | fail _ => exact fun hl => absurd (low_of_le (ct.dfail _ et) hl) hkr
          | oof => trivial
    | ret v₁ =>
      cases e₂ : (eval o P n ρ₂ body).r with
      | oof => exact .inr (.inr (.inr (.inr rfl)))
      | norm v₂ =>
        simp only [RelR, e₁, e₂] at hrel
        exact .inl ⟨htr, fun _ => rfl, fun _ => rfl, not_low_up (by simp [L.le]; omega) hrel⟩
      | ret v₂ => exact .inl ⟨htr, fun _ => rfl, fun _ => rfl, trivial⟩
      | fail m₂ =>
        simp only [RelR, e₁, e₂] at hrel
        have hk : ¬ low O (κ ⋓ rb.x.dec) :=
          not_low_up (L.le_trans (X.dec_ret _) (L.le_join_r _ _)) hrel
        have hkr := not_low_up hkck hk
        have hW : ¬ low O (rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret) :=
          not_low_up (by simp [L.le]; omega) hrel
        obtain ⟨t, ht, hq, ct⟩ := side (m := m₂) hlow.b₂ cB₂.opsin hk
        dsimp only; rw [ht]
        refine .inl ⟨by rw [hq]; exact htr, fun hd => absurd (low_of_le
          (by simp [X.dec, L.le]; omega) hd) hkr, fun hl => ?_, ?_⟩
        · simp [ops_nil ct.opsin hcsW hkr hl]
        · cases et : t.r with
          | norm _ => exact hW
          | ret w => trivial
          | fail _ => exact hW
          | oof => trivial
    | fail m₁ =>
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
      | ret v₂ =>
        simp only [RelR, e₁, e₂] at hrel
        have hk : ¬ low O (κ ⋓ rb.x.dec) :=
          not_low_up (L.le_trans (X.dec_ret _) (L.le_join_r _ _)) hrel
        have hkr := not_low_up hkck hk
        have hW : ¬ low O (rb.x.ret ⋓ rf.x.ret ⋓ rcf.x.ret) :=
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
      | fail m₂ => exact absurd ⟨⟨_, e₁⟩, ⟨_, e₂⟩⟩ hff
  · cases h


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
          by rw [hops]; exact OpsIn.nil _ _⟩
        rcases hr with h' | ⟨m', h'⟩ <;> rw [h'] at hv <;> cases hv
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
      | ret _ => rw [e₁] at hf₁; exact hf₁.elim
      | oof => rw [e₁] at hf₁; exact hf₁.elim
      | fail m₁ =>
        cases e₂ : (eval o P n ρ₂ body).r with
        | oof => exact .inr (.inr (.inr (.inr rfl)))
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
      | ret _ => rw [e₂] at hf₂; exact hf₂.elim
      | oof => rw [e₂] at hf₂; exact hf₂.elim
      | fail m₂ =>
        cases e₁ : (eval o P n ρ₁ body).r with
        | oof => exact .inr (.inr (.inr (.inl rfl)))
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

end Aletheia.Flow.S

namespace Aletheia.Flow.S

/-- **Decisão 1: a falha do provedor só suprime.** Sob as hipóteses do teorema publicado
(`Aletheia.Flow.flow_integrity`: as mesmas constantes `chk`, `Resp`, `LowEq`, `Normal`) e mais uma,
conferível no termo (nenhum `return` no corpo de um `atomic`, `atomicNoRet`), os dois traços vistos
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

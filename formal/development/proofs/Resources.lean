import Std

/- Necessary conditions for visibly distinct dependencies. An allocation
   claim gives no guarantee about later OS permission or actual sockets. -/
set_option autoImplicit false
namespace Resources

def port (p : Nat) : Bool :=
  decide (49152 ≤ p ∧ p ≤ 65535 ∧ p ≠ 55439)

def usable : List Nat → Bool
  | [a,b] => port a && port b && a != b
  | _ => false

theorem single (p : Nat) : usable [p] = false := by simp [usable]

theorem collision (p : Nat) : usable [p,p] = false := by simp [usable]

theorem reserved (p : Nat) : usable [p,55439] = false := by simp [usable,port]

theorem requirements (a b : Nat) : usable [a,b] = true ↔
    (49152 ≤ a ∧ a ≤ 65535 ∧ a ≠ 55439) ∧
    (49152 ≤ b ∧ b ≤ 65535 ∧ b ≠ 55439) ∧ a ≠ b := by
  simp [usable, port, and_assoc]

theorem twoClients {α : Type} (keys admission : α) (available : List α)
    (distinct : keys ≠ admission) (hk : keys ∈ available) (ha : admission ∈ available) :
    2 ≤ available.length := by
  match available with
  | [] => simp at hk
  | [_] => simp at hk ha; exact False.elim (distinct (hk.trans ha.symm))
  | _ :: _ :: _ => simp

def sample (i : Nat) : Nat :=
  [0,49151,49152,55121,55439,65535,65536][i % 7]'(by simp; omega)

def encoded (i : Nat) : Nat :=
  if usable [sample (i / 7),sample i] then 1 else 0

end Resources

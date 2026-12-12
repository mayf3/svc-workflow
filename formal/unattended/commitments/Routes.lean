import Route

set_option autoImplicit false
namespace Routes
open Route

-- repair9  step_2 → done
def repairG : Graph := [(0, 1), (1, 2), (2, 1), (2, 3)]
def repairR (i : Nat) : Nat := ([3, 2, 1, 0] : List Nat)[i]?.getD 0
theorem repair_distance : Exact repairG 1 3 2 := by
  exact exact_distance repairR [2, 3] (by decide) (by decide)
    (by decide) (by decide) (by decide)

-- article9  outline_review → completed
def articleG : Graph := [(0, 1), (1, 2), (2, 1), (2, 3), (3, 4), (4, 3), (4, 5), (5, 3), (5, 6), (6, 7), (7, 8), (8, 9), (9, 7), (9, 10)]
def articleR (i : Nat) : Nat := ([10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0] : List Nat)[i]?.getD 0
theorem article_distance : Exact articleG 2 10 8 := by
  exact exact_distance articleR [3, 4, 5, 6, 7, 8, 9, 10] (by decide) (by decide)
    (by decide) (by decide) (by decide)

-- article9  outline_review → approval
def reviewG : Graph := [(0, 1), (1, 2), (2, 1), (2, 3), (3, 4), (4, 3), (4, 5), (5, 3), (5, 6), (6, 7), (7, 8), (8, 9), (9, 7), (9, 10)]
def reviewR (i : Nat) : Nat := ([6, 5, 4, 3, 2, 1, 0, 11, 11, 11, 11] : List Nat)[i]?.getD 0
theorem review_distance : Exact reviewG 2 6 4 := by
  exact exact_distance reviewR [3, 4, 5, 6] (by decide) (by decide)
    (by decide) (by decide) (by decide)

-- article10  outline_review → completed
def candidateG : Graph := [(0, 1), (1, 2), (2, 1), (2, 3), (3, 4), (4, 3), (4, 5), (5, 3), (5, 6), (6, 7), (7, 8), (8, 9), (9, 7), (9, 10)]
def candidateR (i : Nat) : Nat := ([10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0] : List Nat)[i]?.getD 0
theorem candidate_distance : Exact candidateG 2 10 8 := by
  exact exact_distance candidateR [3, 4, 5, 6, 7, 8, 9, 10] (by decide) (by decide)
    (by decide) (by decide) (by decide)

-- distribution7  waiting_authorization → done
def distributionG : Graph := [(0, 1), (1, 2), (2, 3), (2, 4), (4, 2), (4, 5)]
def distributionR (i : Nat) : Nat := ([4, 3, 2, 6, 1, 0] : List Nat)[i]?.getD 0
theorem distribution_distance : Exact distributionG 1 5 3 := by
  exact exact_distance distributionR [2, 4, 5] (by decide) (by decide)
    (by decide) (by decide) (by decide)

-- distribution7  waiting_authorization → publish_failed
def failedG : Graph := [(0, 1), (1, 2), (2, 3), (2, 4), (4, 2), (4, 5)]
def failedR (i : Nat) : Nat := ([3, 2, 1, 0, 2, 6] : List Nat)[i]?.getD 0
theorem failed_distance : Exact failedG 1 3 2 := by
  exact exact_distance failedR [2, 3] (by decide) (by decide)
    (by decide) (by decide) (by decide)

theorem cohort_lower {a b c d u v w x : Nat}
    (ha : Ordinary repairG 1 3 a u)
    (hb : Ordinary articleG 2 10 b v)
    (hc : Ordinary distributionG 1 5 c w)
    (hd : Ordinary distributionG 1 5 d x)
    : 16 ≤ a+b+c+d ∧ 4 ≤ u+v+w+x ∧ 20 ≤ a+b+c+d+u+v+w+x := by
  have pa := resolved_bound repair_distance ha
  have pb := resolved_bound article_distance hb
  have pc := resolved_bound distribution_distance hc
  have pd := resolved_bound distribution_distance hd
  omega

end Routes

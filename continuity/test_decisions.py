"""Bound synthetic observations for every classification, never live evidence."""

from dataclasses import replace
from unittest import TestCase

from continuity import decisions as d
from continuity import evidence as e
from continuity.evidence import Source as S
from continuity.test_evidence import host, key as k


class Fixture(TestCase):
    def setUp(self):
        self.ctx = host()
        self.root = k(40)
        self.principal = self.ctx.scope.principal
        self.case_key = e.CaseKey(k(5), k(6), k(7))
        self.attempt = e.Attempt(k(5), k(6), k(8), 4, self.principal,
                                 k(9), k(10), k(11), k(12), 1, k(13))
        self.operation = e.Operation(k(20), k(21), k(22), k(23), k(24), k(25))
        self.material = e.Material(k(6), k(14), k(15), k(16), k(17), 8, k(18), k(19),
                                   k(20), e.Protocol.REFERENCE)
        self.manifest = e.Manifest(k(21), "1" * 40, k(22), k(23), k(14), k(16), k(24), k(25))

    def proof(self, source, fact, root=None, observed=9, expires=11):
        return self.ctx.bind(source, self.root if root is None else root, fact, observed, expires)

    def delivery(self, item=None):
        m = item or self.material
        return e.Delivery(m, m.receiver, m.point, m.protocol, m.length, m.sha256,
                          k(29), k(30), True, True, True, m.adapter)

    def manifest_read(self, item=None):
        return e.ManifestRead(item or self.manifest, "2" * 40, True, True)


class CaseTests(Fixture):
    def setUp(self):
        super().setUp()
        actor, case = self.principal, self.case_key
        request = e.Receipt(k(31), e.Command.REQUEST, actor, True, case, k(32))
        resolve = e.Receipt(k(33), e.Command.RESOLVE, actor, True, case, k(34))
        requested = e.Event(k(35), request.command, e.EventKind.REQUEST, case,
                            case.visit, case.visit, actor, e.CaseStatus.OWNER_PENDING, 5, 5)
        resolved = e.Event(k(36), resolve.command, e.EventKind.RESOLVE, case,
                           case.visit, case.visit, actor, e.CaseStatus.RESOLVED, 6, 6)
        self.marker = e.Resolution(request.command, actor, request, requested,
                                   resolve.command, actor, resolve, resolved, True, True, True)
        self.case = e.Case(case, 7, e.CaseStatus.RESOLVED, self.attempt.activation,
                           actor, True, actor, (), e.Birth.LEGACY, False, None, False, None,
                           resolution=self.marker)
        self.open = replace(self.case, status=e.CaseStatus.OWNER_PENDING, resolution=None,
                            actions=(e.Action.RESOLVE, e.Action.ESCALATE))
        self.run = e.Execution(self.attempt, self.case_key, 7, True, True, True, True,
                               True, True, 1, True)
        self.end = e.Termination(self.attempt, e.End.SETTLED, k(37))

    def decide(self, case=None, **overrides):
        params = dict(attempt=self.attempt, generation=self.run.generation,
                      execution=self.proof(S.EXECUTION, self.run),
                      ending=self.proof(S.TERMINATION, self.end))
        params.update(overrides)
        return d.assistance(self.ctx, self.root, self.case_key,
                            self.proof(S.WORKFLOW, case or self.case), **params)

    def test_legacy_same_owner_open_denies_resume_preserves_remedies(self):
        result = self.decide(self.open)
        self.assertTrue(result.open)
        self.assertFalse(result.resume)
        self.assertEqual(result.owner_actions, self.open.actions)
        self.assertIsNone(result.intake)
        human = self.decide(replace(self.open, status=e.CaseStatus.HUMAN_REQUIRED))
        self.assertEqual(human.owner_actions, (e.Action.RESOLVE,))
        self.assertFalse(human.resume)
        for altered in (replace(self.open, owner=k(100)), replace(self.open, actions=()),
                        replace(self.open, managed=None), replace(self.open, active=False)):
            self.assertEqual(self.decide(altered).owner_actions, ())
        for birth in (e.Birth.MANAGED, e.Birth.UNKNOWN):
            result = self.decide(replace(self.open, birth=birth))
            self.assertEqual(result.owner_actions, (e.Action.RESOLVE,))
        linked = self.decide(replace(self.open, linked=True, binding=k(101)))
        self.assertEqual(linked.owner_actions, (e.Action.ESCALATE,))

    def test_no_intake_without_real_bound_managed_receipt(self):
        received = e.Intake(self.case_key, k(45), k(46), k(47), k(48), k(49), True)
        proof = self.proof(S.INTAKE, received)
        self.assertIsNone(self.decide(self.open, intake=proof).intake)
        managed = replace(self.open, managed=True, policy_digest=k(45), linked=True,
                          binding=k(46), birth=e.Birth.MANAGED)
        result = self.decide(managed, intake=proof)
        self.assertTrue(result.intake)
        self.assertEqual(result.owner_actions, ())
        self.assertFalse(result.resume)
        self.assertEqual(self.decide(replace(managed, linked_acceptance=True, review_effect=True,
                                             escalation_guard=True)).owner_actions, self.open.actions)
        for changed in (replace(received, instance=self.case_key.instance),
                        replace(received, policy_digest=k(50)), replace(received, binding=k(50)),
                        replace(received, key=replace(self.case_key, visit=k(50)))):
            self.assertIsNone(self.decide(managed, intake=self.proof(S.INTAKE, changed)).intake)
        self.assertFalse(self.decide(managed, intake=self.proof(
            S.INTAKE, replace(received, materialized=False))).intake)

    def test_managed_review_escalation_needs_exact_binding_not_child_acceptance(self):
        managed = replace(self.open, managed=True, policy_digest=k(45), linked=True,
                          binding=k(46), birth=e.Birth.MANAGED, review_effect=True,
                          escalation_guard=True, linked_acceptance=False)
        self.assertEqual(self.decide(managed).owner_actions, (e.Action.ESCALATE,))
        for linked, binding in ((True, None), (False, k(46)), (None, None),
                                (False, None), (None, k(46))):
            with self.subTest(linked=linked, has_binding=bool(binding)):
                broken = replace(managed, linked=linked, binding=binding)
                self.assertEqual(self.decide(broken).owner_actions, ())
        self.assertEqual(self.decide(self.open).owner_actions, self.open.actions)
        self.assertEqual(self.decide(replace(self.open, birth=e.Birth.UNKNOWN)).owner_actions,
                         (e.Action.RESOLVE,))

    def test_inconsistent_case_state_never_produces_eligibility(self):
        for change in (dict(review_effect=True), dict(linked_acceptance=True),
                       dict(linked=False, binding=k(65)), dict(linked=None)):
            with self.subTest(fields=tuple(change)):
                self.assertEqual(self.decide(replace(self.open, **change)).owner_actions, ())
                self.assertFalse(self.decide(replace(self.case, **change)).resume)
        with self.subTest(open_and_resolved=True):
            self.assertEqual(self.decide(replace(self.open, resolution=self.marker)).owner_actions, ())
        with self.subTest(resolved_with_open_actions=True):
            self.assertFalse(self.decide(replace(self.case, actions=self.open.actions)).resume)

    def test_native_resume_same_owner_and_latest_known_attempt(self):
        self.assertTrue(self.decide().resume)
        for case in (replace(self.case, status=e.CaseStatus.VOID), replace(self.case, active=False),
                     replace(self.case, activation=k(44)), replace(self.case, assignee=k(44)),
                     replace(self.case, key=replace(self.case_key, visit=k(44))),
                     replace(self.case, version=8), replace(self.case, linked=None),
                     replace(self.case, managed=True), replace(self.case, resolution=None)):
            self.assertFalse(self.decide(case).resume)
        for field in ("delivered", "needs_review", "run_ended_no_submission", "baseline_at_plan",
                      "no_blockers", "authorized_executor", "unconsumed"):
            with self.subTest(field=field):
                run = replace(self.run, **{field: False})
                self.assertFalse(self.decide(execution=self.proof(S.EXECUTION, run)).resume)
        for changed in (replace(self.run, latest=replace(self.attempt, attempt=k(50))),
                        replace(self.run, case=replace(self.case_key, case=k(50))),
                        replace(self.run, current_version=8)):
            self.assertFalse(self.decide(execution=self.proof(S.EXECUTION, changed)).resume)
        for missing in ("attempt", "execution", "ending", "generation"):
            self.assertFalse(self.decide(**{missing: None}).resume)
        for generation in (0, True, self.run.generation + 1):
            self.assertFalse(self.decide(generation=generation).resume)
        changed = self.proof(S.EXECUTION, replace(self.run, generation=2))
        self.assertFalse(self.decide(execution=changed).resume)

    def test_end_cannot_be_inferred_from_a_fallback_or_local_history(self):
        for state in e.End:
            if state is not e.End.SETTLED:
                current = self.proof(S.TERMINATION, replace(self.end, state=state))
                backup = self.proof(S.ALTERNATE, self.end)
                self.assertFalse(self.decide(ending=current).resume)
                self.assertFalse(self.decide(ending=current, alternate=backup).resume)
                self.assertFalse(self.decide(ending=None, alternate=backup).resume)
                self.assertFalse(self.decide(alternate=self.proof(
                    S.ALTERNATE, replace(self.end, state=state))).resume)
        self.assertFalse(self.decide(ending=self.proof(S.TERMINATION, replace(
            self.end, receipt=None))).resume)
        for field in ("instance", "visit", "activation", "executor", "attempt", "request",
                      "handle", "process", "locator", "sequence", "baseline"):
            changed = replace(self.attempt, **{field: 12 if field in ("sequence", "baseline") else k(99)})
            self.assertFalse(self.decide(ending=self.proof(
                S.TERMINATION, replace(self.end, attempt=changed))).resume)

    def test_each_command_event_case_join_and_scale(self):
        r = self.marker
        bad = [replace(r, request_command=k(55)), replace(r, resolver=k(55)),
               replace(r, authorized_owner_at_resolution=False), replace(r, unique_join=False),
               replace(r, earliest_current_marker=False), replace(r, requester=k(55)),
               replace(r, requested=replace(r.requested, sequence=4, version=4)),
               replace(r, resolved=replace(r.resolved, sequence=5, version=5)),
               replace(r, resolved=replace(r.resolved, sequence=8, version=8))]
        for command, event in (("request", "requested"), ("resolve", "resolved")):
            receipt, ev = getattr(r, command), getattr(r, event)
            receipt_changes = (dict(kind=e.Command.POLICY), dict(command=k(56)), dict(actor=k(56)),
                               dict(case=replace(self.case_key, case=k(56))), dict(success=False))
            bad.extend(replace(r, **{command: replace(receipt, **delta)}) for delta in receipt_changes)
            kind = e.EventKind.REQUEST if event == "resolved" else e.EventKind.RESOLVE
            event_changes = (dict(kind=kind), dict(command=k(56)), dict(actor=k(56)),
                             dict(status=e.CaseStatus.VOID), dict(case=replace(self.case_key, case=k(56))),
                             dict(version=99), dict(source_visit=k(56)), dict(target_visit=k(56)))
            bad.extend(replace(r, **{event: replace(ev, **delta)}) for delta in event_changes)
        for i, altered in enumerate(bad):
            with self.subTest(index=i):
                self.assertFalse(self.decide(replace(self.case, resolution=altered)).resume)

    def test_policy_requires_system_receipt_and_persisted_attempt(self):
        actor, r = k(57), self.marker
        system = e.Receipt(k(58), e.Command.POLICY, actor, True, self.case_key, k(59))
        policy = e.Policy(system, e.PolicyReason.STALE, self.attempt.attempt, self.attempt.activation, True)
        marker = replace(r, requester=actor, policy=policy, requested=replace(r.requested, actor=actor),
                         request=replace(r.request, actor=actor, synthetic_policy=True,
                                         idempotency=e.ref("policy-req", system.command)))
        self.assertTrue(self.decide(replace(self.case, resolution=marker)).resume)
        for altered in (None, replace(policy, last_attempt=k(60)), replace(policy, activation=k(60)),
                        replace(policy, persisted_source=False),
                        replace(policy, system=replace(system, command=k(60))),
                        replace(policy, system=replace(system, success=False)),
                        replace(policy, system=replace(system, actor=k(60)))):
            self.assertFalse(self.decide(replace(
                self.case, resolution=replace(marker, policy=altered))).resume)


class MaterialTests(Fixture):
    def test_every_binding_requires_real_receipt(self):
        other = replace(self.material, receiver=k(90), point=k(91))
        needs = self.material, other
        first = self.proof(S.RECEIVER, self.delivery())
        second = self.proof(S.RECEIVER, self.delivery(other))
        self.assertTrue(d.materials(self.ctx, self.root, needs, (first, second)).ok)
        for observations in ((first,), (first, first), (first, second, second),
                             (first, self.proof(S.RECEIVER, self.delivery(other), k(55))),
                             (first, self.proof(S.MANIFEST, self.delivery(other)))):
            self.assertFalse(d.materials(self.ctx, self.root, needs, observations).ok)
        for attr in ("visit", "workbench", "asset", "revision", "media", "receiver", "point", "sha256"):
            changed = replace(self.material, **{attr: k(49)})
            self.assertFalse(d.materials(self.ctx, self.root, (changed,), (first,)).ok)

    def test_reference_and_envelope_do_not_substitute(self):
        receipt = self.delivery()
        for delta in (dict(protocol=e.Protocol.ENVELOPE), dict(adapter=k(1)),
                      dict(receiver=k(1)), dict(point=k(1)), dict(length=7), dict(sha256=k(1)),
                      dict(authorized=False), dict(refetched=False), dict(consumed=False)):
            read = self.proof(S.RECEIVER, replace(receipt, **delta))
            self.assertFalse(d.materials(self.ctx, self.root, (self.material,), (read,)).ok)
        envelope = replace(self.material, protocol=e.Protocol.ENVELOPE, adapter=k(12))
        read = self.proof(S.RECEIVER, self.delivery(envelope))
        self.assertTrue(d.materials(self.ctx, self.root, (envelope,), (read,)).ok)

    def test_manifest_requires_actual_object_and_both_digests_at_pinned_commit(self):
        m = self.manifest
        def verified(value):
            return d.materials(self.ctx, self.root, (), (), (m,), (self.proof(S.MANIFEST, value),)).ok
        self.assertTrue(verified(self.manifest_read()))
        self.assertFalse(verified(replace(self.manifest_read(), fetched=False)))
        self.assertFalse(verified(replace(self.manifest_read(), binding_verified=False)))
        for delta in (dict(repository=k(80)), dict(commit="8" * 40), dict(path=k(80)),
                      dict(kind=k(80)), dict(workbench=k(80)), dict(revision=k(80)),
                      dict(file_sha256=m.canonical_sha256), dict(canonical_sha256=m.file_sha256)):
            self.assertFalse(verified(self.manifest_read(replace(m, **delta))))


class VersionTests(Fixture):
    def setUp(self):
        super().setUp()
        self.before = e.Continuity(k(31), k(32), 3, (1, 2, 3), (1,), (self.attempt,),
                                   k(33), k(34), 2, 200, k(35), k(36))
        self.reader = e.Reader(k(37), self.before, True, True, False)
        self.restart = e.Restart(k(37), e.ref("restart", k(71), 4), 8)
        self.target = e.Target(self.manifest, k(33), k(34), k(35))
        self.original = e.Run(k(40), 3, k(41), k(42), k(43), k(43), k(44), 1015)
        self.retry = e.Run(k(40), 3, k(45), k(46), k(47), k(47), k(44), None, k(41))
        self.source = e.SourceTarget(k(48), "c" * 40, k(49), k(50))
        self.plan = e.VersionPlan(self.target, (self.original, self.retry), k(51), (self.source,))
        self.configuration = e.Configuration(self.target, True, True, True)
        self.schedule = e.Schedule(self.target, self.plan.chain, True, True)
        self.execution = e.RunExecution(self.retry, self.target, k(52), True)
        self.outcome = e.RunBusiness(self.retry, self.target, k(51), k(52), k(53), True)
        self.repo = e.SourceResult(self.source, k(50), k(54), True)
        self.tests = e.Tests(self.source, self.source.commit, k(55), True)
        self.reads = d.VersionEvidence(self.proof(S.MANIFEST, self.manifest_read()),
                                       self.proof(S.CHECKER, self.configuration),
                                       self.proof(S.SCHEDULER, self.schedule),
                                       self.proof(S.RUNNER, self.execution),
                                       self.proof(S.BUSINESS, self.outcome),
                                       (self.proof(S.REPOSITORY, self.repo),),
                                       (self.proof(S.CI, self.tests),))

    def version(self, plan=None, **changed):
        return d.versions(self.ctx, self.root, plan or self.plan, replace(self.reads, **changed))

    def compatible(self, reader, **params):
        return d.compatible(self.ctx, self.root, k(37), self.before,
                            self.proof(S.CHECKER, reader), **params)

    def post(self, result, *, restart=None, source=S.TERMINATION, **params):
        return self.proof(source, e.RestartRead(restart or self.restart, result), **params)

    def custody(self, reader, **params):
        return self.compatible(replace(reader, restart=self.restart),
                               expected_restart=self.restart, **params)

    def test_no_downgrade_that_loses_history_or_protected_state(self):
        safe = replace(self.reader, would_discard=False)
        self.assertTrue(self.compatible(safe))
        for delta in (dict(checkpoint=k(79)), dict(ledger=k(79)), dict(high_water=2),
                      dict(issued=(2, 3)), dict(archived=()), dict(dependencies=()),
                      dict(progress=k(79)), dict(unresolved=k(79)), dict(spent=1),
                      dict(deadline=201), dict(registration=k(79)), dict(checker=k(79))):
            self.assertFalse(self.compatible(replace(
                safe, recovered=replace(self.before, **delta))))
        for delta in (dict(candidate=k(78)), dict(restarted=False), dict(compatible=False)):
            self.assertFalse(self.compatible(replace(safe, **delta)))

    def test_omitted_loss_classification_preserves_unreleased_dependency(self):
        # Equal issuance, retained archive and a successful restart do not
        # establish that the original termination query still works.
        self.assertFalse(self.compatible(self.reader))
        self.assertIsNone(self.reader.would_discard)
        for risk in (None, True, False):
            reader = replace(self.reader, would_discard=risk)
            self.assertEqual(self.compatible(reader), risk is False)
            self.assertEqual(self.compatible(reader, deletes_evidence=False), risk is False)
            self.assertFalse(self.compatible(reader, deletes_evidence=True))
        safe = replace(self.reader, would_discard=False)
        for invalid in (self.proof(S.ALTERNATE, safe), self.proof(S.CHECKER, safe, expires=10),
                        self.proof(S.CHECKER, safe, root=k(99))):
            self.assertFalse(d.compatible(self.ctx, self.root, k(37), self.before, invalid))

    def test_invalid_host_risk_cannot_establish_safety_by_truthiness(self):
        safe = replace(self.reader, would_discard=False)
        for invalid in (0, 1, "", "false", (), None):
            self.assertFalse(self.compatible(safe, deletes_evidence=invalid))
            if invalid is not None:
                with self.assertRaises(ValueError):
                    replace(self.reader, would_discard=invalid)

    def test_empty_dependency_set_still_needs_an_intact_restart(self):
        self.before = replace(self.before, dependencies=())
        reader = replace(self.reader, recovered=self.before)
        self.assertTrue(self.compatible(reader))
        self.assertTrue(self.compatible(reader, deletes_evidence=True))
        self.assertTrue(self.compatible(replace(reader, would_discard=True)))
        self.assertFalse(self.compatible(replace(reader, restarted=False)))
        self.assertFalse(self.compatible(replace(reader, recovered=replace(self.before, archived=()))))

    def test_explicit_no_loss_cannot_override_a_failed_original_query(self):
        end = e.Termination(self.attempt, e.End.SETTLED, k(38))
        reader = replace(self.reader, would_discard=False, independent_transfer=True,
                         pre_restart=(end,))
        self.assertTrue(self.compatible(reader))
        for invalid in (replace(end, state=e.End.EVICTED, receipt=None),
                        replace(end, state=e.End.NEVER, receipt=None),
                        replace(end, state=e.End.MISSING, receipt=None),
                        replace(end, state=e.End.PENDING), replace(end, receipt=k(39))):
            with self.subTest(state=invalid.state):
                post = self.proof(S.TERMINATION, invalid, observed=10)
                self.assertFalse(self.compatible(reader, transferred=(post,)))

    def test_ordinary_end_proof_cannot_prove_any_restart(self):
        end = e.Termination(self.attempt, e.End.SETTLED, k(38))
        for observed in (7, 9, 10):
            old = self.proof(S.TERMINATION, end, observed=observed)
            for candidate in (k(37), k(38)):
                reader = replace(self.reader, candidate=candidate, would_discard=True,
                                 independent_transfer=True, pre_restart=(end,))
                with self.subTest(observed=observed, candidate=candidate):
                    self.assertFalse(d.compatible(self.ctx, self.root, candidate, self.before,
                                                  self.proof(S.CHECKER, reader), (old,)))

    def test_releasing_one_dependency_cannot_mask_another_loss(self):
        other = replace(self.attempt, process=k(87), sequence=2)
        self.before = replace(self.before, dependencies=(self.attempt, other))
        first = e.Termination(self.attempt, e.End.SETTLED, k(38))
        last = e.Termination(other, e.End.SETTLED, k(39))
        reader = replace(self.reader, recovered=self.before, would_discard=False,
                         independent_transfer=True, pre_restart=(first, last))
        release = e.Release(self.attempt, (k(61),), (k(61),), (k(62),), True)
        lost = replace(last, state=e.End.EVICTED, receipt=None)
        self.assertFalse(self.compatible(reader, releases=(self.proof(S.SETTLEMENT, release),),
                                         transferred=(self.proof(S.TERMINATION, first),
                                                      self.proof(S.TERMINATION, lost))))

    def test_restart_observation_window_and_unique_host_expectation(self):
        end = e.Termination(self.attempt, e.End.SETTLED, k(38))
        reader = replace(self.reader, independent_transfer=True, pre_restart=(end,),
                         restart=self.restart)

        def check(report, post, expected):
            return d.compatible(self.ctx, self.root, k(37), self.before, report, (post,),
                                expected_restart=expected)

        report = self.proof(S.CHECKER, reader)
        good = self.post(end)
        # The report at 9 and lookup need not arrive in that order. Both
        # must follow the original restart at 8 and be current at 10.
        for observed in (7, 8, 9, 10):
            self.assertEqual(check(report, self.post(end, observed=observed), self.restart),
                             observed >= 8)
            self.assertEqual(check(self.proof(S.CHECKER, reader, observed=observed),
                                   good, self.restart), observed >= 8)
        self.assertFalse(check(report, good, None))
        self.assertFalse(check(report, good, k(99)))
        safe = replace(reader, would_discard=False)
        self.assertTrue(self.compatible(safe, expected_restart=self.restart))
        self.assertFalse(self.compatible(safe))
        self.assertFalse(self.compatible(replace(safe, restart=None), expected_restart=self.restart))
        for other in (replace(self.restart, token=k(99)), replace(self.restart, at=7),
                      replace(self.restart, candidate=k(98))):
            old = self.proof(S.CHECKER, replace(reader, restart=other))
            wrong = self.post(end, restart=other)
            for current, post in ((old, good), (report, wrong), (old, wrong)):
                self.assertFalse(check(current, post, self.restart))
            # Even a matching pair cannot supply its own expectation.
            self.assertFalse(check(report, good, other))
        foreign = replace(self.restart, candidate=k(98))
        self.assertFalse(check(self.proof(S.CHECKER, replace(reader, restart=foreign)),
                               self.post(end, restart=foreign), foreign))

    def test_safe_reader_still_checks_each_supplied_original_answer(self):
        end = e.Termination(self.attempt, e.End.SETTLED, k(38))
        reader = replace(self.reader, would_discard=False, pre_restart=(end,))
        extra = replace(end, attempt=replace(self.attempt, sequence=9))
        good = self.post(end)
        self.assertTrue(self.custody(reader, transferred=(good,)))
        for state in e.End:
            if state is not e.End.SETTLED:
                changed = replace(end, state=state)
                self.assertFalse(self.custody(reader, transferred=(self.post(changed),)))
        for reads in (None, [], (self.post(replace(end, receipt=k(39))),),
                      (self.post(replace(end, receipt=None)),), (good, good),
                      (self.post(end, observed=7),), (self.post(end, expires=10),),
                      (self.post(end, source=S.ALTERNATE),), (good, self.post(extra))):
            self.assertFalse(self.custody(reader, transferred=reads))
        for prior in ((end, end), (end, extra), (extra,)):
            self.assertFalse(self.custody(replace(reader, pre_restart=prior), transferred=(good,)))

    def test_partial_release_filters_only_the_matching_attempt(self):
        other = replace(self.attempt, process=k(87), sequence=2)
        self.before = replace(self.before, dependencies=(self.attempt, other))
        first = e.Termination(self.attempt, e.End.SETTLED, k(38))
        last = e.Termination(other, e.End.PENDING, k(39))
        release = e.Release(self.attempt, (k(61),), (k(61),), (k(62),), True)
        released = self.proof(S.SETTLEMENT, release)
        lost_a = self.post(replace(first, state=e.End.EVICTED, receipt=None))
        lost_b = self.post(replace(last, state=e.End.MISSING, receipt=None))
        for risk in (None, False, True):
            reader = replace(self.reader, recovered=self.before, would_discard=risk,
                             independent_transfer=True, pre_restart=(first, last))
            for reads in ((self.post(last),), (lost_a, self.post(last))):
                self.assertTrue(self.custody(reader, releases=(released,), transferred=reads))
            self.assertFalse(self.custody(reader, releases=(released,),
                                          transferred=(self.post(first), lost_b)))
            self.assertFalse(self.custody(reader, transferred=(lost_a, self.post(last))))
            other_release = self.proof(S.SETTLEMENT, replace(release, attempt=other, receipts=(k(63),)))
            self.assertTrue(self.compatible(reader, releases=(released, other_release)))

    def test_unclassified_reader_requires_the_same_positive_native_result(self):
        end = e.Termination(self.attempt, e.End.SETTLED, k(38))
        reader = replace(self.reader, independent_transfer=True, pre_restart=(end,))
        good = self.post(end)
        self.assertTrue(self.custody(reader, transferred=(good,)))
        explicit = replace(reader, would_discard=False)
        self.assertTrue(self.custody(explicit, deletes_evidence=True, transferred=(good,)))
        self.assertFalse(self.custody(replace(reader, independent_transfer=False),
                                      transferred=(good,)))
        evicted = self.post(replace(end, state=e.End.EVICTED, receipt=None))
        never = self.post(replace(end, state=e.End.NEVER, receipt=None), source=S.ALTERNATE)
        for reads in ((), (evicted,), (never,), (evicted, never), (self.post(end, source=S.ALTERNATE),),
                      (self.post(end, expires=10),),
                      (self.post(end, root=k(99)),),
                      (self.post(replace(end, receipt=k(39))),)):
            self.assertFalse(self.custody(reader, transferred=reads))
        wrong = replace(end, attempt=replace(self.attempt, locator=k(39)))
        for invalid in (wrong, replace(end, state=e.End.MISSING), replace(end, receipt=None)):
            # Matching both sides cannot substitute another key or an empty result.
            self.assertFalse(self.custody(replace(reader, pre_restart=(invalid,)),
                                          transferred=(self.post(invalid),)))

    def test_only_the_unreleased_original_keys_need_transfer(self):
        other = replace(self.attempt, process=k(88), sequence=2)
        self.before = replace(self.before, dependencies=(self.attempt, other))
        reader = replace(self.reader, recovered=self.before)
        first = e.Release(self.attempt, (k(61),), (k(61),), (k(62),), True)
        released = self.proof(S.SETTLEMENT, first)
        last = self.proof(S.SETTLEMENT, replace(first, attempt=other, receipts=(k(63),)))
        self.assertFalse(self.compatible(reader, releases=(released,)))
        self.assertTrue(self.compatible(reader, releases=(released, last)))
        end = e.Termination(other, e.End.PENDING, k(38))
        moved = replace(reader, independent_transfer=True, pre_restart=(end,))
        good = self.post(end)
        self.assertTrue(self.custody(moved, releases=(released,), transferred=(good,)))
        self.assertFalse(self.custody(moved, releases=(last,), transferred=(good,)))
        self.assertFalse(self.custody(moved, transferred=(good, good)))
        for bad in (self.proof(S.SETTLEMENT, first, expires=10),
                    self.proof(S.SETTLEMENT, replace(first, complete=False))):
            self.assertFalse(self.custody(moved, releases=(bad,), transferred=(good,)))

    def test_deletion_needs_original_authority_recheck_after_transfer(self):
        end = e.Termination(self.attempt, e.End.SETTLED, k(38))
        reader = replace(self.reader, would_discard=True, independent_transfer=True, pre_restart=(end,))
        good = self.post(end)
        self.assertTrue(self.custody(reader, transferred=(good,)))
        # Preserving an independently readable pending receipt does not turn
        # that receipt into termination evidence for a resume.
        pending = replace(end, state=e.End.PENDING)
        self.assertTrue(self.custody(replace(reader, pre_restart=(pending,)),
                                     transferred=(self.post(pending),)))
        self.assertFalse(self.compatible(self.reader, deletes_evidence=True))
        self.assertFalse(self.custody(replace(reader, independent_transfer=False), transferred=(good,)))
        for transferred in ((), (good, good), (self.post(end, source=S.ALTERNATE),),
                            (self.post(replace(end, receipt=k(39))),),
                            (self.post(replace(end, state=e.End.EVICTED)),)):
            self.assertFalse(self.custody(reader, transferred=transferred))

    def test_release_requires_every_consumer_and_preserves_dependency_history(self):
        reader = replace(self.reader, would_discard=True)
        record = e.Release(self.attempt, (k(61), k(62)), (k(62), k(61)), (k(63), k(64)), True)
        released = self.proof(S.SETTLEMENT, record)
        self.assertTrue(self.compatible(reader, releases=(released,)))
        lost = replace(reader, recovered=replace(self.before, dependencies=()))
        self.assertFalse(self.compatible(lost, releases=(released,)))
        for changes in (dict(released=(k(61),)), dict(receipts=(k(63),)),
                        dict(receipts=(k(63), k(63))), dict(complete=False),
                        dict(attempt=replace(self.attempt, locator=k(61)))):
            partial = self.proof(S.SETTLEMENT, replace(record, **changes))
            self.assertFalse(self.compatible(reader, releases=(partial,)))
        self.assertFalse(self.compatible(reader, releases=(self.proof(S.ALTERNATE, record),)))
        self.assertFalse(self.compatible(reader, releases=(released, released)))

    def test_trigger_execution_and_business_are_distinct(self):
        self.assertTrue(self.version().ok)
        trigger = self.version(execution=None, business=None)
        self.assertTrue(trigger.trigger)
        self.assertIsNone(trigger.execution)
        self.assertIsNone(trigger.business)
        self.assertFalse(trigger.ok)
        self.assertFalse(self.version(business=None).ok)
        for changed in (dict(task=k(54)), dict(execution_receipt=k(54)), dict(accepted=False),
                        dict(run=self.original), dict(used=replace(self.target, optimizer=k(77)))):
            self.assertFalse(self.version(business=self.proof(
                S.BUSINESS, replace(self.outcome, **changed))).ok)
        for changed in (self.original, replace(self.retry, run=k(76)), replace(self.retry, job=k(76)),
                        replace(self.retry, revision=4)):
            self.assertFalse(self.version(execution=self.proof(
                S.RUNNER, replace(self.execution, run=changed))).ok)

    def test_retry_requires_original_occurrence_not_run_and_unbroken_native_chain(self):
        self.assertTrue(self.version().schedule)
        for delta in (dict(parent=self.original.run), dict(parent=None), dict(slot=1015),
                      dict(revision=4), dict(job=k(79)), dict(payload_hash=k(79)),
                      dict(occurrence=self.original.occurrence), dict(run=self.original.run),
                      dict(request=self.original.request, idempotency=self.original.request),
                      dict(request=k(70)), dict(idempotency=k(70))):
            with self.subTest(keys=tuple(delta)):
                retry = replace(self.retry, **delta)
                chain = self.original, retry
                result = self.version(replace(self.plan, chain=chain),
                                      schedule=self.proof(S.SCHEDULER, replace(self.schedule, chain=chain)),
                                      execution=self.proof(S.RUNNER, replace(self.execution, run=retry)),
                                      business=self.proof(S.BUSINESS, replace(self.outcome, run=retry)))
                self.assertFalse(result.ok)
        self.assertFalse(self.version(replace(self.plan, chain=(self.retry,))).ok)
        self.assertFalse(self.version(replace(self.plan, chain=())).ok)

    def test_account_rechecks_the_promised_run(self):
        promise = e.Promise(self.root, k(72), k(73), k(74), (k(75),), versions=self.plan)
        roster = e.Roster(k(76), k(77), (promise,))
        members = self.proof(S.MEMBERSHIP, e.Membership(roster), e.ref("roster", roster))
        item = d.Item(self.root,
                      self.proof(S.ACCEPTANCE, e.Acceptance(promise, promise.outputs, k(78), True)),
                      self.proof(S.SETTLEMENT, e.Settlement(promise, True, True, (), k(79))),
                      versions=self.reads)
        self.assertTrue(d.account(self.ctx, roster, members, (item,)).clear)
        for evidence in (None, replace(self.reads, execution=None), replace(self.reads, tests=())):
            report = d.account(self.ctx, roster, members, (replace(item, versions=evidence),))
            self.assertEqual(report.rows[0].gaps, (d.Gap.VERSION,))
            self.assertFalse(report.clear)

    def _version_report(self, evidence, trace_time=9):
        promise = e.Promise(self.root, k(72), k(73), k(74), (k(75),), versions=self.plan)
        roster = e.Roster(k(76), k(77), (promise,))
        batch = e.ref("roster", roster)
        members = self.proof(S.MEMBERSHIP, e.Membership(roster), batch)
        trace = self.proof(S.INTERVENTION, e.Intervention(roster, True, ()), batch, observed=trace_time)
        item = d.Item(self.root,
                      self.proof(S.ACCEPTANCE, e.Acceptance(promise, promise.outputs, k(78), True)),
                      self.proof(S.SETTLEMENT, e.Settlement(promise, True, True, (), k(79))),
                      versions=evidence)
        return d.account(self.ctx, roster, members, (item,), trace)

    def test_a_negative_trigger_cannot_clear_even_with_execution_and_business(self):
        schedule = self.proof(S.SCHEDULER, replace(self.schedule, triggered=False))
        version = self.version(schedule=schedule)
        report = self._version_report(replace(self.reads, schedule=schedule))
        self.assertTrue(version.schedule)
        self.assertFalse(version.trigger)
        self.assertEqual((version.ok, report.clear, report.unattended), (False, False, False))
        self.assertEqual(report.rows[0].gaps, (d.Gap.VERSION,))
        self.assertTrue(self._version_report(self.reads).unattended)

    def test_intervention_must_cover_each_version_evidence_source(self):
        for field in ("manifest", "configuration", "schedule", "execution", "business",
                      "repositories", "tests"):
            original = getattr(self.reads, field)
            one = original[0] if isinstance(original, tuple) else original
            late = self.proof(one.source, one.fact, observed=10)
            evidence = replace(self.reads, **{field: (late,) if isinstance(original, tuple) else late})
            with self.subTest(field=field):
                result = self._version_report(evidence)
                self.assertTrue(result.clear)
                self.assertIsNone(result.unattended)
                self.assertTrue(self._version_report(evidence, trace_time=10).unattended)

    def test_configuration_is_not_source_delivery(self):
        self.assertIsNone(self.version(tests=()).source)
        self.assertFalse(self.version(repositories=()).ok)
        self.assertFalse(self.version(tests=(self.proof(
            S.CI, replace(self.tests, tested_commit="d" * 40)),)).ok)
        self.assertFalse(self.version(repositories=(self.proof(
            S.REPOSITORY, replace(self.repo, result=k(77))),)).ok)
        for field in ("infrastructure_verified", "immutable_published_definition", "optimizer_target_verified"):
            result = self.version(configuration=self.proof(S.CHECKER, replace(
                self.configuration, **{field: False})))
            self.assertFalse(result.ok)
        self.assertFalse(self.version(manifest=None).ok)
        target = replace(self.target, manifest=replace(self.manifest, commit="4" * 40))
        mismatch = self.version(configuration=self.proof(
            S.CHECKER, replace(self.configuration, target=target)))
        self.assertFalse(mismatch.manifest)
        self.assertFalse(mismatch.configuration)
        self.assertTrue(mismatch.infrastructure)
        config_only = self.version(replace(self.plan, sources=()), repositories=(), tests=())
        self.assertTrue(config_only.ok)
        self.assertIsNone(config_only.source)
        self.assertFalse(config_only.source_required)


class OperationTests(Fixture):
    def setUp(self):
        super().setUp()
        self.scope = e.ref("operation", self.root, self.operation)
        self.grant = e.Grant(self.operation, k(23), k(24), self.principal, self.scope,
                             1, 3, 11, self.ctx.scope.epoch, e.Authority.GRANTED)
        self.effect = e.Effect(self.operation, e.Outcome.ABSENT, k(27))
        self.guard = e.Guard(self.operation, self.ctx.scope.epoch, True, True, True, True)
        self.need = e.Need(self.operation, e.Question(k(31), 1), k(32), k(33),
                           k(34), self.scope, True, True, True)

    def decide(self, **changed):
        values = dict(effect=self.proof(S.PLATFORM, self.effect),
                      approval=self.proof(S.AUTHORITY, self.grant),
                      guard=self.proof(S.PROVIDER, self.guard))
        values.update(changed)
        return d.operation(self.ctx, self.root, self.operation, **values)

    def test_only_confirmed_absence_live_authority_and_provider_fence(self):
        self.assertTrue(self.decide().native_check)
        for field in ("effect", "guard", "approval"):
            self.assertFalse(self.decide(**{field: None}).native_check)
        self.assertIs(self.decide(approval=None).authority, e.Authority.UNKNOWN)
        for field in ("final_atomic", "exclude_late", "exclude_repeat", "prerequisites"):
            denied = self.decide(guard=self.proof(S.PROVIDER, replace(self.guard, **{field: False})))
            self.assertFalse(denied.native_check)
        for delta in (dict(grantee=k(98)), dict(scope=k(98)), dict(epoch=12), dict(issued=11),
                      dict(valid_from=11), dict(valid_from=11, expires=12), dict(expires=10),
                      dict(status=e.Authority.REVOKED), dict(status=e.Authority.DENIED)):
            self.assertFalse(self.decide(approval=self.proof(
                S.AUTHORITY, replace(self.grant, **delta))).native_check)
        self.assertFalse(self.decide(approval=self.proof(
            S.AUTHORITY, replace(self.grant, issued=10), observed=9)).native_check)

    def test_no_cross_operation_borrowing(self):
        for attr in ("platform", "account", "action", "version", "digest", "intent"):
            other = replace(self.operation, **{attr: k(98)})
            for arg, src, fact in (("guard", S.PROVIDER, self.guard),
                                   ("approval", S.AUTHORITY, self.grant),
                                   ("effect", S.PLATFORM, self.effect)):
                self.assertFalse(self.decide(**{arg: self.proof(
                    src, replace(fact, operation=other))}).native_check)
        self.assertFalse(self.decide(effect=self.proof(S.PLATFORM, self.effect, k(88))).native_check)

    def test_after_revocation_old_effect_still_counts_no_second_check(self):
        revoked = self.proof(S.AUTHORITY, replace(self.grant, status=e.Authority.REVOKED))
        for state in e.Outcome:
            result = self.decide(effect=self.proof(S.PLATFORM, replace(self.effect, outcome=state)),
                                 approval=revoked)
            self.assertIs(result.authority, e.Authority.REVOKED)
            self.assertIs(result.effect, state if state in (e.Outcome.APPLIED, e.Outcome.DENIED,
                                                            e.Outcome.ABSENT) else e.Outcome.UNKNOWN)
            self.assertFalse(result.native_check)
        for state in (e.Outcome.DRAFT, e.Outcome.PENDING, e.Outcome.TIMEOUT,
                      e.Outcome.RESTRICTED, e.Outcome.UNKNOWN, e.Outcome.DENIED, e.Outcome.APPLIED):
            self.assertFalse(self.decide(effect=self.proof(
                S.PLATFORM, replace(self.effect, outcome=state))).native_check)
        self.assertFalse(self.decide(effect=self.proof(
            S.PLATFORM, replace(self.effect, receipt=None))).native_check)

    def test_personal_need_delivery_and_answer_each_require_their_own_evidence(self):
        self.assertIsNone(self.decide(approval=None).question)
        for delta in (dict(nondelegable=False), dict(sole_provider=False), dict(no_alternative=False),
                      dict(scope=k(91)), dict(question=replace(self.need.question, revision=0))):
            self.assertIsNone(self.decide(need=self.proof(
                S.NECESSITY, replace(self.need, **delta))).question)
        need = self.proof(S.NECESSITY, self.need)
        result = self.decide(approval=None, need=need)
        self.assertEqual(result.question, self.need.question)
        self.assertIsNone(result.asked)
        self.assertIsNone(result.answered)
        self.assertFalse(self.decide(need=need).native_check)
        receipt = e.Asked(self.need.question, self.need.person, k(61), True)
        answer = e.Answer(self.need.question, self.need.person, k(62), True)
        result = self.decide(need=need, delivery=self.proof(S.DELIVERY, receipt),
                             answer=self.proof(S.ANSWER, answer))
        self.assertTrue(result.asked)
        self.assertTrue(result.answered)
        result = self.decide(need=need, delivery=self.proof(S.DELIVERY, replace(
            receipt, question=replace(self.need.question, revision=2))),
            answer=self.proof(S.ANSWER, replace(answer, person=k(90))))
        self.assertIsNone(result.asked)
        self.assertIsNone(result.answered)


class DedupeTests(Fixture):
    def setUp(self):
        super().setUp()
        self.key = e.BusinessKey(k(10), k(11), k(12), k(13))
        self.alias = replace(self.key, origin=k(14))
        self.query = e.Query(self.key, (self.alias,))
        self.census = e.Census(self.query, k(16), True, True, True, True, True, True, ())
        self.fence = e.CreateFence(self.query, k(16), True, True)
        self.match = e.Match(self.alias, k(18), e.Lifecycle.ACTIVE, e.Status.ACTIVE,
                             e.Executor.HUMAN, None)

    def classify(self, *matches, **changes):
        census = replace(self.census, matches=matches, **changes)
        return d.dedupe(self.ctx, self.root, self.query, self.proof(S.CENSUS, census),
                        self.proof(S.CREATE, self.fence))

    def test_hr_filter_is_strict_and_human_work_still_blocks_creation(self):
        self.assertTrue(d.hr_agent("active", "active", "AGENT"))
        self.assertFalse(d.hr_agent("terminal", "active", "AGENT"))
        self.assertFalse(d.hr_agent("active", "cancelled", "AGENT"))
        self.assertFalse(d.hr_agent("active", "active", "HUMAN"))
        self.assertFalse(d.hr_agent("active", "active", None))
        self.assertIs(self.classify(self.match), d.Dedupe.EXISTS)
        self.assertIs(self.classify(replace(self.match, executor=e.Executor.AGENT)), d.Dedupe.EXISTS)
        self.assertIs(self.classify(replace(self.match, executor=None)), d.Dedupe.UNKNOWN)

    def test_full_negative_query_and_commit_barrier(self):
        self.assertIs(self.classify(), d.Dedupe.NATIVE_CHECK)
        for field in ("authorized", "single_snapshot", "all_pages", "all_states",
                      "all_aliases", "effects_settled"):
            with self.subTest(field=field):
                self.assertIs(self.classify(**{field: False}), d.Dedupe.UNKNOWN)
        self.assertIs(self.classify(query=e.Query(self.key)), d.Dedupe.UNKNOWN)
        for fence in (None, replace(self.fence, snapshot=k(12)), replace(self.fence, all_writers=False),
                      replace(self.fence, query=e.Query(self.key)), replace(self.fence, atomic_recheck=False)):
            result = d.dedupe(self.ctx, self.root, self.query, self.proof(S.CENSUS, self.census),
                              self.proof(S.CREATE, fence) if fence else None)
            self.assertIs(result, d.Dedupe.UNKNOWN)

    def test_terminal_delivery_alias_conflict_and_indistinguishable_history(self):
        complete = replace(self.match, lifecycle=e.Lifecycle.TERMINAL, executor=None)
        self.assertIs(self.classify(complete), d.Dedupe.UNKNOWN)
        self.assertIs(self.classify(replace(complete, delivered=True)), d.Dedupe.DELIVERED)
        self.assertIs(self.classify(replace(complete, delivered=False)), d.Dedupe.NATIVE_CHECK)
        cancelled = replace(self.match, status=e.Status.CANCELLED, delivered=False)
        self.assertIs(self.classify(cancelled), d.Dedupe.NATIVE_CHECK)
        self.assertIs(self.classify(replace(cancelled, status=e.Status.CANCELLED_ARCHIVED)),
                      d.Dedupe.NATIVE_CHECK)
        self.assertIs(self.classify(replace(complete, status=e.Status.ARCHIVED, delivered=True)),
                      d.Dedupe.DELIVERED)
        self.assertIs(self.classify(replace(complete, executor=e.Executor.HUMAN, delivered=False)),
                      d.Dedupe.UNKNOWN)
        self.assertIs(self.classify(replace(cancelled, executor=None)), d.Dedupe.UNKNOWN)
        self.assertIs(self.classify(self.match), d.Dedupe.EXISTS)
        self.assertIs(self.classify(self.match, cancelled), d.Dedupe.UNKNOWN)
        self.assertIs(self.classify(replace(self.match, key=replace(
            self.key, revision=k(91)))), d.Dedupe.UNKNOWN)
        self.assertIs(self.classify(cancelled, effects_settled=False), d.Dedupe.UNKNOWN)
        self.assertIs(self.classify(cancelled, all_states=False), d.Dedupe.UNKNOWN)
        self.assertIs(self.classify(self.match, all_states=False), d.Dedupe.UNKNOWN)


class AccountTests(Fixture):
    def setUp(self):
        super().setUp()
        self.first = e.Promise(self.root, k(101), k(102), k(103), (k(104), k(105)),
                               (self.material,), (self.manifest,), (self.operation,), handoffs=(k(109),))
        self.second = e.Promise(k(110), k(111), k(112), k(113), (k(114),))
        self.roster = e.Roster(k(200), k(201), (self.first, self.second))
        self.batch = e.ref("roster", self.roster)
        self.members = self.proof(S.MEMBERSHIP, e.Membership(self.roster, (k(202),)), self.batch)
        self.trace = self.proof(S.INTERVENTION, e.Intervention(self.roster, True, ()), self.batch)
        self.effect = e.Effect(self.operation, e.Outcome.APPLIED, k(115))
        self.item = replace(self.item_for(self.first),
                            receipts=(self.proof(S.RECEIVER, self.delivery()),),
                            reads=(self.proof(S.MANIFEST, self.manifest_read()),),
                            effects=(self.proof(S.PLATFORM, self.effect),))
        self.other = self.item_for(self.second)

    def item_for(self, promise):
        receipt = e.Acceptance(promise, promise.outputs, k(116), True)
        settled = e.Settlement(promise, True, True, promise.handoffs, k(117))
        return d.Item(promise.root, self.proof(S.ACCEPTANCE, receipt, promise.root),
                      self.proof(S.SETTLEMENT, settled, promise.root))

    def report(self, *items, **changed):
        args = dict(roster=self.roster, membership=self.members, items=items,
                    intervention=self.trace)
        args.update(changed)
        return d.account(self.ctx, **args)

    def test_every_gap_has_a_producer_and_recheck_condition(self):
        for gap in d.Gap:
            self.assertTrue(gap.producers)
            self.assertTrue(all(type(s) is S for s in gap.producers))
            self.assertTrue(gap.recheck)

    def test_every_original_member_and_no_unsolicited_gate(self):
        result = self.report(self.item, self.other)
        self.assertEqual((result.total, result.accepted, result.remaining), (2, 2, 0))
        self.assertTrue(result.clear)
        self.assertTrue(result.unattended)
        self.assertEqual(result.new, (k(202),))
        self.assertEqual(result.assisted, ())
        self.assertEqual(result.terminated, ())
        self.assertEqual(result.pending, ())
        self.assertEqual(result.personal, ())
        unrelated = self.proof(S.PLATFORM, replace(self.effect, outcome=e.Outcome.UNKNOWN), k(110))
        self.assertTrue(self.report(self.item, replace(self.other, effects=(unrelated,))).clear)
        without_trace = self.report(self.item, self.other, intervention=None)
        self.assertIsNone(without_trace.unattended)
        self.assertIsNone(without_trace.rows[0].assisted)
        partial = self.proof(S.INTERVENTION, e.Intervention(self.roster, False, ()), self.batch)
        self.assertIsNone(self.report(self.item, self.other, intervention=partial).unattended)
        assisted = self.proof(S.INTERVENTION, e.Intervention(self.roster, True, (self.root,)), self.batch)
        result = self.report(self.item, self.other, intervention=assisted)
        self.assertTrue(result.clear)
        self.assertFalse(result.unattended)
        self.assertEqual(result.assisted, (self.root,))
        self.assertTrue(result.rows[0].assisted)
        self.assertFalse(result.rows[1].assisted)
        partial = self.proof(S.INTERVENTION, e.Intervention(self.roster, False, (self.root,)), self.batch)
        result = self.report(self.item, self.other, intervention=partial)
        self.assertTrue(result.rows[0].assisted)
        self.assertIsNone(result.rows[1].assisted)
        self.assertFalse(result.unattended)

    def test_answer_origin_survives_misfiled_duplicate_and_missing_item(self):
        fact = e.Answer(e.Question(k(151), 1), k(152), k(153), True)
        answer = self.proof(S.ANSWER, fact)
        other = replace(self.other, answers=(answer,))
        misplaced = self.report(self.item, other)
        self.assertTrue(misplaced.clear)
        for i, items in enumerate(((self.item, other), (other,), (self.item, self.item, other),
                                   (self.item, other, other), (self.item, self.other,
                                    d.Item(k(154), answers=(answer, answer))))):
            with self.subTest(index=i):
                result = self.report(*items)
                self.assertEqual(result.assisted, (self.root,))
                self.assertTrue(result.rows[0].assisted)
                self.assertFalse(result.rows[1].assisted)
                self.assertFalse(result.unattended)
        cross_domain = replace(self.ctx, scope=replace(self.ctx.scope, domain=k(150)))
        for invalid in (cross_domain.bind(S.ANSWER, self.root, fact, 9, 11),
                        replace(answer, root=self.second.root), self.proof(S.DELIVERY, fact),
                        self.proof(S.ANSWER, fact, k(154)), self.proof(S.ANSWER, fact, expires=10),
                        self.proof(S.ANSWER, replace(fact, accepted=False))):
            result = self.report(self.item, replace(self.other, answers=(invalid,)))
            self.assertTrue(result.unattended)
            self.assertEqual(result.assisted, ())

    def test_verified_intervention_in_another_slot_cannot_be_erased(self):
        trace = self.proof(S.INTERVENTION, e.Intervention(self.roster, False, (self.root,)), self.batch)
        answer = self.proof(S.ANSWER, e.Answer(e.Question(k(150), 1), k(151), k(152), True))
        cases = (self.report(self.item, replace(self.other, answers=(trace,))),
                 self.report(self.item, self.other, intervention=answer),
                 self.report(self.item, replace(self.other, answers=[answer])))
        for i, result in enumerate(cases):
            with self.subTest(index=i):
                self.assertEqual(result.assisted, (self.root,))
                self.assertFalse(result.unattended)

    def test_conflicting_operation_cannot_establish_a_current_personal_blocker(self):
        problem = e.Need(self.operation, e.Question(k(126), 1), k(127), k(128), k(129),
                         e.ref("operation", self.root, self.operation), True, True, True)
        absent = self.proof(S.PLATFORM, replace(self.effect, outcome=e.Outcome.ABSENT))
        pending = replace(self.item, needs=(self.proof(S.NECESSITY, problem),), effects=(absent,))
        self.assertEqual(self.report(pending, self.other).personal, (self.root,))
        result = self.report(pending, replace(self.other, effects=self.item.effects))
        self.assertFalse(result.clear)
        self.assertEqual(result.personal, ())
        self.assertEqual(result.pending, (self.root,))

    def test_misfiled_conflicting_effect_does_not_confirm_original(self):
        for state in (e.Outcome.ABSENT, e.Outcome.DENIED, e.Outcome.UNKNOWN):
            second = self.proof(S.PLATFORM, replace(self.effect, outcome=state))
            with self.subTest(state=state):
                result = self.report(self.item, replace(self.other, effects=(second,)))
                self.assertFalse(result.clear)
                self.assertEqual(result.accepted, 1)
                self.assertEqual(result.rows[0].gaps, (d.Gap.EFFECT,))
                self.assertFalse(result.unattended)

    def test_intervention_must_cover_all_required_receipts(self):
        for name in ("effects", "receipts", "reads"):
            original = getattr(self.item, name)[0]
            late = self.proof(original.source, original.fact, observed=10)
            changed = replace(self.item, **{name: (late,)})
            with self.subTest(field=name):
                result = self.report(changed, self.other)
                self.assertTrue(result.clear)
                self.assertIsNone(result.unattended)
                trace = self.proof(S.INTERVENTION, self.trace.fact, self.batch, observed=10)
                self.assertTrue(self.report(changed, self.other, intervention=trace).unattended)
        unrelated = self.proof(S.PLATFORM, replace(
            self.effect, operation=replace(self.operation, intent=k(155))), observed=10)
        extra = replace(self.item, effects=(*self.item.effects, unrelated))
        self.assertTrue(self.report(extra, self.other).unattended)

    def test_early_intervention_trace_cannot_cover_later_acceptance(self):
        early = self.proof(S.INTERVENTION, e.Intervention(self.roster, True, ()), self.batch,
                           observed=8, expires=11)
        result = self.report(self.item, self.other, intervention=early)
        self.assertTrue(result.clear)
        self.assertIsNone(result.unattended)

    def test_no_extra_artifact_when_promise_requires_only_the_outcome(self):
        promise = replace(self.second, outputs=())
        roster = replace(self.roster, promises=(promise,))
        batch = e.ref("roster", roster)
        result = d.account(self.ctx, roster, self.proof(S.MEMBERSHIP, e.Membership(roster), batch),
                           (self.item_for(promise),))
        self.assertTrue(result.clear)
        self.assertIsNone(result.unattended)

    def test_missing_or_conflicting_membership_never_zeros_originals(self):
        for wrong in (replace(self.roster, promises=()),
                      replace(self.roster, promises=(self.first, self.first)),
                      replace(self.roster, promises=(self.first,)),
                      replace(self.roster, cutoff=k(250)), replace(self.roster, version=k(251)),
                      replace(self.roster, promises=(replace(self.first, revision=k(252)), self.second))):
            membership = self.proof(S.MEMBERSHIP, e.Membership(wrong), self.batch)
            result = self.report(self.item, self.other, membership=membership)
            self.assertIsNone(result.total)
            self.assertIsNone(result.clear)
        for new in ((self.root,), (k(252), k(252))):
            result = self.report(self.item, self.other, membership=self.proof(
                S.MEMBERSHIP, e.Membership(self.roster, new), self.batch))
            self.assertIsNone(result.total)
        for promises in ((), (self.first, self.first)):
            roster = replace(self.roster, promises=promises)
            member = self.proof(S.MEMBERSHIP, e.Membership(roster), e.ref("roster", roster))
            self.assertIsNone(self.report(roster=roster, membership=member).total)
        self.assertIsNone(self.report(self.item, self.other, membership=None).total)

    def test_missing_receipt_withholds_only_the_affected_root(self):
        for field in ("acceptance", "settlement", "receipts", "reads", "effects"):
            missing = None if field in ("acceptance", "settlement") else ()
            with self.subTest(field=field):
                result = self.report(replace(self.item, **{field: missing}), self.other)
                self.assertEqual((result.total, result.accepted, result.remaining), (2, 1, 1))
                self.assertEqual(result.pending, (self.root,))
                self.assertFalse(result.clear)
        self.assertEqual(self.report(self.other).remaining, 1)
        self.assertEqual(self.report(self.item, self.other, self.item).remaining, 1)
        self.assertFalse(self.report(self.other, replace(self.item, acceptance=self.other.acceptance)).clear)
        second = self.item_for(replace(self.second, commitment=k(250)))
        self.assertFalse(self.report(self.item, second).clear)
        for delta in (dict(accepted=False), dict(outputs=self.first.outputs[:1]),
                      dict(outputs=(*self.first.outputs, k(251))), dict(outputs=(k(104), k(104))),
                      dict(promise=replace(self.first, subject=k(251)))):
            invalid = self.proof(S.ACCEPTANCE, replace(self.item.acceptance.fact, **delta))
            self.assertFalse(self.report(replace(self.item, acceptance=invalid), self.other).clear)

    def test_unresolved_assistance_handoff_and_formal_termination_stay_visible(self):
        for delta in (dict(assistance_clear=False), dict(operations_clear=False), dict(handoffs=())):
            proof = self.proof(S.SETTLEMENT, replace(self.item.settlement.fact, **delta))
            self.assertFalse(self.report(replace(self.item, settlement=proof), self.other).clear)
        proof = self.proof(S.SETTLEMENT, replace(self.item.settlement.fact, terminated=True))
        result = self.report(replace(self.item, settlement=proof), self.other)
        self.assertEqual(result.terminated, (self.root,))
        self.assertEqual(result.remaining, 1)
        self.assertFalse(result.clear)

    def test_dedupe_question_revision_and_intervention_after_delivery(self):
        second = replace(self.operation, platform=k(125))
        promise = replace(self.first, operations=(self.operation, second))
        roster = replace(self.roster, promises=(promise,))
        batch = e.ref("roster", roster)
        member = self.proof(S.MEMBERSHIP, e.Membership(roster), batch)
        question = e.Question(k(126), 1)
        needs = tuple(self.proof(S.NECESSITY, e.Need(
            op, question, k(127), k(128), k(129), e.ref("operation", self.root, op),
            True, True, True)) for op in promise.operations)
        effects = tuple(self.proof(S.PLATFORM, e.Effect(op, e.Outcome.ABSENT, k(130)))
                        for op in promise.operations)
        item = replace(self.item_for(promise), needs=needs, effects=effects,
                       reads=self.item.reads, receipts=self.item.receipts)
        result = d.account(self.ctx, roster, member, (item,))
        self.assertEqual(result.personal, (self.root,))
        self.assertEqual(result.rows[0].questions, (question,))
        conflict = self.proof(S.NECESSITY, replace(needs[1].fact, person=k(133)))
        conflicting = replace(item, needs=(needs[0], conflict))
        self.assertEqual(d.account(self.ctx, roster, member, (conflicting,)).personal, ())
        answer = self.proof(S.ANSWER, e.Answer(question, k(127), k(131), True))
        answered = replace(item, answers=(answer,))
        result = d.account(self.ctx, roster, member, (answered,))
        self.assertEqual(result.personal, ())
        self.assertFalse(result.clear)
        # Even after a successful operation a real answer precludes unattended completion.
        applied = tuple(self.proof(S.PLATFORM, e.Effect(op, e.Outcome.APPLIED, k(132)))
                        for op in promise.operations)
        trace = self.proof(S.INTERVENTION, e.Intervention(roster, True, ()), batch)
        result = d.account(self.ctx, roster, member, (replace(answered, effects=applied),), trace)
        self.assertTrue(result.clear)
        self.assertFalse(result.unattended)

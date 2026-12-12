"""Synthetic, in-memory host. These tests confer no authority."""
from dataclasses import replace
from unittest import TestCase

from continuity import evidence as e


def key(n):
    return e.ref("test-coordinate", n)


def host(now=10):
    return e.Context(e.Scope(key(1), key(2), key(3), 4), now,
                     {s: e.ref("issuer", s) for s in e.Source})


class EvidenceTests(TestCase):
    def test_stable_typed_keys(self):
        self.assertEqual(key(3), e.ref("test-coordinate", 3))
        self.assertEqual(len({key(3), key("3"), key(True), key(1), key("01"),
                              e.ref("other", 3), e.ref("same", "a:b", "c"),
                              e.ref("same", "a", "b:c"), key((3,)), key("active"),
                              key(e.Status.ACTIVE), key(e.Lifecycle.ACTIVE)}), 12)
        with self.assertRaises(ValueError):
            e.ref("empty")
        with self.assertRaises(ValueError):
            key(b"material")

    def test_closed_coordinates_no_input_echo(self):
        for invalid in ("arbitrary body", "/usr/local/tmp", "abc", "F" * 64,
                        "0" * 64, b"raw", None, 11, True):
            with self.subTest(invalid_type=type(invalid).__name__):
                with self.assertRaisesRegex(ValueError, "^invalid continuity coordinate$"):
                    e.CaseKey(key(1), key(2), invalid)
        for invalid in (True, -1, 2**63, 4.0, "1"):
            with self.assertRaises(ValueError):
                e.Scope(key(1), key(2), key(3), invalid)
        with self.assertRaises(ValueError):
            e.Receipt(key(1), "REQUEST_WORKFLOW_ASSISTANCE", key(2), True,
                      e.CaseKey(key(1), key(2), key(3)), key(4))
        with self.assertRaises(ValueError):
            e.Roster(key(1), key(2), [])
        with self.assertRaises(ValueError):
            e.Roster(key(1), key(2), (e.CaseKey(key(1), key(2), key(3)),))
        with self.assertRaises(ValueError):
            e.SourceTarget(key(1), "a" * 7, key(3), key(4))
        for width in (40, 64):
            self.assertEqual(len(e.SourceTarget(key(1), "a" * width, key(3), key(4)).commit), width)

    def test_host_extensions_cannot_carry_an_arbitrary_message(self):
        @e.record
        class Body(e.Fact):
            contents: str

        with self.assertRaisesRegex(ValueError, "^invalid continuity binding$"):
            host().bind(e.Source.RECEIVER, key(1), Body("untrusted"), 9, 11)

    def test_time_is_half_open(self):
        ctx = host()
        fact = e.Question(key(1), 1)
        for observed, expires, valid in ((9, 10, False), (10, 11, True), (11, 12, False),
                                         (12, 3, False), (0, 11, True)):
            proof = ctx.bind(e.Source.NECESSITY, key(3), fact, observed, expires)
            self.assertEqual(ctx.read(proof, e.Source.NECESSITY, key(3), e.Question),
                             fact if valid else None)

    def test_immutable_source_mapping(self):
        original = {e.Source.WORKFLOW: key(1)}
        ctx = e.Context(host().scope, 4, original)
        original[e.Source.WORKFLOW] = key(2)
        self.assertEqual(ctx.issuers[e.Source.WORKFLOW], key(1))
        with self.assertRaises(TypeError):
            ctx.issuers[e.Source.WORKFLOW] = key(4)
        with self.assertRaises(ValueError):
            ctx.bind(e.Source.PROVIDER, key(3), e.Question(key(1), 1), 3, 5)
        with self.assertRaises(ValueError):
            e.Context(host().scope, 10, {"workflow": key(1)})

    def test_other_host_or_substituted_coordinates_are_not_evidence(self):
        ctx, root, source = host(), key(99), e.Source.WORKFLOW
        fact = e.CaseKey(key(1), key(2), key(3))
        proof = ctx.bind(source, root, fact, 9, 11)
        for altered in (
            None, fact, "model assertion", host().bind(source, root, fact, 9, 11),
            replace(proof, root=key(9)), replace(proof, issuer=key(9)),
            replace(proof, scope=replace(ctx.scope, domain=key(9))),
            replace(proof, scope=replace(ctx.scope, principal=key(9))),
            replace(proof, scope=replace(ctx.scope, installation=key(9))),
            replace(proof, scope=replace(ctx.scope, epoch=5)),
            replace(proof, source=e.Source.ACCEPTANCE), replace(proof, digest=key(9)),
            replace(proof, fact=replace(fact, case=key(9))),
            replace(proof, observed=8), replace(proof, expires=12),
        ):
            self.assertIsNone(ctx.read(altered, source, root, e.CaseKey))
        self.assertIsNone(ctx.read(proof, source, root, e.Question))
        self.assertIsNone(ctx.read(proof, e.Source.ACCEPTANCE, root, e.CaseKey))
        self.assertIsNone(ctx.read(proof, source, key(9), e.CaseKey))
        self.assertEqual(ctx.read(proof, source, root, e.CaseKey), fact)

    def test_self_rehash_does_not_rebind(self):
        ctx, root, source = host(), key(99), e.Source.WORKFLOW
        fact = e.CaseKey(key(1), key(2), key(3))
        proof = ctx.bind(source, root, fact, 9, 11)
        changed = replace(fact, visit=key(5))
        digest = e.ref("observation", source, proof.issuer, proof.scope, root, changed, 9, 11)
        self.assertIsNone(ctx.read(replace(proof, fact=changed, digest=digest),
                                   source, root, e.CaseKey))

"""Test-only platform boundary. SQLite stands in for an idempotent provider.
No credential, message, network call or externally visible effect.
"""

from contextlib import closing
import sqlite3

from bindings import bind, d, e, ref, S


class Effects:
    def __init__(self, folder, ctx, roster, *, fixture_grants):
        self.path = folder / "lab-provider.sqlite3"
        self.ctx = ctx
        with closing(sqlite3.connect(self.path)) as db, db:
            db.executescript("""
              CREATE TABLE grants (op TEXT PRIMARY KEY, subject TEXT, epoch INTEGER,
                                   issued INTEGER, expires INTEGER);
              CREATE TABLE applied (op TEXT PRIMARY KEY REFERENCES grants(op),receipt TEXT);
              """)
            if fixture_grants:
                for promise in roster.promises:
                    for k in promise.operations:
                        db.execute(
                            "INSERT INTO grants VALUES(?,?,?,?,?)",
                            (
                                ref("operation", promise.root, k),
                                ctx.scope.principal,
                                ctx.scope.epoch,
                                ctx.now - 1,
                                ctx.now + 50,
                            ),
                        )

    def read(self, p):
        (key,) = p.operations
        handle = ref("operation", p.root, key)
        with closing(sqlite3.connect(self.path.as_uri() + "?mode=ro", uri=True)) as db:
            db.execute("BEGIN")
            grant = db.execute(
                "SELECT subject, epoch, issued, expires FROM grants WHERE op=?", (handle,)
            ).fetchone()
            result = db.execute("SELECT receipt FROM applied WHERE op=?", (handle,)).fetchone()
        ctx = self.ctx
        # No access to this provider's results without a matching test principal.
        if grant is None or grant[0] != ctx.scope.principal:
            return d.operation(ctx, p.root, key, None), None
        actor, epoch, issued, expires = grant
        right = bind(
            ctx,
            S.AUTHORITY,
            p.root,
            e.Grant(
                key,
                ref("approver", "test-only"),
                ref("basis", handle),
                actor,
                handle,
                issued,
                issued,
                expires,
                epoch,
                e.Authority.GRANTED,
            ),
        )
        proof = e.Effect(
            key,
            e.Outcome.APPLIED if result else e.Outcome.ABSENT,
            result[0] if result else ref("authoritative-absence", handle, epoch),
        )
        effect = bind(ctx, S.PLATFORM, p.root, proof)
        guard = bind(ctx, S.PROVIDER, p.root, e.Guard(key, epoch, True, True, True, True))
        return d.operation(ctx, p.root, key, effect, right, guard), effect

    def apply_once(self, p):
        decision, _ = self.read(p)
        if not decision.native_check:
            return False
        op = ref("operation", p.root, p.operations[0])
        with closing(sqlite3.connect(self.path)) as db, db:
            db.execute("PRAGMA foreign_keys=ON")
            db.execute("BEGIN IMMEDIATE")
            row = db.execute(
                """INSERT INTO applied
               SELECT op,? FROM grants WHERE op=? AND subject=? AND epoch=? AND issued<=? AND expires>?
               ON CONFLICT(op) DO NOTHING""",
                (
                    ref("lab-commit", op),
                    op,
                    self.ctx.scope.principal,
                    self.ctx.scope.epoch,
                    self.ctx.now,
                    self.ctx.now,
                ),
            )
            return row.rowcount == 1

    def observe(self):
        with closing(sqlite3.connect(self.path.as_uri() + "?mode=ro", uri=True)) as db:
            db.execute("BEGIN")
            return [
                list(r)
                for r in db.execute("""
               SELECT g.op,g.subject,g.epoch,g.issued,g.expires,a.receipt
                 FROM grants g LEFT JOIN applied a USING(op) ORDER BY g.op
            """)
            ]

    def count(self):
        with closing(sqlite3.connect(self.path.as_uri() + "?mode=ro", uri=True)) as db:
            return db.execute("SELECT COUNT(*) FROM applied").fetchone()[0]

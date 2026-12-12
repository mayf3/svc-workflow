"""Single-host transactions with an independent, host-retained monotone witness.

The host isolates its authority directory from candidate backups and must not
rewind or recreate it. Every prepared hash is a durable decision. An interrupted
install has exactly two legal images (old + prepared successor, or successor).
The engine never opens an unverified on-disk database via a path. SQLite runs
in memory and only the authenticated serialized image crosses the file boundary.
"""

from __future__ import annotations

import fcntl
import json
import os
import sqlite3
from contextlib import closing, contextmanager
from pathlib import Path
from typing import Callable, Iterator

from .bundle import Private, digest, encode, require, sha

JOURNAL = "journal.sqlite"
NEXT = "journal.next"
SEAL = "highwater"
FORMAT = 1


def _marker(directory: Private, name: str) -> dict:
    raw = directory.read(name)
    value = json.loads(raw)
    require(raw == encode(value) and set(value) == {"record", "proof"}
            and value["proof"] == digest("witness-v1", value["record"]))
    return value["record"]


def _put(directory: Private, name: str, record: dict) -> None:
    directory.replace(name, encode({"record": record, "proof": digest("witness-v1", record)}))


@contextmanager
def locked(workspace: Path, authority: Path, binding: str, checkpoint: Callable[[str], None],
           *, wait: bool) -> Iterator[Journal]:
    require(workspace != authority and workspace not in authority.parents
            and authority not in workspace.parents)
    with Private(authority) as witness, Private(workspace) as data:
        require(witness.identity != data.identity)
        for directory in sorted((witness, data), key=lambda item: item.identity):
            fcntl.flock(directory.fd, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
            directory.verify()
        pin = digest("journal-v1", binding, witness.identity, data.identity)
        with closing(sqlite3.connect(":memory:")) as db:
            db.execute("PRAGMA temp_store=MEMORY")
            db.execute("PRAGMA trusted_schema=OFF")
            yield Journal(witness, data, pin, db, checkpoint)


class Journal:
    def __init__(self, witness: Private, data: Private, pin: str,
                 db: sqlite3.Connection, checkpoint: Callable[[str], None]):
        self.witness, self.data = witness, data
        self.pin, self.db, self.checkpoint = pin, db, checkpoint
        self.head: dict = {}
        self.ledger: str | None = None
        self.state: dict = {}
        self.now = self.epoch = 0

    @property
    def revision(self) -> int:
        return self.head.get("revision", 0)

    def _install(self, record: dict) -> None:
        """The decision predates this point, even on the recovery path."""
        phase = record["phase"]
        if self.data.info(JOURNAL) is None:
            require(record["previous"] is None)
            actual = None
        else:
            actual = sha(self.data.read(JOURNAL))
        if actual == record["previous"]:
            require(sha(self.data.read(NEXT)) == record["image"])
            self.data.rename(NEXT, JOURNAL)
            self.checkpoint(phase + ":commit")
        else:
            require(actual == record["image"] and self.data.info(NEXT) is None)
        require(sha(self.data.read(JOURNAL)) == record["image"])
        if not self.head:
            _put(self.witness, "observed", {"ledger": record["ledger"], "now": self.now,
                                            "epoch": self.epoch})
            self.checkpoint(phase + ":clock")
        _put(self.witness, SEAL, record)
        self.head = record
        self.ledger = record["ledger"]
        self.checkpoint(phase + ":seal")

    def open(self, recover: Callable[[], None]) -> bool:
        """False means entirely new. Only the installer's first grant may create."""
        names = set(os.listdir(self.witness.fd)) - {".writing"}
        if not names:
            require(self.data.info(JOURNAL) is None)
            return False
        if SEAL in names:
            self.head = _marker(self.witness, SEAL)
            require(self.head["binding"] == self.pin and self.head["format"] == FORMAT)
            require(self.head == _marker(self.witness, f"commit-{self.revision}"))
            self.now, self.epoch = self.head["now"], self.head["epoch"]
            require("observed" in names)
        # Detect missing history, multiple open boundaries and foreign entries
        # before even attempting to complete the unique successor.
        pending = f"commit-{self.revision + 1}"
        end = self.revision + (pending in names)
        entries = names - {SEAL, "observed"}
        require(0 < end == len(entries)
                and entries == {f"commit-{i}" for i in range(1, end + 1)})
        record = _marker(self.witness, pending) if pending in names else None
        if "observed" in names:
            seen = _marker(self.witness, "observed")
            require(seen["ledger"] == (self.head or record)["ledger"])
            self.now = max(self.now, seen["now"])
            self.epoch = max(self.epoch, seen["epoch"])
        if record is not None:
            require(record["format"] == FORMAT and record["binding"] == self.pin
                    and record["revision"] == self.revision + 1
                    and record["previous"] == self.head.get("image")
                    and (not self.head or record["ledger"] == self.head["ledger"]))
            self.now = max(self.now, record["now"])
            self.epoch = max(self.epoch, record["epoch"])
            self.ledger = record["ledger"]
            recover()
            self._install(record)
        self.ledger = self.head["ledger"]
        self.reload()
        return True

    def reload(self) -> None:
        """Discard a draft under the same lock, strictly before a commit decision."""
        self.verify()
        image = self.data.read(JOURNAL)
        require(sha(image) == self.head["image"])
        self.db.deserialize(image)
        require(self.db.execute("PRAGMA user_version").fetchone() == (FORMAT,))
        require(self.db.execute("PRAGMA quick_check").fetchall() == [("ok",)])
        self.state = json.loads(self.db.execute("SELECT state FROM current WHERE id=1").fetchone()[0])
        require(self.state["ledger"] == self.head["ledger"]
                and self.state["generation"] == self.head["generation"]
                and self.db.execute("SELECT max(revision) FROM audit").fetchone() == (self.revision,))

    def observe(self, now: int, epoch: int) -> None:
        require(now >= self.now and epoch >= self.epoch)
        if self.ledger and (now, epoch) != (self.now, self.epoch):
            _put(self.witness, "observed", {"ledger": self.ledger,
                                          "now": now, "epoch": epoch})
        self.now, self.epoch = now, epoch

    def verify(self) -> None:
        self.witness.verify()
        self.data.verify()
        if self.head:
            require(_marker(self.witness, SEAL) == self.head)
            require(sha(self.data.read(JOURNAL)) == self.head["image"])
        else:
            require(self.witness.info(SEAL) is None and self.data.info(JOURNAL) is None)
        require(self.witness.info(f"commit-{self.revision + 1}") is None)

    def commit(self, phase: str, event: dict, authorize: Callable[[], None]) -> None:
        """Frontier, intent, budget, pointer and local audit share one image."""
        revision = self.revision + 1
        with self.db:
            if not self.head:
                self.db.execute(f"PRAGMA user_version={FORMAT}")
                self.db.execute("CREATE TABLE current(id INTEGER PRIMARY KEY CHECK(id=1), state TEXT)")
                self.db.execute("CREATE TABLE audit(revision INTEGER PRIMARY KEY, phase TEXT, event TEXT)")
            self.db.execute("INSERT OR REPLACE INTO current VALUES(1,?)",
                            (encode(self.state).decode(),))
            self.db.execute("INSERT INTO audit VALUES(?,?,?)",
                            (revision, phase, encode(event).decode()))
        image = self.db.serialize()
        self.data.replace(NEXT, image)
        self.checkpoint(phase + ":before")
        self.verify()
        require(sha(self.data.read(NEXT)) == sha(image))
        try:
            authorize()
        except Exception:
            # No prepared decision exists. Discard only this exact uncommitted
            # draft, never a sealed image or a successor under recovery.
            self.verify()
            require(sha(self.data.read(NEXT)) == sha(image))
            os.unlink(NEXT, dir_fd=self.data.fd)
            os.fsync(self.data.fd)
            raise
        record = {"format": FORMAT, "ledger": self.state["ledger"], "binding": self.pin,
                  "revision": revision, "previous": self.head.get("image"), "image": sha(image),
                  "phase": phase, "now": self.now, "epoch": self.epoch,
                  "generation": self.state["generation"]}
        require(record["generation"] >= self.head.get("generation", 0))
        _put(self.witness, f"commit-{revision}", record)
        self.checkpoint(phase + ":prepare")
        self._install(record)

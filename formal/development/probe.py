"""Standalone, disposable consumer. Only accepts a content address from its supervisor."""
from pathlib import Path
import os
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from challenge import consume, stock  # noqa: E402
from ledger import need, read, release_file, seal, store  # noqa: E402


def legacy(folder, digest):
    """Can the previous reader still display its own flat waiting-list record?"""
    image = release_file(folder, digest)
    need(image == {**stock.broken(), "source": ""}, "incompatible old format")
    sample = [dict(id="legacy", node="waiting", owner="reviewer", rev=1,
                   classification="PERSONAL_DECISION", custodyState="WAITING")]
    target = [dict(case="legacy", visit="waiting", owner="reviewer", revision=1)]
    mode, _ = stock.optimizer(image, [(sample, target)])
    need(mode and stock.workflow(image, sample, mode)[0] == target, "legacy consumer failed")
    return dict(compatible=digest, old=seal(target), members={k: seal(v) for k, v in image.items()})


def main():
    mode, address, version = sys.argv[1:]
    out = Path.cwd()
    folder = out.parent / "releases"
    data = read(out.parent / "challenge")
    if mode == "previous":
        result = legacy(folder, address)
    elif mode == "interrupt":
        # Abort mid-read of a private trial generation, before publication.
        subset = {name: seal(release_file(folder, address)[name])
                  for name in (*stock.LAYERS[:3], "source")}
        store(out / "incomplete", dict(members=subset, version=int(version), address=address))
        os._exit(76)
    else:
        need(mode in ("stage", "trial", "serve"), "unrecognized probe")
        result, evidence = consume(folder, address, data["layout"], data["rows"], data["seed"])
        result = dict(evidence=evidence, output=result if mode == "serve" else None)
    store(out / "ack", dict(mode=mode, version=int(version), address=address, result=result))


if __name__ == "__main__":
    main()

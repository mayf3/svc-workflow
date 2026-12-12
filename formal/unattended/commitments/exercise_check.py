"""Rebuild the pinned predecessor and run the existing cross-version supervisor."""
import hashlib
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
from svc_probe import REV
import build_local as b
import differential
import isolate


def main():
    b.setup()
    with tempfile.TemporaryDirectory(dir=b.WORK, prefix="prev-") as tmp:
        old = Path(tmp)
        b.archive(b.BASE, old)
        for path in b.PAIRED:
            dest = old / path
            dest.parent.mkdir(exist_ok=True)
            dest.write_bytes(b.git("show", REV + ":" + path))
        b.apply_adapters(old)
        previous = b.build(old, "base", [b.ADH])[b.ADH]
    with tempfile.TemporaryDirectory(dir=b.WORK, prefix="current-") as tmp:
        current = Path(tmp)
        b.archive(REV, current)
        image = b.WORK / "bin" / ("commitments_" + b.ADH)
        checksum = hashlib.sha256(image.read_bytes()).hexdigest()
        record, _ = isolate.run(image, exercise=True, source=current)
        controls = differential.ablation()
        rejected = differential.compare_exercise(record, controls, checksum, previous)
        images = {"from":b.BASE, "to":REV, "old":previous, "current":checksum}
        print(json.dumps({"svc": REV, "images":images, "mission":record, "controls":controls, "rejected":rejected},
                         ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()

"""Build two real service images offline. Read a pinned development controller from Git."""
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "unattended"))
import build_local as build  # noqa: E402

SERVICE = "cc8d6366745070a9398649b0596835223076c37f"
CONTROL = "a823eca5ac55bf51752a94a760f284d4a83b5f77"
MODEL = "59350650cf93203c9ffb9182edbd79becfd7648c47ea45664351d7fd56bd6cba"
INPUT = ROOT / "target/ad-input"
IMAGES = ROOT / "target/bin"


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def inventory(base):
    result = {}
    for path in sorted(base.rglob("*")):
        if path.is_symlink() or not (path.is_file() or path.is_dir()):
            raise ValueError("nonregular dependency")
        if path.is_file():
            if path.stat().st_nlink != 1:
                raise ValueError("shared file")
            result[path.relative_to(base).as_posix()] = digest(path)
    return result


def controller(repo):
    if not repo.is_absolute():
        raise ValueError("provide an absolute path to a local controller repository")

    def git(*args):
        return subprocess.check_output(["git", "-C", repo, *args], timeout=30)

    # No checkout, lazy fetch, imported convenience script or mutable working file.
    items = git("ls-tree", "-rz", CONTROL).split(b"\0")
    for item in filter(None, items):
        info, name = item.decode().split("\t", 1)
        if not (name.endswith(".py") or name.startswith("docs/specs/")):
            continue
        if (info.split()[0] not in ("100644", "100755") or not re.fullmatch(r"[\w./-]+", name)
                or ".." in name or name.startswith("/")):
            raise ValueError("unexpected controller entry")
        content = git("cat-file", "blob", info.split()[-1])
        if hashlib.sha1(b"blob %d\0" % len(content) + content).hexdigest() != info.split()[-1]:
            raise ValueError("changed pinned object")
        dest = INPUT / "controller" / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        with dest.open("xb") as f:
            f.write(content)
        if info.startswith("100755"):
            dest.chmod(0o700)


def prepare(repo):
    build.setup()
    if any(p.is_symlink() for p in (ROOT / "target", IMAGES, INPUT)):
        raise ValueError("unsafe target")
    INPUT.mkdir(mode=0o700)
    controller(repo)
    builds = {}
    for label, rev in [("ad43", build.BASE), ("ad44", SERVICE)]:
        src = INPUT / label
        build.archive(rev, src)
        if label == "ad43":
            for name in build.PAIRED:
                (src / name).parent.mkdir(parents=True, exist_ok=True)
                if build.git("show", SERVICE + ":" + name) != (ROOT / name).read_bytes():
                    raise ValueError("bridge source drift")
                shutil.copyfile(ROOT / name, src / name)
            build.apply_adapters(src)
        print("building", label, rev, flush=True)
        if (IMAGES / f"{label}_{build.ADH}").exists():
            raise FileExistsError(label)
        builds[label] = build.build(src, label, [build.ADH])[build.ADH]
    manifest = dict(controller=CONTROL, previous=build.BASE, current=SERVICE,
                    images=builds, sources=inventory(INPUT))
    with (INPUT / "manifest.json").open("x") as f:
        json.dump(manifest, f, sort_keys=True, separators=(",", ":"))
    print(builds, "inventory", digest(INPUT / "manifest.json"))


if __name__ == "__main__":
    prepare(Path(sys.argv[1]))

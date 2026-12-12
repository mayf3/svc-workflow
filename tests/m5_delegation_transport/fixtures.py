"""Check the frozen M5 export and optionally mint one disposable, test-only PKI."""

import argparse
import hashlib
import os
from pathlib import Path
import secrets
import shutil
import stat
import subprocess
import tempfile

TESTS = Path(__file__).resolve().parents[1]
EXPORT_SHA256 = "686c2f2b29127d5208e02bb0c28ff9d878d894ee1348cbed73c06282019311da"


def verify(export):
    data = export.read_bytes()
    if hashlib.sha256(data).hexdigest() != EXPORT_SHA256:
        raise ValueError("unexpected M5 oracle export; do not regenerate expected values")
    for group, name, cases, fields in (
        (b"core.", "m5_delegation/core-vectors.tsv", 16, 1),
        (b"gate.", "m5_assistance/gate.tsv", 14, 18),
    ):
        rows = [ln for ln in data.splitlines(keepends=True) if ln.startswith(group)]
        if b"".join(rows) != (TESTS / name).read_bytes():
            raise ValueError(f"{name}: byte mismatch against pinned oracle")
        seen = {}
        for row in rows:
            case, key, _ = row.rstrip(b"\n").split(b"\t")
            keys = seen.setdefault(case, set())
            if key in keys:
                raise ValueError(f"{name}: duplicate coordinate")
            keys.add(key)
        if len(seen) != cases or any(len(keys) != fields for keys in seen.values()):
            raise ValueError(f"{name}: incomplete oracle matrix")
        print(f"{name}: {cases} cases, {len(rows)} fields")


def certificates(output):
    parent = output.parent.stat()
    if (not output.is_absolute() or parent.st_uid != os.getuid()
            or stat.S_IMODE(parent.st_mode) != 0o700):
        raise ValueError("use a new child of a private, owned 0700 temporary directory")
    openssl = shutil.which("openssl")
    if not openssl:
        raise RuntimeError("OpenSSL 3 is required")
    output.mkdir(mode=0o700)  # Never reuse an existing CA or key.
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        def run(*args):
            subprocess.run(
                [openssl, *args], check=True, stdin=subprocess.DEVNULL,
                cwd=tmp, env={"OPENSSL_CONF": os.devnull}, timeout=15,
            )

        req = ("req", "-new", "-newkey", "ec", "-pkeyopt",
               "ec_paramgen_curve:prime256v1", "-noenc", "-sha256")
        ca = output / "ca.pem"
        run(*req, "-x509", "-days", "1", "-subj", "/CN=M5 disposable CA",
            "-addext", "basicConstraints=critical,CA:TRUE,pathlen:0",
            "-addext", "keyUsage=critical,keyCertSign,cRLSign",
            "-addext", "subjectKeyIdentifier=hash", "-keyout", "issuer.key", "-out", ca)
        for name in ("server", "client", "other"):
            server = name == "server"
            purpose = "server" if server else "client"
            cert = output / f"{name}.pem"
            cn = "localhost" if server else f"m503b-temporary-test-{name}"
            run(*req, "-subj", f"/CN={cn}", "-keyout", output / f"{name}.key",
                "-out", "leaf.csr")
            extensions = (
                "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\n"
                f"extendedKeyUsage={purpose}Auth\n"
                "subjectKeyIdentifier=hash\nauthorityKeyIdentifier=keyid\n"
            )
            if server:
                extensions += "subjectAltName=IP:127.0.0.1,DNS:localhost\n"
            (Path(tmp) / "extensions").write_text(extensions, encoding="ascii")
            run("x509", "-req", "-in", "leaf.csr", "-CA", ca, "-CAkey", "issuer.key",
                "-set_serial", str(secrets.randbits(126) + 1), "-sha256", "-days", "1",
                "-extfile", "extensions", "-out", cert)
            run("verify", "-no-CApath", "-no-CAstore", "-CAfile", ca,
                "-purpose", f"ssl{purpose}", cert)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("export", type=Path, help="full unmodified vectors.tsv")
    parser.add_argument("--tls-dir", type=Path, help="new disposable TLS directory")
    args = parser.parse_args()
    os.umask(0o077)
    verify(args.export)
    if args.tls_dir:
        certificates(args.tls_dir)

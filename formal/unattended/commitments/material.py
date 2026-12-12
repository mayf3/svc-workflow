"""Offline byte checks. No path lookup, calls or publication from an envelope."""
import base64
import binascii
import hashlib


def sha(data):
    return hashlib.sha256(data).hexdigest()


def body(packet):
    if not isinstance(packet, dict):
        return None
    mode = packet.get("mode")
    try:
        if mode == "text" and "bodyBase64" not in packet and type(packet.get("body")) is str:
            return packet["body"].encode("utf-8") or None
        if mode == "base64" and "body" not in packet and type(packet.get("bodyBase64")) is str:
            data = base64.b64decode(packet["bodyBase64"], validate=True)
            if base64.b64encode(data).decode("ascii") == packet["bodyBase64"]:
                return data or None
    except (UnicodeError, binascii.Error, ValueError):
        return None
    return None


def inspect(item, expected_ref, expected_hash):
    packet = item.get("artifactTransport") or {}
    data = body(packet)
    return dict(decoded=data is not None,
                boundPath=packet.get("sourcePath") == item.get("outlineRef") == expected_ref,
                boundHash=packet.get("sha256") == item.get("outlineSha256") == expected_hash,
                verifiedBytes=data is not None and sha(data) == expected_hash)


def exercise(data, ref, expected_hash):
    if not data or sha(data) != expected_hash:
        raise ValueError("fixture changed")
    base = dict(outlineRef=ref, outlineSha256=expected_hash)
    prefix = dict(sourcePath=ref, sha256=expected_hash)
    text = dict(prefix, mode="text", body=data.decode("utf-8"))
    encoded = dict(prefix, mode="base64", bodyBase64=base64.b64encode(data).decode("ascii"))
    variants = {
        "oldPath": base,
        "noBody": dict(base, artifactTransport=dict(prefix, mode="text")),
        "text": dict(base, artifactTransport=text),
        "base64": dict(base, artifactTransport=encoded),
        "mutated": dict(base, artifactTransport=dict(text, body=text["body"]+"!")),
        "changedRef": dict(base, artifactTransport=dict(text, sourcePath="different.md")),
        "wrongMode": dict(base, artifactTransport=dict(text, mode="base64")),
        "mixed": dict(base, artifactTransport=dict(text, bodyBase64=encoded["bodyBase64"])),
        "empty": dict(base, artifactTransport=dict(text, body="")),
        "invalid": dict(base, artifactTransport=dict(encoded, bodyBase64="??")),
        "rehashed": dict(base, outlineSha256=sha(data+b"!"),
                         artifactTransport=dict(text, body=text["body"]+"!", sha256=sha(data+b"!"))),
    }
    results = {k: inspect(v, ref, expected_hash) for k,v in variants.items()}
    if [k for k,v in results.items() if all(v.values())] != ["text", "base64"]:
        raise RuntimeError("transport controls failed")
    for packet in (text, encoded):
        if data != body(packet):
            raise RuntimeError("byte inequality")
    return {"bytes":len(data), "sha256":sha(data), "variants":results,
            "grantChecked":False, "delivered":False, "recipientReceipt":False}

-- Migration 0049: transition receipt + separation-of-duties hard gate.
-- Host runners attest the exact content SHA for a bounded freshness window.
CREATE TABLE host_runner_receipts (
    receipt_id UUID NOT NULL PRIMARY KEY,
    runner_principal_id UUID NOT NULL REFERENCES principals(principal_id),
    commit_sha TEXT NOT NULL CHECK (commit_sha ~ '^[0-9a-f]{7,64}$'),
    content_sha256 TEXT NOT NULL CHECK (content_sha256 ~ '^[0-9a-f]{64}$'),
    issued_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (expires_at > issued_at)
);
CREATE INDEX idx_host_runner_receipts_fresh
    ON host_runner_receipts (receipt_id, expires_at);

COMMENT ON TABLE host_runner_receipts IS
    'Immutable host-runner attestations consumed by transition hard gates';

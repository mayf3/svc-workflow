-- CTR-HWG-001. One immutable statement of authority per management receipt.
-- Neither these rows nor their sequence participate in ordinary membership.
CREATE TABLE workflow_human_work_item_grants (
    grant_epoch bigint GENERATED ALWAYS AS IDENTITY (MAXVALUE 9007199254740991) PRIMARY KEY,
    command_id uuid UNIQUE NOT NULL REFERENCES workflow_command_receipts(command_id),
    domain_id uuid NOT NULL REFERENCES domains(domain_id),
    principal_id uuid NOT NULL REFERENCES principals(principal_id),
    client_id text NOT NULL CHECK (client_id ~ '^[A-Za-z0-9._-]{1,96}$'),
    previous_epoch bigint NOT NULL CHECK (previous_epoch >= 0 AND previous_epoch < grant_epoch),
    eligibility_epoch bigint NOT NULL CHECK (eligibility_epoch > 0),
    permission text NOT NULL CHECK (permission IN ('read', 'submit', 'revoke')),
    expires_at bigint,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK ((permission='revoke' AND expires_at IS NULL AND previous_epoch > 0)
        OR (permission<>'revoke' AND expires_at IS NOT NULL
            AND expires_at BETWEEN 1 AND 9007199254740991)),
    UNIQUE (domain_id, principal_id, client_id, previous_epoch)
);
-- The retired issuer used the domain eligibility epoch as the grant epoch.
-- 0037 preserves the high-water mark even across domain deletion. Under the
-- publication barrier, fence off the entire old namespace before first use.
DO $$
DECLARE old_max bigint;
BEGIN
    PERFORM workflow_m5_writer(NULL::uuid);
    IF EXISTS (SELECT FROM domain_role_bindings
               WHERE starts_with(role_key, 'workflow.work_item.read:')
                  OR starts_with(role_key, 'workflow.work_item.submit:')) THEN
        RAISE EXCEPTION 'retired work item roles remain';
    END IF;
    SELECT COALESCE(max(eligibility_epoch), 1) INTO old_max FROM workflow_m5_epochs;
    IF old_max >= 9007199254740991 THEN
        RAISE EXCEPTION 'work item authority epoch exhausted';
    END IF;
    PERFORM setval(pg_get_serial_sequence('workflow_human_work_item_grants','grant_epoch'),
                   old_max, true);
END
$$;

CREATE INDEX workflow_human_work_item_grants_current
    ON workflow_human_work_item_grants(domain_id, principal_id, client_id, grant_epoch DESC);

CREATE FUNCTION workflow_human_work_item_grant_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'work item authority is append-only';
END
$$;
CREATE TRIGGER work_item_grant_immutable
    BEFORE UPDATE OR DELETE OR TRUNCATE ON workflow_human_work_item_grants
    FOR EACH STATEMENT EXECUTE FUNCTION workflow_human_work_item_grant_guard();

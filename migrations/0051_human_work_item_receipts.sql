-- CTR-HWI-004/005. Only a link to the native command, never a second queue.
-- Failed commands keep their own receipt, but do not consume an activation.
CREATE TABLE workflow_human_work_item_commands (
    command_id uuid PRIMARY KEY REFERENCES workflow_command_receipts(command_id),
    activation_id uuid NOT NULL REFERENCES workflow_activations(activation_id),
    transition_id uuid NOT NULL REFERENCES workflow_transition_definitions(transition_id),
    domain_id uuid NOT NULL REFERENCES domains(domain_id),
    grant_epoch bigint NOT NULL CHECK (grant_epoch > 0),
    confirmation_issuer text NOT NULL CHECK (char_length(confirmation_issuer) BETWEEN 1 AND 256),
    confirmation_id text NOT NULL CHECK (char_length(confirmation_id) BETWEEN 16 AND 128),
    action_digest text NOT NULL CHECK (action_digest ~ '^[0-9a-f]{64}$'),
    successful_activation_id uuid UNIQUE REFERENCES workflow_activation_closures(activation_id),
    CHECK (successful_activation_id IS NULL OR successful_activation_id = activation_id),
    UNIQUE (confirmation_issuer, confirmation_id)
);

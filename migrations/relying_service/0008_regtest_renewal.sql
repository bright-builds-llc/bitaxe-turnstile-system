-- A renewal cannot be redeemed until its exact signed offer has been verified.
-- Once status has returned expired, clock rollback must not reopen the intent.
ALTER TABLE relying_service.protected_actions
    ADD COLUMN renewal_challenge_id TEXT,
    ADD COLUMN renewal_closed BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT renewal_binding_scope CHECK (
        (renewal_challenge_id IS NULL AND NOT renewal_closed)
        OR (protected_action_type = 'subscription_renewal'
            AND action_policy = 'subscription_renewal_v1'
            AND action_reference ~ '^renewal_[0-9a-f]{32}$')
    );

CREATE UNIQUE INDEX renewal_challenge_identity
ON relying_service.protected_actions (audience, renewal_challenge_id)
WHERE renewal_challenge_id IS NOT NULL;

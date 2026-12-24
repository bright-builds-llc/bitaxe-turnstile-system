SELECT redemption_id, accepted_at_unix_seconds, claimant_jkt
FROM relying_service.redemption_records
WHERE audience = $1 AND action_reference = $2
    AND action_policy = 'subscription_renewal_v1'
    AND protected_action_type = 'subscription_renewal'

UPDATE relying_service.protected_actions
SET renewal_challenge_id = $3
WHERE audience = $1 AND action_reference = $2
    AND action_policy = 'subscription_renewal_v1'
    AND protected_action_type = 'subscription_renewal'
    AND renewal_challenge_id IS NULL AND NOT renewal_closed

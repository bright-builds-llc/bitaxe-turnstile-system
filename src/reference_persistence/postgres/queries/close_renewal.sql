UPDATE relying_service.protected_actions
SET renewal_closed = TRUE
WHERE audience = $1 AND action_reference = $2
    AND action_policy = 'subscription_renewal_v1'

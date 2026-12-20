ALTER TABLE pool_adapter.session_pool_selections
    DROP CONSTRAINT session_pool_selections_payout_destination_type_check,
    ADD CONSTRAINT session_pool_selections_payout_destination_type_check CHECK (
        payout_destination_type IN ('bitcoin_mainnet_address', 'approved_beneficiary')
        OR (payout_destination_type = 'bitcoin_regtest_address' AND starts_with(pool_offer_id, 'hydrapool_regtest_'))
    );

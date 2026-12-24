// Cross-check the independent bitaxe-infrastructure pool-earned.test.mjs vector.
use super::*;
use crate::work::AssignedTarget;
use serde_json::json;

#[test]
fn software_renewal_share_matches_the_isolated_verifier() -> Result<(), Box<dyn std::error::Error>>
{
    // Arrange. The easy share target is software-only. The network target remains hard.
    let job = StratumJob {
        previous_block_hash: "00".repeat(32),
        coinbase_prefix: format!("0200000001{}ffffffff1003010001", "00".repeat(32)),
        coinbase_suffix: format!(
            "ffffffff05c0c5c32301000000160014{}402c420600000000160014{}0000000000000000266a24aa21a9ed{}0000000000000000026a000000000000000000226a20{}00000000",
            "1084210842".repeat(4),
            "0842108421".repeat(4),
            "00".repeat(32),
            "0123456789abcdef".repeat(4),
        ),
        merkle_branches: Vec::new(),
        version: "20000000".to_owned(),
        network_bits: "17010000".to_owned(),
        assigned_target: target_for_difficulty(&json!(1e-7))?,
    };
    let build = |nonce: &str| {
        submitted_header(
            &job,
            "20002000",
            "89abcdef",
            "1111111111111111",
            "6553f100",
            nonce,
        )
    };

    // Act
    let header = build("00000112")?;
    let work = AssignedTarget::from_be_bytes(job.assigned_target)?.credited_work();

    // Assert
    assert_eq!(
        reverse_fixed(double_sha256(&header)),
        decode_fixed_hex::<32>("0030bdf4fe617d331839089117282aff91c5654fd4490b89486f025c3f9b76da")?
    );
    assert!(meets_assigned_target(&header, &job.assigned_target));
    assert!(!meets_assigned_target(
        &build("00000111")?,
        &job.assigned_target
    ));
    assert_eq!(
        classify_network_target(&header, &job.network_bits)?,
        NetworkTargetOutcome::BelowNetworkTarget
    );
    assert_eq!(work.try_to_u64()?, 429);
    Ok(())
}

#[test]
fn staged_renewal_targets_match_the_isolated_verifier() -> Result<(), Box<dyn std::error::Error>> {
    // Arrange
    for (difficulty, expected_work) in [(256, 1_099_528_405_248), (512, 2_199_056_810_496)] {
        // Act
        let target = target_for_difficulty(&json!(difficulty))?;
        let work = AssignedTarget::from_be_bytes(target)?.credited_work();

        // Assert
        assert_eq!(work.try_to_u64()?, expected_work);
    }
    Ok(())
}

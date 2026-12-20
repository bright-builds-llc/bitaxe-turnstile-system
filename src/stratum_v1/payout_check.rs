//! Independent verification at the adapter boundary, before any work reaches a miner.
use super::{StratumJob, StratumV1Error, target::decode_hex};
use bitcoin::{Address, Network, ScriptBuf, Transaction, consensus::deserialize};

pub(super) struct Split {
    miner: ScriptBuf,
    service: ScriptBuf,
    bps: u16,
}

impl Split {
    pub(super) fn for_session(offer_id: &str, miner: &str) -> Result<Option<Self>, StratumV1Error> {
        let invalid = StratumV1Error::InvalidSessionConfig;
        let Ok(network) = std::env::var("BWG_SPLIT_NETWORK") else {
            return if offer_id.starts_with("hydrapool_") {
                Err(invalid)
            } else {
                Ok(None)
            };
        };
        let setting = |key| std::env::var(key).map_err(|_| StratumV1Error::InvalidSessionConfig);
        let endpoint = setting("BWG_WORKER_STRATUM_ENDPOINT")?;
        let bps = setting("BWG_SPLIT_BPS")?
            .parse()
            .map_err(|_| StratumV1Error::InvalidSessionConfig)?;
        let service = setting("BWG_SPLIT_DESTINATION")?;
        let offer = crate::pool_offer::split_offer(
            "https://example.invalid/privacy",
            "https://example.invalid/terms",
            &network,
            endpoint,
            service.clone(),
            bps,
        )
        .map_err(|_| StratumV1Error::InvalidSessionConfig)?;
        if offer.offer_id() != offer_id {
            return Err(invalid);
        }
        let chain = if network == "regtest" {
            Network::Regtest
        } else {
            Network::Bitcoin
        };
        let script = |raw: &str| {
            raw.parse::<Address<_>>()
                .ok()
                .and_then(|address| address.require_network(chain).ok())
                .map(|a| a.script_pubkey())
                .ok_or(StratumV1Error::InvalidSessionConfig)
        };
        Ok(Some(Self {
            miner: script(miner)?,
            service: script(&service)?,
            bps,
        }))
    }

    pub(super) fn check(
        &self,
        job: &StratumJob,
        extra1: &str,
        size: usize,
    ) -> Result<(), StratumV1Error> {
        let mut bytes = decode_hex(&job.coinbase_prefix)?;
        bytes.extend(decode_hex(extra1)?);
        bytes.resize(bytes.len() + size, 0);
        bytes.extend(decode_hex(&job.coinbase_suffix)?);
        let coinbase: Transaction =
            deserialize(&bytes).map_err(|_| StratumV1Error::InvalidFrame)?;
        let [miner, service, witness, padding, commitment] = coinbase.output.as_slice() else {
            return Err(StratumV1Error::InvalidFrame);
        };
        let total = miner
            .value
            .to_sat()
            .checked_add(service.value.to_sat())
            .ok_or(StratumV1Error::InvalidFrame)?;
        let expected = u128::from(total) * u128::from(self.bps) / 10_000;
        if !coinbase.is_coinbase()
            || miner.script_pubkey != self.miner
            || service.script_pubkey != self.service
            || expected == 0
            || u128::from(service.value.to_sat()) != expected
            || !witness
                .script_pubkey
                .as_bytes()
                .starts_with(&[0x6a, 0x24, 0xaa, 0x21, 0xa9, 0xed])
            || [witness, padding, commitment]
                .iter()
                .any(|output| output.value.to_sat() != 0 || !output.script_pubkey.is_op_return())
        {
            return Err(StratumV1Error::InvalidFrame);
        }
        Ok(())
    }
}

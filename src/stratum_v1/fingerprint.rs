use ring::digest;

pub(super) fn digest_hex(domain: &[u8], session_id: &str, request: &str) -> String {
    let mut input = domain.to_vec();
    input.extend_from_slice(session_id.as_bytes());
    input.push(0);
    input.extend_from_slice(request.as_bytes());
    digest::digest(&digest::SHA256, &input)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn global_share_digest(header: &[u8; 80]) -> String {
    let mut input = b"BWG/0.1 Stratum share fingerprint\0".to_vec();
    input.extend_from_slice(header);
    digest::digest(&digest::SHA256, &input)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

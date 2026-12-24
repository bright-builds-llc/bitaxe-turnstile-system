use super::*;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use tokio::sync::mpsc;

const REFERENCE: &str = "renewal_0123456789abcdef0123456789abcdef";
const POLICY: &str = ActionPolicy::SUBSCRIPTION_RENEWAL_V1;
const DESTINATION: &str = "bcrt1qe2qaq0e8qlp425pxytrakala7725dynwhknufr";

struct Scenario {
    database: PostgresTestDatabase,
    config: reference_service::Config,
    authority: RunningServer,
    reference: RunningServer,
    claimant: Claimant,
}

impl Scenario {
    async fn start(callback: &str) -> Result<Self, Box<dyn Error>> {
        let database = PostgresTestDatabase::start().await?;
        let config = authority_config_for(vec![
            ActionPolicy::SubscriptionRenewalV1,
            ActionPolicy::AccountCreationStandardV1,
        ])?
        .with_hydrapool(
            "regtest",
            "stratum+ssl://regtest.example:3334/".to_owned(),
            DESTINATION.to_owned(),
            210,
        )?;
        let app = AuthorityApplication::connect_postgres(config, database.database_url()).await?;
        let authority = RunningServer::spawn(authority::router(app)).await?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base_url = format!("http://{}", listener.local_addr()?);
        let config = reference_config(
            authority.base_url.clone(),
            format!("{base_url}/account-creation/redeem"),
        )?
        .with_signup_grants(
            format!("{callback}/api/internal/grants"),
            SERVICE_SECRET.to_owned(),
        )?
        .with_regtest_renewals(format!("{callback}/api/internal/renewals"), true)?;
        let reference =
            ReferenceApplication::connect_postgres(config.clone(), database.database_url()).await?;
        Ok(Self {
            database,
            config,
            authority,
            reference: RunningServer {
                base_url,
                _task: spawn_on_listener(listener, reference_service::router(reference)),
            },
            claimant: Claimant::generate()?,
        })
    }

    fn url(&self, endpoint: &str) -> String {
        format!(
            "{}/subscription-renewal/{endpoint}",
            self.reference.base_url
        )
    }

    fn intent(&self) -> Result<Value, Box<dyn Error>> {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../conformance/bwg-0.1/subscription-renewal-v1.json"
        ))?;
        let mut intent = fixture["request"].clone();
        intent["claimantKey"] = json!(self.claimant.public_jwk_json);
        intent["createdAtUnixSeconds"] =
            json!(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs());
        Ok(intent)
    }

    async fn private(&self, endpoint: &str, body: &Value) -> Result<Value, Box<dyn Error>> {
        Ok(reqwest::Client::new()
            .post(self.url(endpoint))
            .bearer_auth(SERVICE_SECRET)
            .json(body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    async fn status(&self) -> Result<Value, Box<dyn Error>> {
        self.private("status", &json!({"actionReference":REFERENCE}))
            .await
    }

    fn pass(&self, challenge: &str, now: u64) -> Result<String, Box<dyn Error>> {
        let keys = AuthorityKeySet::try_from(authority_keys()?)?;
        let signer = AuthoritySigningKey::from_seed_base64url(
            "authority-a".to_owned(),
            AUTHORITY_SIGNING_SEED,
            &keys,
        )?;
        Ok(signer.sign_gate_pass(&GatePassClaimsInput {
            iss: AUTHORITY_ISSUER.to_owned(),
            aud: RELYING_SERVICE_AUDIENCE.to_owned(),
            iat: now,
            exp: now + 120,
            jti: "pass_subscription_01".to_owned(),
            challenge_id: challenge.to_owned(),
            protected_action_type: "subscription_renewal".to_owned(),
            action_reference: REFERENCE.to_owned(),
            action_policy: POLICY.to_owned(),
            cnf: GatePassConfirmationInput {
                jkt: self.claimant.jkt()?,
            },
            bwg_version: "BWG/0.1".to_owned(),
        })?)
    }

    async fn consume(
        &self,
        pass: &str,
        proof_id: &str,
        now: u64,
    ) -> Result<reqwest::Response, Box<dyn Error>> {
        let url = self.url("redeem");
        let proof = self.claimant.sign_dpop(pass, &url, proof_id, now)?;
        Ok(reqwest::Client::new()
            .post(url)
            .json(&json!({
                "gate_pass":pass, "action_reference":REFERENCE, "dpop_proof":proof,
            }))
            .send()
            .await?)
    }
}

#[tokio::test]
async fn renewal_scope_rejects_unauthenticated_and_changed_requests() -> Result<(), Box<dyn Error>>
{
    // Arrange
    let s = Scenario::start("http://127.0.0.1:1").await?;
    let mut intent = s.intent()?;
    let client = reqwest::Client::new();

    // Act
    let metadata = client
        .get(format!(
            "{}/.well-known/pow-gate-configuration",
            s.authority.base_url
        ))
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    let unsigned = client.post(s.url("challenge")).json(&intent).send().await?;
    let status = client
        .post(s.url("status"))
        .json(&json!({"actionReference": REFERENCE}))
        .send()
        .await?;
    intent["policyId"] = json!("account-creation.standard.v1");
    let wrong = client
        .post(s.url("challenge"))
        .bearer_auth(SERVICE_SECRET)
        .json(&intent)
        .send()
        .await?;

    // Assert
    assert!(
        metadata["policies"]
            .as_array()
            .is_some_and(|policies| policies.iter().any(|policy| policy["id"] == POLICY))
    );
    assert_eq!(unsigned.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(status.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.status(), StatusCode::BAD_REQUEST);
    assert_eq!(s.status().await?, json!({"state":"unknown"}));
    Ok(())
}

#[tokio::test]
async fn renewal_rejects_cross_action_and_other_challenge_passes() -> Result<(), Box<dyn Error>> {
    // Arrange
    let s = Scenario::start("http://127.0.0.1:1").await?;
    let descriptor = s.private("challenge", &s.intent()?).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let pass = s.pass(
        descriptor["challenge_id"].as_str().ok_or("challenge id")?,
        now,
    )?;
    let signup = signed_gate_pass(&s.claimant, REFERENCE, "pass_signup", now)?;
    let other = s.pass("challenge_other", now)?;
    let proof = s.claimant.sign_dpop(
        &pass,
        &format!("{}/account-creation/redeem", s.reference.base_url),
        "proof_signup",
        now,
    )?;

    // Act
    let wrong_route = redeem(&s.reference.base_url, &pass, &proof, REFERENCE).await?;
    let wrong_action = s
        .consume(&signup, "proof_renewal_wrong_action", now)
        .await?;
    let wrong_challenge = s
        .consume(&other, "proof_renewal_wrong_challenge", now)
        .await?;

    // Assert
    assert_eq!(wrong_route.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_action.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_challenge.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(s.status().await?, json!({"state":"pending"}));
    Ok(())
}

#[tokio::test]
async fn expired_status_prevents_late_redemption() -> Result<(), Box<dyn Error>> {
    // Arrange
    let s = Scenario::start("http://127.0.0.1:1").await?;
    let descriptor = s.private("challenge", &s.intent()?).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let pass = s.pass(
        descriptor["challenge_id"].as_str().ok_or("challenge id")?,
        now,
    )?;
    let pool = sqlx::PgPool::connect(s.database.database_url()).await?;
    let set_created = "UPDATE relying_service.protected_actions SET created_at_unix_seconds = $1 WHERE action_reference = $2";
    let created = i64::try_from(now)?;
    sqlx::query(set_created)
        .bind(created - 1020)
        .bind(REFERENCE)
        .execute(&pool)
        .await?;

    // Act
    let status = s.status().await?;
    sqlx::query(set_created)
        .bind(created)
        .bind(REFERENCE)
        .execute(&pool)
        .await?;
    let late = s.consume(&pass, "proof_late", now).await?;

    // Assert
    assert_eq!(status, json!({"state":"expired"}));
    assert_eq!(late.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(s.status().await?, status);
    Ok(())
}

#[tokio::test]
async fn interrupted_delivery_reuses_original_receipt_without_creating_an_account()
-> Result<(), Box<dyn Error>> {
    // Arrange
    let (tx, mut rx) = mpsc::channel(4);
    let failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let receiver = RunningServer::spawn(Router::new().route(
        "/api/internal/renewals",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let tx = tx.clone();
            let failed = failed.clone();
            async move {
                let status = if failed.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    StatusCode::OK
                } else {
                    StatusCode::SERVICE_UNAVAILABLE
                };
                if tx.send((headers, body)).await.is_err() {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({"accepted":false})),
                    );
                }
                (status, Json(json!({"accepted":true})))
            }
        }),
    ))
    .await?;
    let s = Scenario::start(&receiver.base_url).await?;
    let descriptor = s.private("challenge", &s.intent()?).await?;
    assert_eq!(
        descriptor["work_requirement"]["expected_hashes"],
        "70368744177664"
    );
    assert_eq!(descriptor["action_policy"], POLICY);
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let pass = s.pass(
        descriptor["challenge_id"].as_str().ok_or("challenge id")?,
        now,
    )?;
    let redeemed = s
        .consume(&pass, "proof_renewal", now)
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    let worker_id = ActionWorkerId::try_from("action_worker_renewal_01".to_owned())?;
    let database = s.database.database_url();
    let accepted_at = redeemed["accepted_at_unix_seconds"]
        .as_u64()
        .ok_or("acceptedAt")?;

    // Act
    let first = ReferenceApplication::connect_postgres(s.config.clone(), database).await?;
    let retry = first.process_next_action(&worker_id, accepted_at).await?;
    drop(first);
    let next = ReferenceApplication::connect_postgres(s.config.clone(), database).await?;
    let delivered = next
        .process_next_action(&worker_id, accepted_at + 30)
        .await?;
    let replay = s.consume(&pass, "proof_renewal_replay", now).await?;
    let status = s.status().await?;
    let lookup_url = s.url(&format!("outcomes/{REFERENCE}"));
    let proof =
        s.claimant
            .sign_outcome_proof(&lookup_url, REFERENCE, "proof_renewal_lookup", now)?;
    let record = reqwest::Client::new()
        .get(lookup_url)
        .header(CLAIMANT_PROOF_HEADER, proof)
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;

    // Assert
    assert!(matches!(
        retry,
        ActionProcessingOutcome::RetryScheduled { .. }
    ));
    assert!(matches!(
        delivered,
        ActionProcessingOutcome::Succeeded { .. }
    ));
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        record["outcome"],
        json!({"status":"succeeded","result":{"subscription_renewed":true}})
    );
    let expected = json!({"actionReference":REFERENCE,"claimantKeyThumbprint":s.claimant.jkt()?,
        "policyId":POLICY,"environment":"regtest","redemptionId":redeemed["redemption_id"],"acceptedAtUnixSeconds":accepted_at});
    for _ in 0..2 {
        let (headers, body) = rx.try_recv()?;
        assert_eq!(headers["idempotency-key"], REFERENCE);
        assert_eq!(headers["authorization"], format!("Bearer {SERVICE_SECRET}"));
        assert_eq!(body, expected);
    }
    let mut consumed = expected;
    consumed["state"] = json!("consumed");
    assert_eq!(status, consumed);
    let pool = sqlx::PgPool::connect(database).await?;
    let accounts =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM relying_service.reference_accounts")
            .fetch_one(&pool)
            .await?;
    assert_eq!(accounts, 0);
    Ok(())
}

#[tokio::test]
async fn delivery_exhaustion_keeps_original_consumption_available_for_reconciliation()
-> Result<(), Box<dyn Error>> {
    // Arrange
    let receiver = RunningServer::spawn(Router::new().route(
        "/api/internal/renewals",
        post(|| async { StatusCode::SERVICE_UNAVAILABLE }),
    ))
    .await?;
    let s = Scenario::start(&receiver.base_url).await?;
    let descriptor = s.private("challenge", &s.intent()?).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let pass = s.pass(
        descriptor["challenge_id"].as_str().ok_or("challenge id")?,
        now,
    )?;
    let response = s
        .consume(&pass, "proof_exhaustion", now)
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    let worker_id = ActionWorkerId::try_from("action_worker_reconcile".to_owned())?;
    let worker =
        ReferenceApplication::connect_postgres(s.config.clone(), s.database.database_url()).await?;

    // Act
    for offset in [10, 20, 30] {
        let action = worker.process_next_action(&worker_id, now + offset).await?;
        assert!(matches!(
            action,
            ActionProcessingOutcome::RetryScheduled { .. }
        ));
    }
    let terminal = worker.process_next_action(&worker_id, now + 40).await?;
    let status = s.status().await?;

    // Assert
    assert_eq!(terminal, ActionProcessingOutcome::NoWork);
    assert_eq!(status["state"], "consumed");
    assert_eq!(status["redemptionId"], response["redemption_id"]);
    assert_eq!(
        status["acceptedAtUnixSeconds"],
        response["accepted_at_unix_seconds"]
    );
    assert_eq!(status["claimantKeyThumbprint"], s.claimant.jkt()?);
    Ok(())
}

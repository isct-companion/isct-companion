//! Connecting with the person's Google account of the school.
use super::{
    client::{self, Client, Endpoint},
    identity::{SavedSession, SessionToken},
    interrupt, ExamError,
};
use app_infra::oauth::{
    self,
    code_exchange::{self, CodeExchange, OAuthClient, Options},
    NativeBrowserAuth,
};
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use reqwest::Method;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignIn {
    local_id: String,
    email: String,
    refresh_token: String,
    id_token: String,
}

#[derive(Deserialize)]
struct GoogleClaims {
    nonce: String,
}

async fn verify_google(
    api: &Client,
    token: &str,
    client_id: &str,
    nonce: &str,
) -> Result<(), ExamError> {
    // Google's Discovery document publishes this fixed JWKS endpoint. Use the
    // signed token's kid only to select one of its keys.
    let header = decode_header(token).map_err(|_| ExamError::Identity)?;
    let kid = header.kid.ok_or(ExamError::Identity)?;
    let response = api
        .http
        .get("https://www.googleapis.com/oauth2/v3/certs")
        .send()
        .await
        .map_err(client::network)?;
    if !response.status().is_success() {
        return Err(ExamError::Unavailable);
    }
    let jwks: JwkSet = client::read(response).await?;
    let key = jwks.find(&kid).ok_or(ExamError::Identity)?;
    let key = DecodingKey::from_jwk(key).map_err(|_| ExamError::Identity)?;
    let mut rules = Validation::new(Algorithm::RS256);
    rules.set_audience(&[client_id]);
    rules.set_issuer(&["https://accounts.google.com", "accounts.google.com"]);
    rules.set_required_spec_claims(&["iss", "aud", "exp", "sub"]);
    let claims = decode::<GoogleClaims>(token, &key, &rules).map_err(|_| ExamError::Identity)?;
    if claims.claims.nonce != nonce {
        return Err(ExamError::Identity);
    }
    Ok(())
}

pub(super) async fn connect(
    api: &Client,
    client: &OAuthClient,
    browser: &dyn NativeBrowserAuth,
    cancel: &CancellationToken,
) -> Result<SessionToken, ExamError> {
    let nonce = code_exchange::random_urlsafe::<32>()?;
    let options = Options {
        scope: "openid email profile",
        prompt: "select_account",
        offline: false,
        hosted_domain: Some("m.isct.ac.jp"),
        nonce: Some(&nonce),
    };
    #[cfg(target_os = "ios")]
    let (pending, callback) = oauth::authorize(client, options, browser, cancel).await?;
    #[cfg(not(target_os = "ios"))]
    let (pending, callback) = oauth::authorize(&client.id, 0, options, browser, cancel).await?;
    interrupt(cancel, async {
        let exchange = CodeExchange::new()?;
        let tokens = exchange.exchange(client, &pending, &callback).await?;
        let id_token = tokens.id_token.ok_or(ExamError::Identity)?;
        verify_google(api, &id_token, &client.id, &nonce).await?;
        sign_in(api, &id_token).await
    })
    .await
}

/// Signs in at the service's Firebase project with a verified Google token.
async fn sign_in(api: &Client, google_token: &str) -> Result<SessionToken, ExamError> {
    let post_body: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("id_token", google_token)
        .append_pair("providerId", "google.com")
        .finish();
    let path = ["v1", "accounts:signInWithIdp"];
    let request = api.request(Endpoint::IdentityToolkit, Method::POST, &path)?;
    let request = request.json(&serde_json::json!({
        "requestUri": "http://localhost",
        "postBody": post_body,
        "returnSecureToken": true,
    }));
    let answer: SignIn = api.firebase(request).await?;
    let saved = SavedSession {
        uid: answer.local_id,
        email: answer.email,
        refresh_token: answer.refresh_token,
        registered: false,
    };
    SessionToken::new(saved, answer.id_token)
}

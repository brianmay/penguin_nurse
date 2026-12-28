mod claims;
pub mod middleware;

use openid::{Discovered, Options, error::ClientError};
use thiserror::Error;
use url::Url;

use crate::server::database::models::users::{
    create_user, get_user_by_email, get_user_by_oidc_id, update_user,
};

use super::database::{self, connection::DatabasePool, models::users::User};

#[derive(Debug, Clone)]
pub struct Config {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
    pub scopes: String,
}

type OpenIdClient = openid::Client<Discovered, claims::StandardClaims>;
type Token = openid::Token<claims::StandardClaims>;

pub struct Client {
    oidc_client: OpenIdClient,
    config: Config,
}

#[derive(Error, Debug)]
pub enum Error {
    // Parse error
    #[error("Parse error: {0}")]
    UrlParse(#[from] url::ParseError),

    // OIDC error
    #[error("OpenID error: {0}")]
    OpenId(#[from] openid::error::Error),

    // OIDC error
    #[error("OpenID Client error: {0}")]
    OpenIdClient(#[from] ClientError),

    // No Token error
    #[error("No token")]
    NoToken,

    // Request token error
    #[error("Request token error: {0}")]
    RequestToken(ClientError),

    // Token decode error
    #[error("Token decode error: {0}")]
    TokenDecode(openid::error::Error),

    // Token validation error
    #[error("Token validation error: {0}")]
    TokenValidation(openid::error::Error),

    // Request user info error
    #[error("Request user info error: {0}")]
    RequestUserInfo(openid::error::Error),

    // User info missing error
    #[error("User info missing {0}")]
    UserInfoMissing(String),

    // Database error
    #[error("Database error: {0}")]
    Database(#[from] database::connection::Error),
}

impl Client {
    pub async fn new(config: &Config) -> Result<Client, Error> {
        let cloned_config = config.clone();

        let client_id = config.client_id.clone();
        let client_secret = config.client_secret.clone();
        let redirect = Some(config.redirect_uri.clone());
        let issuer = Url::parse(&config.issuer)?;

        let client = OpenIdClient::discover(client_id, client_secret, redirect, issuer).await?;

        let client = Client {
            oidc_client: client,
            config: cloned_config,
        };

        Ok(client)
    }

    pub fn get_auth_url(&self, origin_url: &str) -> Result<String, Error> {
        let auth_url = self.oidc_client.auth_url(&Options {
            scope: Some(self.config.scopes.to_string()),
            state: Some(origin_url.to_string()),
            ..Default::default()
        })?;

        Ok(auth_url.into())
    }

    async fn login(&self, code: &str, pool: &DatabasePool) -> Result<User, Error> {
        let mut token: Token = self
            .oidc_client
            .request_token(code)
            .await
            .map_err(Error::RequestToken)?
            .into();

        if let Some(id_token) = token.id_token.as_mut() {
            self.oidc_client
                .decode_token(id_token)
                .map_err(Error::TokenDecode)?;
            self.oidc_client
                .validate_token(id_token, None, None)
                .map_err(Error::TokenValidation)?;
        } else {
            return Err(Error::NoToken);
        }

        let groups = token
            .id_token
            .as_ref()
            .and_then(|id_token| id_token.payload().ok())
            .and_then(|claims| claims.groups.as_ref())
            .cloned()
            .unwrap_or_default();

        let user_info = self
            .oidc_client
            .request_userinfo(&token)
            .await
            .map_err(Error::RequestUserInfo)?;

        let name = user_info
            .name
            .ok_or_else(|| Error::UserInfoMissing("name".into()))?;

        let email = user_info
            .email
            .ok_or_else(|| Error::UserInfoMissing("email".into()))?;

        let is_admin = groups.contains(&"admin".to_string());

        let mut conn = pool.get().await.map_err(database::connection::Error::Bb8)?;

        let user = get_user_by_oidc_id(&mut conn, &user_info.sub)
            .await
            .map_err(database::connection::Error::Diesel)?;

        let user = if let Some(user) = user {
            Some(user)
        } else {
            get_user_by_email(&mut conn, &email)
                .await
                .map_err(database::connection::Error::Diesel)?
        };

        let user = if let Some(user) = user {
            let updates = database::models::users::UpdateUser {
                full_name: None,
                oidc_id: Some(Some(user_info.sub.as_str())),
                email: None,
                is_admin: Some(is_admin),
                username: None,
                password: None,
                date_of_birth: None,
                sex: None,
            };

            update_user(&mut conn, user.id, updates)
                .await
                .map_err(database::connection::Error::Diesel)?
        } else {
            let updates = database::models::users::NewUser {
                full_name: name.as_str(),
                oidc_id: Some(user_info.sub.as_str()),
                email: email.as_str(),
                is_admin,
                username: name.as_str(),
                password: "",
                sex: None,
            };
            create_user(&mut conn, updates)
                .await
                .map_err(database::connection::Error::Diesel)?
        };

        Ok(user)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(authorization_endpoint: &str) -> Client {
        let provider: openid::Config = serde_json::from_value(serde_json::json!({
            "issuer": "https://example.com",
            "authorization_endpoint": authorization_endpoint,
            "token_endpoint": "https://example.com/token",
            "jwks_uri": "https://example.com/jwks",
            "response_types_supported": ["code"]
        }))
        .unwrap();
        let config = Config {
            issuer: "https://example.com".into(),
            client_id: "client".into(),
            client_secret: String::new(),
            redirect_uri: "https://app.example.com/callback".into(),
            scopes: "openid profile".into(),
        };
        let oidc_client = OpenIdClient::new(
            provider.into(),
            config.client_id.clone(),
            config.client_secret.clone(),
            Some(config.redirect_uri.clone()),
            Default::default(),
            None,
        );
        Client {
            oidc_client,
            config,
        }
    }

    #[test]
    fn auth_url_preserves_scope_and_state() {
        let url = client("https://example.com/authorize")
            .get_auth_url("/home")
            .unwrap();
        let url = Url::parse(&url).unwrap();
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(url.path(), "/authorize");
        assert_eq!(
            params.get("scope").map(|v| v.as_ref()),
            Some("openid profile")
        );
        assert_eq!(params.get("state").map(|v| v.as_ref()), Some("/home"));
    }

    #[test]
    fn auth_url_propagates_insecure_endpoint_error() {
        assert!(matches!(
            client("http://example.com/authorize").get_auth_url("/"),
            Err(Error::OpenId(openid::error::Error::Insecure(_)))
        ));
    }
}

use crate::{Client, HttpError, catalog::Connection};
use anyhow::{Result, ensure};
use rovar_i18n::t;

fn form_error(error: anyhow::Error, invalid: &'static str) -> anyhow::Error {
    match error.downcast_ref::<HttpError>().map(|e| e.status) {
        Some(400) => error.context(t(invalid)),
        Some(429) => error.context(t("server-login-rate-limited")),
        _ => error,
    }
}

pub enum AccountAction {
    Load,
    Password(rovar_api::ChangePassword),
    Revoke(Option<String>),
}

impl Client {
    /// A failed refresh must not obscure a password or session change that succeeded.
    pub async fn account(
        &self,
        action: AccountAction,
    ) -> (Option<&'static str>, Result<Vec<rovar_api::AccountSession>>) {
        let outcome = match action {
            AccountAction::Load => Ok(None),
            AccountAction::Password(password) => self
                .json::<serde_json::Value>(
                    "PUT",
                    "account/password",
                    Some(serde_json::json!(password)),
                )
                .await
                .map(|_| Some("account-password-updated"))
                .map_err(|error| form_error(error, "account-password-invalid")),
            AccountAction::Revoke(id) => {
                let path = id
                    .map(|id| format!("account/sessions/{id}"))
                    .unwrap_or_else(|| "account/sessions".into());
                self.json::<serde_json::Value>("DELETE", &path, None)
                    .await
                    .map(|_| Some("account-sessions-revoked"))
            }
        };
        match outcome {
            Ok(message) => (message, self.json("GET", "account/sessions", None).await),
            Err(error) => (None, Err(error)),
        }
    }
}

pub enum SpaceAction {
    Load,
    Create(String),
    Join(String),
    Invite,
    Remove(String),
}

pub struct Membership {
    pub identity: rovar_api::Identity,
    pub selected: String,
    pub members: Vec<rovar_api::Member>,
    pub invitation: Option<String>,
}

impl Connection {
    pub async fn membership(&self, action: SpaceAction) -> Result<Membership> {
        let client = self.client();
        let mut selected = self.space.id.clone();
        let mut invitation = None;
        match action {
            SpaceAction::Load => {}
            SpaceAction::Create(name) => {
                ensure!(!name.trim().is_empty(), "{}", t("server-team-required"));
                let space: rovar_api::Space = client
                    .json("POST", "teams", Some(serde_json::json!({ "name": name })))
                    .await
                    .map_err(|error| form_error(error, "space-team-name-long"))?;
                selected = space.id;
            }
            SpaceAction::Join(code) => {
                ensure!(!code.trim().is_empty(), "{}", t("space-code-required"));
                let space: rovar_api::Space = client
                    .json(
                        "POST",
                        "teams/join",
                        Some(serde_json::json!({ "code": code })),
                    )
                    .await
                    .map_err(|error| form_error(error, "space-code-invalid"))?;
                selected = space.id;
            }
            SpaceAction::Invite => {
                let value: rovar_api::Invitation = client
                    .json("POST", &format!("teams/{selected}/invites"), None)
                    .await?;
                invitation = Some(value.code);
            }
            SpaceAction::Remove(user) => {
                client
                    .json::<serde_json::Value>(
                        "DELETE",
                        &format!("teams/{selected}/members/{user}"),
                        None,
                    )
                    .await?;
            }
        }
        let identity: rovar_api::Identity = client.json("GET", "session", None).await?;
        ensure!(
            identity.server_id == self.identity.server_id
                && identity.user_id == self.identity.user_id,
            "{}",
            rovar_i18n::t("server-account-mismatch")
        );
        let space = identity
            .spaces
            .iter()
            .find(|s| s.id == selected)
            .or_else(|| identity.spaces.iter().find(|s| s.kind == "personal"))
            .ok_or_else(|| anyhow::anyhow!("Account has no workspace"))?;
        selected = space.id.clone();
        let members = if space.kind == "team" {
            client
                .json::<Vec<rovar_api::Member>>("GET", &format!("teams/{selected}/members"), None)
                .await?
        } else {
            Vec::new()
        };
        Ok(Membership {
            identity,
            selected,
            members,
            invitation,
        })
    }
}

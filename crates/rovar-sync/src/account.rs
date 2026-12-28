use crate::{Connection, HttpError, Remote, Runtime};
use anyhow::{Result, bail, ensure};
use rovar_client::account::Membership;
use rovar_i18n::t;

pub struct SpaceDetails {
    pub connection: Connection,
    pub members: Vec<rovar_api::Member>,
    pub invitation: Option<String>,
}

impl<R: Runtime> Remote<R> {
    pub fn team_access_removed(&self, account: &Connection) -> bool {
        !account.authenticated
            && account.space.kind == "team"
            && self.connections().iter().any(|c| {
                c.authenticated
                    && c.url == account.url
                    && c.identity.server_id == account.identity.server_id
                    && c.identity.user_id == account.identity.user_id
                    && !c
                        .identity
                        .spaces
                        .iter()
                        .any(|space| space.id == account.space.id)
            })
    }

    /// A reply from a previous sign-in must not reconnect or sign out a newer session.
    pub fn session_result<T>(
        &mut self,
        account: &Connection,
        result: Result<T>,
        cx: &mut R::Context<'_>,
    ) -> Result<T> {
        ensure!(
            self.connection(&account.id)
                .is_some_and(|c| c.authenticated && c.generation == account.generation),
            "{}",
            t("server-session-expired")
        );
        if let Err(error) = &result
            && error
                .downcast_ref::<HttpError>()
                .is_some_and(|e| e.status == 401)
        {
            self.sign_out(&account.id, cx);
            bail!("{}", t("server-session-expired"));
        }
        result
    }

    pub fn update_spaces(
        &mut self,
        account: &Connection,
        result: Result<Membership>,
        cx: &mut R::Context<'_>,
    ) -> Result<SpaceDetails> {
        let Membership {
            identity,
            selected,
            members,
            invitation,
        } = self.session_result(account, result, cx)?;
        self.connect(account.url.clone(), identity, account.token.clone(), cx)?;
        let connection = self
            .connections()
            .iter()
            .find(|c| {
                c.authenticated
                    && c.url == account.url
                    && c.identity.user_id == account.identity.user_id
                    && c.space.id == selected
            })
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("{}", t("server-account-mismatch")))?;
        Ok(SpaceDetails {
            connection,
            members,
            invitation,
        })
    }
}

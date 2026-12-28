use super::{Registry, Screen, Server, Workspace};
use anyhow::{Result, ensure};
use rovar_client::{Client, catalog::Catalog};
use rovar_i18n::t;

#[derive(Clone, PartialEq)]
pub(super) struct Form {
    pub server: Server,
    pub resume: Option<String>,
    pub personal: bool,
    pub teams: bool,
}

impl Form {
    pub fn resume(server: Server, id: String) -> Self {
        Self {
            server,
            resume: Some(id),
            personal: false,
            teams: false,
        }
    }
}

#[derive(Copy, Clone, PartialEq)]
pub(super) enum Mode {
    Login,
    Personal,
    Team,
}

pub(super) enum Change {
    #[cfg(target_family = "wasm")]
    BrowserSession,
    Add {
        address: String,
        name: String,
    },
    Rename {
        address: String,
        name: String,
    },
    Remove(String),
    Check(Server),
    Authenticate {
        form: Form,
        mode: Mode,
        username: String,
        password: String,
        team: String,
    },
    #[cfg(not(target_family = "wasm"))]
    SignOut(Server, String),
}

pub(super) enum Next {
    Screen(Screen),
    Enter(Workspace),
}

impl Registry {
    pub(crate) async fn sign_out(&self, id: &str) -> Result<()> {
        let account = self
            .signed_in(id)
            .ok_or_else(|| anyhow::anyhow!("{}", t("server-account-mismatch")))?;
        account.client().logout().await?;
        self.update(|r, cx| {
            if r.connection(id)
                .is_some_and(|c| c.generation == account.generation)
            {
                r.sign_out(id, cx);
            }
        });
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        {
            use super::credentials::{Action, access};
            let ids = self
                .read()
                .connections()
                .iter()
                .filter(|c| {
                    !c.authenticated
                        && c.url == account.url
                        && c.identity.user_id == account.identity.user_id
                })
                .map(|c| c.id.clone())
                .collect::<Vec<_>>();
            for id in ids {
                if let Err(error) = access(&id, Action::Delete).await {
                    log::warn!("Could not forget server session: {error:#}");
                }
            }
        }
        Ok(())
    }

    fn connect(
        &self,
        url: String,
        identity: rovar_api::Identity,
        token: &str,
    ) -> Result<Workspace> {
        let id = self.update(|r, cx| {
            let id = r.connect(url, identity, token.to_owned(), cx)?;
            r.retry(cx);
            Ok::<_, anyhow::Error>(id)
        })?;
        self.workspaces()
            .into_iter()
            .find(|w| w.id == id)
            .ok_or_else(|| anyhow::anyhow!("{}", t("server-account-mismatch")))
    }
}

#[cfg(target_family = "wasm")]
fn browser_client() -> Result<Client> {
    let origin = web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .ok_or_else(|| anyhow::anyhow!("Missing browser origin"))?;
    Client::new(&origin)
}

impl Change {
    pub async fn apply(self, registry: &Registry) -> Result<Next> {
        let screen = match self {
            #[cfg(target_family = "wasm")]
            Self::BrowserSession => {
                let client = browser_client()?;
                let (info, identity) = client.browser_session().await?;
                if let Some(identity) = identity {
                    return registry.connect(client.url, identity, "").map(Next::Enter);
                }
                Screen::Login(Form {
                    server: Server {
                        name: "Rovar".into(),
                        address: client.url,
                    },
                    resume: None,
                    personal: info.registration.personal,
                    teams: info.registration.teams,
                })
            }
            Self::Add { address, name } => {
                let client = Client::new(&address)?;
                Catalog::validate_name(&name)?;
                let info = client.server_info().await?;
                let address = client.url;
                let name = registry
                    .read()
                    .servers()
                    .get(&address)
                    .cloned()
                    .unwrap_or(name);
                registry.update(|r, cx| r.save_server(address.clone(), name.clone(), cx))?;
                let server = Server { address, name };
                if registry.read().accounts(&server.address).is_empty() {
                    Screen::Login(Form {
                        server,
                        resume: None,
                        personal: info.registration.personal,
                        teams: info.registration.teams,
                    })
                } else {
                    Screen::Accounts(server)
                }
            }
            Self::Rename { address, name } => {
                registry.update(|r, cx| r.save_server(address, name, cx))?;
                Screen::List
            }
            Self::Remove(address) => {
                registry.update(|r, cx| r.remove_server(&address, cx))?;
                Screen::List
            }
            Self::Check(server) => {
                let policy = Client::new(&server.address)?
                    .server_info()
                    .await?
                    .registration;
                Screen::Login(Form {
                    server,
                    resume: None,
                    personal: policy.personal,
                    teams: policy.teams,
                })
            }
            Self::Authenticate {
                form,
                mode,
                username,
                password,
                team,
            } => {
                let register = mode != Mode::Login;
                #[cfg(not(target_family = "wasm"))]
                let client = Client::new(&form.server.address)?;
                #[cfg(target_family = "wasm")]
                let client = browser_client()?;
                let login = client
                    .authenticate(
                        &username,
                        &password,
                        register,
                        (mode == Mode::Team).then_some(team.as_str()),
                    )
                    .await?;
                {
                    let engine = registry.read();
                    if let Some(id) = &form.resume {
                        ensure!(
                            engine
                                .connection(id)
                                .is_some_and(|c| c.identity.server_id == login.identity.server_id
                                    && c.identity.user_id == login.identity.user_id),
                            "{}",
                            t("server-account-mismatch")
                        );
                    }
                    #[cfg(not(target_family = "wasm"))]
                    ensure!(
                        engine.servers().contains_key(&client.url),
                        "{}",
                        t("server-account-mismatch")
                    );
                }
                let token = if cfg!(target_family = "wasm") {
                    String::new()
                } else {
                    login.token
                };
                let workspace = registry.connect(client.url, login.identity, &token)?;
                #[cfg(any(target_os = "linux", target_os = "macos", windows))]
                {
                    use super::credentials::{Action, access};
                    let action = Action::Store {
                        username: workspace.user.clone(),
                        token,
                    };
                    if let Err(error) = access(&workspace.id, action).await {
                        log::warn!("Could not remember server session: {error:#}");
                    }
                }
                return Ok(Next::Enter(workspace));
            }
            #[cfg(not(target_family = "wasm"))]
            Self::SignOut(server, id) => {
                registry.sign_out(&id).await?;
                Screen::Accounts(server)
            }
        };
        Ok(Next::Screen(screen))
    }
}

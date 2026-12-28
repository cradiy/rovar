pub(crate) mod imports;
pub(crate) mod skill;
pub(crate) use rovar_agent::{protocol, transport};

pub(crate) fn run() {
    match rovar_agent::run_cli() {
        Ok(false) => crate::app::start(),
        Ok(true) => {}
        Err(error) => {
            let logging = rovar_storage::logging::init();
            log::error!("{error:#}");
            drop(logging);
            std::process::exit(1);
        }
    }
}

use flexi_logger::{
    Cleanup, Criterion, Duplicate, FileSpec, Logger, LoggerHandle, Naming, WriteMode,
};
use std::{backtrace::Backtrace, path::PathBuf};

pub struct Logging(LoggerHandle);

pub fn init() -> Option<Logging> {
    let logger = || {
        Logger::try_with_env_or_str("off,rovar=info,gpui=info,solor=info")
            .map(|logger| logger.panic_if_error_channel_is_broken(false))
    };
    let file = || -> anyhow::Result<_> {
        let directory = pollster::block_on(directory())?;
        let handle = logger()?
            .log_to_file(FileSpec::default().directory(&directory).basename("rovar"))
            .rotate(
                Criterion::Size(10 * 1024 * 1024),
                Naming::TimestampsDirect,
                Cleanup::KeepLogFiles(5),
            )
            .format(flexi_logger::with_thread)
            .adaptive_format_for_stderr(flexi_logger::AdaptiveFormat::WithThread)
            .duplicate_to_stderr(Duplicate::Warn)
            .write_mode(WriteMode::Async)
            .start()?;
        Ok((handle, directory.display().to_string()))
    };
    let (handle, directory) = match file() {
        Ok(file) => file,
        Err(error) => {
            let handle = logger()
                .ok()?
                .log_to_stderr()
                .adaptive_format_for_stderr(flexi_logger::AdaptiveFormat::WithThread)
                .start()
                .ok()?;
            log::warn!("Could not start Rovar file logging: {error:#}");
            (handle, String::from("stderr"))
        }
    };
    let previous = std::panic::take_hook();
    let panic_logger = handle.clone();
    std::panic::set_hook(Box::new(move |info| {
        log::error!(target: "rovar::panic", "{info}\n{}", Backtrace::force_capture());
        panic_logger.flush();
        previous(info);
    }));
    log::info!(
        "Starting Rovar {} os={} arch={} pid={} logs={}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::process::id(),
        directory
    );
    Some(Logging(handle))
}

async fn directory() -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    use solor_io::{FileSystem, IoExecutor, LocationHandle, SystemLocation};

    let executor = IoExecutor::default();
    let directory = if let Some(path) = std::env::var_os("ROVAR_LOG_DIR") {
        let path = PathBuf::from(path);
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        LocationHandle::from_path(parent, executor)
            .create_dir(
                path.file_name()
                    .and_then(|name| name.to_str())
                    .context("Invalid log directory")?,
            )
            .await?;
        path
    } else {
        let root = if let Some(path) = std::env::var_os("ROVAR_DATA_DIR") {
            LocationHandle::from_path(path, executor)
        } else {
            FileSystem::current("rovar")?
                .location(SystemLocation::AppData)
                .await?
        };
        root.create_dir("logs").await?;
        root.path()
            .context("Log directory has no native path")?
            .join("logs")
    };
    Ok(directory)
}

impl Drop for Logging {
    fn drop(&mut self) {
        log::info!("Rovar stopped");
        self.0.shutdown();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_logging_rotates_and_retains_thread_panics() {
        if std::env::var_os("ROVAR_LOGGING_TEST_CHILD").is_some() {
            let logging = super::init().expect("logger initialization failed");
            log::warn!(target: "external_dependency", "Third-party diagnostic excluded from the log");
            log::warn!(target: "gpui::diagnostics", "GPUI diagnostic captured by the logger");
            let payload = "x".repeat(8192);
            for index in 0..1400 {
                log::info!("rotation record {index}: {payload}");
            }
            let thread = std::thread::Builder::new()
                .name("logging-panic-probe".into())
                .spawn(|| panic!("background panic captured by the logger"))
                .unwrap();
            assert!(thread.join().is_err());
            log::info!("Logging continued after the worker panic");
            drop(logging);
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "logging::tests::file_logging_rotates_and_retains_thread_panics",
                "--nocapture",
            ])
            .env("ROVAR_LOGGING_TEST_CHILD", "1")
            .env("ROVAR_LOG_DIR", directory.path())
            .env_remove("RUST_LOG")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let files: Vec<_> = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert!((2..=6).contains(&files.len()), "{files:?}");
        let contents = files
            .iter()
            .map(|path| std::fs::read_to_string(path).unwrap())
            .collect::<String>();
        for expected in [
            "GPUI diagnostic captured by the logger",
            "logging-panic-probe",
            "background panic captured by the logger",
            "Logging continued after the worker panic",
            "Rovar stopped",
        ] {
            assert!(contents.contains(expected), "Missing {expected}");
        }
        assert!(!contents.contains("Third-party diagnostic excluded from the log"));
    }
}

use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use collect_metadata::{Collector, diagnostics};

use super::config::AppSettings;

struct Runtime {
    collector: Arc<Collector>,
    worker: tauri::async_runtime::JoinHandle<()>,
}

impl Runtime {
    fn start(collector: Collector) -> Self {
        let collector = Arc::new(collector);
        let worker = tauri::async_runtime::spawn(Arc::clone(&collector).run_batch_worker());
        Self { collector, worker }
    }
}

pub(super) struct DesktopState {
    runtime: RwLock<Runtime>,
    config_lock: tokio::sync::Mutex<()>,
    database_file: PathBuf,
    pub(super) settings: AppSettings,
}

impl DesktopState {
    pub(super) fn load(directory: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let database_file = directory.join("database-url");
        let url = match fs::read_to_string(&database_file) {
            Ok(url) if !url.trim().is_empty() => Some(url),
            Ok(_) => None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return diagnostics::startup_step("database_config", Err(error.into())),
        };
        let settings = AppSettings::load(&directory.join("tmdb-token"), None, None)
            .map_err(io::Error::other)?;
        let collector = settings
            .collector_from_environment(url)
            .map_err(io::Error::other)?;
        Ok(Self {
            runtime: RwLock::new(Runtime::start(collector)),
            config_lock: tokio::sync::Mutex::new(()),
            database_file,
            settings,
        })
    }

    pub(super) fn collector(&self) -> Arc<Collector> {
        Arc::clone(&self.runtime.read().expect("desktop runtime lock").collector)
    }

    pub(super) async fn configure_database(&self, url: &str) -> Result<(), String> {
        let _config = self.config_lock.lock().await;
        if env::var("DATABASE_URL")
            .ok()
            .is_some_and(|value| !value.trim().is_empty())
            || env::var_os("PGHOST").is_some()
        {
            return Err("当前使用环境变量配置 PostgreSQL，请修改环境变量后重新启动。".into());
        }
        let url = url.trim();
        if url.is_empty() {
            return Err("请输入 PostgreSQL 连接地址。".into());
        }
        let collector = self
            .settings
            .configure(Collector::from_database_url(url)?)?;
        collector.init_storage().await?;
        save_database_url(&self.database_file, url).map_err(
            |_| "PostgreSQL 连接成功，但本机配置保存失败。请检查应用配置目录权限和磁盘空间。",
        )?;
        let mut runtime = self.runtime.write().expect("desktop runtime lock");
        runtime.worker.abort();
        *runtime = Runtime::start(collector);
        Ok(())
    }
}

impl Drop for DesktopState {
    fn drop(&mut self) {
        let runtime = self
            .runtime
            .get_mut()
            .unwrap_or_else(|error| error.into_inner());
        runtime.worker.abort();
    }
}

fn save_database_url(path: &Path, url: &str) -> io::Result<()> {
    let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    writeln!(file, "{url}")?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

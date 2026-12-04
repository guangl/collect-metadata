use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use collect_metadata::{
    BangumiSettings, Collector, EmbySettings, LanguageSettings, OutputSettings, TmdbSettings,
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, sync::Arc};
use tower::ServiceExt;

#[path = "../../src/bin/collect-metadata-web/api.rs"]
mod api;

#[derive(Clone)]
pub struct Backend {
    service: Arc<std::sync::RwLock<Service>>,
    root: PathBuf,
    runtime: Arc<tokio::runtime::Runtime>,
}

struct Service {
    collector: Arc<Collector>,
    router: axum::Router,
    worker: tokio::task::JoinHandle<()>,
}
impl Drop for Service {
    fn drop(&mut self) {
        self.worker.abort();
    }
}
impl Service {
    fn configure(root: &std::path::Path, collector: Collector) -> Result<Collector, String> {
        let collector = collector
            .with_tmdb_settings(Arc::new(TmdbSettings::from_file(root.join("tmdb-token"))?))
            .with_bangumi_settings(Arc::new(BangumiSettings::from_file(
                root.join("bangumi-token"),
            )?))
            .with_language_settings(Arc::new(LanguageSettings::load(Some(
                root.join("metadata-languages.json"),
            ))?))
            .with_output_settings(Arc::new(OutputSettings::load(
                root.join("output-settings.json"),
                None,
            )?))
            .with_emby_settings(Arc::new(EmbySettings::load(
                root.join("emby-settings.json"),
            )?))
            .with_ai_config_file(&root.join("ai.json"))?;
        Ok(collector)
    }
    fn start(collector: Collector, rt: &tokio::runtime::Runtime) -> Self {
        let collector = Arc::new(collector);
        let worker = rt.spawn(collector.clone().run_batch_worker());
        let router = api::routes()
            .layer(axum::middleware::from_fn(api::api_diagnostics))
            .with_state(collector.clone());
        Self {
            collector,
            worker,
            router,
        }
    }
}
impl Backend {
    pub fn new() -> Result<Self, String> {
        let root = match std::env::var_os("COLLECT_METADATA_CONFIG_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => directories::BaseDirs::new()
                .ok_or("无法定位配置目录")?
                .config_dir()
                .join("com.collectmetadata.desktop"),
        };
        let logs = if std::env::var_os("COLLECT_METADATA_CONFIG_DIR").is_some() {
            root.join("logs")
        } else if cfg!(target_os = "macos") {
            directories::BaseDirs::new()
                .unwrap()
                .home_dir()
                .join("Library/Logs/com.collectmetadata.desktop")
        } else {
            directories::BaseDirs::new()
                .unwrap()
                .data_local_dir()
                .join("com.collectmetadata.desktop/logs")
        };
        collect_metadata::diagnostics::init_desktop(logs);
        let db = match fs::read_to_string(root.join("database-url")) {
            Ok(s) => Some(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        let runtime = Arc::new(tokio::runtime::Runtime::new().map_err(|e| e.to_string())?);
        let _guard = runtime.enter();
        let service = Arc::new(std::sync::RwLock::new(Service::start(
            Service::configure(&root, Collector::from_environment(db)?)?,
            &runtime,
        )));
        drop(_guard);
        Ok(Self {
            service,
            root,
            runtime,
        })
    }

    pub async fn bytes(&self, path: String, body: Option<Value>) -> Result<Vec<u8>, String> {
        if let Some(rest) = path.strip_prefix("local-browser/") {
            let (action, arguments) = rest.split_once('/').ok_or("本地浏览参数无效")?;
            let parts: Vec<String> = serde_json::from_str(arguments).map_err(|e| e.to_string())?;
            let config = self.root.join("browse-root.json");
            let action = action.to_owned();
            return self
                .runtime
                .spawn_blocking(move || {
                    use collect_metadata::folder_browser;
                    let Some(root) = folder_browser::load_root(&config)? else {
                        return Ok(Vec::new());
                    };
                    match action.as_str() {
                        "list" => serde_json::to_vec(&folder_browser::list(&root, &parts)?)
                            .map_err(|e| e.to_string()),
                        "preview" => serde_json::to_vec(&folder_browser::preview(&root, &parts)?)
                            .map_err(|e| e.to_string()),
                        "directory-art" | "file-art" => {
                            folder_browser::poster(&root, &parts, action == "directory-art")
                                .ok_or_else(|| "无本地封面".into())
                        }
                        _ => Err("本地浏览操作无效".into()),
                    }
                })
                .await
                .map_err(|e| e.to_string())?;
        }
        if path == "/api/settings/postgres"
            && let Some(url) = body.as_ref().and_then(Value::as_str)
        {
            let url = url.trim().to_string();
            let root = self.root.clone();
            let service = self.service.clone();
            let runtime = self.runtime.clone();
            return self
                .runtime
                .spawn(async move {
                    let collector = Service::configure(&root, Collector::from_database_url(&url)?)?;
                    collector.init_storage().await?;
                    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
                    let mut file =
                        tempfile::NamedTempFile::new_in(&root).map_err(|e| e.to_string())?;
                    use std::io::Write;
                    writeln!(file, "{url}")
                        .and_then(|_| file.as_file().sync_all())
                        .map_err(|e| e.to_string())?;
                    file.persist(root.join("database-url"))
                        .map_err(|e| e.to_string())?;
                    *service.write().expect("collector lock") = Service::start(collector, &runtime);
                    Ok(Vec::new())
                })
                .await
                .map_err(|e| e.to_string())?;
        }
        let router = self.service.read().expect("collector lock").router.clone();
        self.runtime
            .spawn(async move {
                let request = Request::builder()
                    .method(if body.is_some() { "POST" } else { "GET" })
                    .uri(path)
                    .header("Content-Type", "application/json")
                    .body(body.map_or_else(Body::empty, |v| Body::from(v.to_string())))
                    .map_err(|e| e.to_string())?;
                let response = router.oneshot(request).await.expect("infallible router");
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 64 << 20)
                    .await
                    .map_err(|e| e.to_string())?;
                if !status.is_success() {
                    return Err(super::response_error(status.as_u16(), &bytes));
                }
                Ok(bytes.to_vec())
            })
            .await
            .map_err(|e| e.to_string())?
    }

    pub async fn remember_directory(&self, path: PathBuf) -> Result<Value, String> {
        let config = self.root.join("browse-root.json");
        self.runtime
            .spawn_blocking(move || {
                let listing = collect_metadata::folder_browser::list(&path, &[])?;
                collect_metadata::folder_browser::save_root(&config, &path)?;
                serde_json::to_value(listing).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())?
    }

    pub async fn scan(&self, path: PathBuf) -> Result<Value, String> {
        self.runtime
            .spawn_blocking(move || {
                serde_json::to_value(collect_metadata::scan_native_folder(&path)?)
                    .map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())?
    }

    pub async fn scrape(
        &self,
        batch: i64,
        row: i64,
        files: Vec<String>,
        candidate: Option<Value>,
    ) -> Result<Value, String> {
        let collector = self
            .service
            .read()
            .expect("collector lock")
            .collector
            .clone();
        self.runtime
            .spawn(async move {
                let candidate = candidate
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|e| e.to_string())?;
                Ok(json!(
                    collector
                        .scrape_folder_work(batch, row, files, candidate)
                        .await?
                ))
            })
            .await
            .map_err(|e| e.to_string())?
    }
}

impl Backend {
    pub(super) fn has_database(&self) -> bool {
        self.service
            .read()
            .expect("collector lock")
            .collector
            .storage_configured()
    }
    pub fn theme(&self, choice: Option<u8>) -> u8 {
        let path = self.root.join("appearance");
        if let Some(value) = choice {
            if fs::create_dir_all(&self.root).is_ok() {
                let _ = fs::write(path, value.to_string());
            }
            return value;
        }
        fs::read_to_string(path)
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|n: &u8| *n < 3)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires access to public metadata providers"]
    fn standalone_folder_scrape() {
        let sample = tempfile::tempdir().unwrap();
        let root = sample.path().join("settings");
        let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
        let _guard = runtime.enter();
        let collector =
            Service::configure(&root, Collector::from_environment(None).unwrap()).unwrap();
        let service = Arc::new(std::sync::RwLock::new(Service::start(collector, &runtime)));
        drop(_guard);
        let backend = Backend {
            root,
            runtime,
            service,
        };
        let media = sample.path().join("Steins Gate (2011)");
        let output = sample.path().join("output");
        fs::create_dir(&media).unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(media.join("Steins.Gate.S01E01.mkv"), []).unwrap();
        backend.runtime.block_on(async {
            assert_eq!(
                backend
                    .request("/api/settings/postgres".into(), None)
                    .await
                    .unwrap(),
                "none"
            );
            assert!(
                backend
                    .request("/api/emby/catalog".into(), None)
                    .await
                    .unwrap()
                    .is_null()
            );
            backend
                .request(
                    "/api/settings/output".into(),
                    Some(json!({"enabled":true,"directory":output,"emby_nfo":true})),
                )
                .await
                .unwrap();
            let preview = backend.scan(media.clone()).await.unwrap();
            let files: Vec<String> =
                serde_json::from_value(preview["preview"]["works"][0]["source_files"].clone())
                    .unwrap();
            let mut result = backend.scrape(-1, 1, files.clone(), None).await.unwrap();
            if let Some(choice) = result["candidates"].as_array().and_then(|c| c.first()) {
                result = backend
                    .scrape(-1, 1, files, Some(choice.clone()))
                    .await
                    .unwrap();
            }
            let dest = PathBuf::from(
                result["output"]["directory"]
                    .as_str()
                    .expect("export directory"),
            );
            assert!(dest.join("metadata.json").is_file());
            assert!(dest.join("tvshow.nfo").is_file());
            assert_eq!(
                fs::metadata(media.join("Steins.Gate.S01E01.mkv"))
                    .unwrap()
                    .len(),
                0
            );
        });
    }
}

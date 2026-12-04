//! One request per invocation. Native clients exchange UTF-8 JSON over pipes.
use collect_metadata::{CandidateChoice, Collector, EmbyScrapeScope, scan_native_folder};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json, to_value};
use std::{io, path::PathBuf, time::Duration};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Request {
    Scan {
        folder: PathBuf,
    },
    Collect {
        paths: Vec<String>,
        directory: PathBuf,
        candidate: Option<CandidateChoice>,
    },
    Catalog {
        server: String,
    },
    Enqueue {
        server: String,
        id: String,
        scope: EmbyScrapeScope,
    },
}

fn endpoint(server: &str, parts: &[&str]) -> Result<Url, String> {
    let mut url = Url::parse(server.trim()).map_err(|_| "请输入 Collect Metadata 服务地址。")?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err("服务器地址必须使用 HTTP 或 HTTPS。".into());
    }
    url.set_query(None);
    url.set_fragment(None);
    url.path_segments_mut()
        .map_err(|_| "服务地址无效。")?
        .pop_if_empty()
        .extend(parts);
    Ok(url)
}

async fn response(request: reqwest::RequestBuilder) -> Result<Value, String> {
    let reply = request
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let status = reply.status();
    let body: Value = reply
        .json()
        .await
        .map_err(|_| format!("服务响应格式无效（{status}）。"))?;
    if !status.is_success() {
        return Err(body["error"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| status.to_string()));
    }
    Ok(body)
}

async fn run(request: Request) -> Result<Value, String> {
    match request {
        Request::Scan { folder } => {
            to_value(scan_native_folder(&folder)?.preview).map_err(|e| e.to_string())
        }
        Request::Collect {
            paths,
            candidate,
            directory,
        } => {
            let result = Collector::without_database()?
                .export_local_work(paths, candidate, &directory)
                .await?;
            to_value(result).map_err(|e| e.to_string())
        }
        remote => {
            let client = Client::builder()
                .timeout(Duration::from_secs(90))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())?;
            match remote {
                Request::Catalog { server } => {
                    response(client.get(endpoint(&server, &["api", "emby", "catalog"])?)).await
                }
                Request::Enqueue { server, id, scope } => {
                    response(
                        client
                            .post(endpoint(&server, &["api", "emby", "items", &id, "scrape"])?)
                            .json(&scope),
                    )
                    .await
                }
                _ => unreachable!(),
            }
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let result = match serde_json::from_reader(io::stdin().lock()) {
        Ok(request) => run(request).await,
        Err(e) => Err(format!("无法读取请求：{e}")),
    };
    let reply = match result {
        Ok(data) => json!({"data":data}),
        Err(error) => json!({"error":error}),
    };
    if serde_json::to_writer(io::stdout().lock(), &reply).is_err() {
        std::process::exit(1);
    }
}

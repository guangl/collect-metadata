mod episodes;
#[cfg(feature = "web")]
mod season_mapping;
mod subjects;

use std::{sync::Arc, time::Duration};

use reqwest::{Client, Url, header};
use serde_json::Value;

use super::{EntityCache, MediaKind};
use crate::providers::{Failure, request_text};
#[cfg(feature = "web")]
pub(crate) use season_mapping::{MappedAirdate, mapped_episode_candidate};
pub(crate) use subjects::is_cast;

const NAME: &str = "Bangumi";
const PAGE_SIZE: usize = 200;

pub(crate) fn id(value: &str) -> Option<u32> {
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse::<u32>().ok().filter(|&value| value > 0)
}

pub(crate) fn id_query(query: &str) -> Option<&str> {
    let (prefix, id) = query.split_once([':', '：'])?;
    prefix
        .trim()
        .eq_ignore_ascii_case("bangumi")
        .then_some(id.trim())
}

fn text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(crate) struct Bangumi {
    api_root: Url,
    authorization: Option<header::HeaderValue>,
    cache: EntityCache,
}

impl Default for Bangumi {
    fn default() -> Self {
        Self {
            api_root: Url::parse("https://api.bgm.tv/v0/").unwrap(),
            authorization: None,
            cache: EntityCache::default(),
        }
    }
}

impl Bangumi {
    #[cfg(all(test, feature = "web"))]
    pub(crate) fn fixture(api_root: Url) -> Self {
        Self {
            api_root,
            ..Self::default()
        }
    }

    pub(crate) fn authenticated(token: &str) -> Option<Self> {
        let token = token.trim();
        if token.is_empty()
            || token.len() > 8192
            || !token.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return None;
        }
        let mut value = header::HeaderValue::from_str(&format!("Bearer {token}")).ok()?;
        value.set_sensitive(true);
        Some(Self {
            authorization: Some(value),
            ..Self::default()
        })
    }

    pub(crate) async fn validate(&self, client: &Client) -> Result<(), String> {
        let user = self
            .api(client, "me", None)
            .await
            .map_err(|error| format!("Bangumi 连接测试失败。{}", error.description()))?;
        if !user["id"].as_u64().is_some_and(|id| id > 0) {
            return Err("Bangumi 未返回有效的用户资料。".into());
        }
        Ok(())
    }

    async fn api(
        &self,
        client: &Client,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, Failure> {
        let url = self.api_root.join(path).expect("static Bangumi API path");
        let text = request_text(&url, |url| {
            let mut request = match body {
                Some(body) => client.post(url).json(body),
                None => client.get(url),
            }
            .header(header::ACCEPT, "application/json");
            if let Some(value) = &self.authorization {
                request = request.header(header::AUTHORIZATION, value.clone());
            }
            request
        })
        .await?;
        serde_json::from_str(&text).map_err(|_| Failure::format_changed())
    }

    async fn subject(&self, client: &Client, id: u32) -> Result<Arc<Value>, Failure> {
        let key = format!("Bangumi-{id}");
        if let Some(subject) = self.cache.get(&key) {
            return Ok(subject);
        }
        let data = self.api(client, &format!("subjects/{id}"), None).await?;
        if data["id"].as_u64() != Some(u64::from(id)) {
            return Err(Failure::format_changed());
        }
        let data = Arc::new(data);
        self.cache.insert(&key, Arc::clone(&data));
        Ok(data)
    }

    async fn episodes(&self, client: &Client, id: u32, kind: MediaKind) -> (Vec<Value>, bool) {
        let key = format!("episodes:{}:{id}", kind.code());
        if let Some(data) = self.cache.get(&key)
            && let Some(episodes) = data.as_array()
        {
            return (episodes.clone(), true);
        }
        let mut episodes = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(9);
        for _ in 0..10 {
            let offset = episodes.len();
            let mut path = format!("episodes?subject_id={id}&limit={PAGE_SIZE}&offset={offset}");
            if kind == MediaKind::Movie {
                path.push_str("&type=0");
            }
            let Ok(Ok(mut data)) =
                tokio::time::timeout_at(deadline, self.api(client, &path, None)).await
            else {
                break;
            };
            let Some(total) = data["total"].as_u64() else {
                break;
            };
            if data["offset"].as_u64() != Some(offset as u64) {
                break;
            }
            let Some(page) = data["data"].as_array_mut() else {
                break;
            };
            let empty = page.is_empty();
            episodes.append(page);
            if episodes.len() as u64 >= total {
                self.cache
                    .insert(&key, Arc::new(Value::Array(episodes.clone())));
                return (episodes, true);
            }
            if empty {
                break;
            }
        }
        (episodes, false)
    }

    async fn complete_series_episodes(&self, client: &Client, id: u32) -> Option<Vec<Value>> {
        let (episodes, complete) = self.episodes(client, id, MediaKind::Series).await;
        complete.then_some(episodes)
    }
}

pub(crate) fn chinese_overview(value: &str) -> bool {
    whatlang::detect(value)
        .is_some_and(|info| info.is_reliable() && info.lang() == whatlang::Lang::Cmn)
}

#[cfg(all(test, feature = "web"))]
#[tokio::test]
async fn validates_the_token_using_the_authenticated_user_endpoint() {
    use axum::{Json, Router, http::HeaderMap, routing::get};
    use serde_json::json;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = listener.local_addr().unwrap();
    let app = Router::new().route(
        "/v0/me",
        get(|headers: HeaderMap| async move {
            assert_eq!(headers[header::AUTHORIZATION], "Bearer fixture-token");
            Json(json!({"id": 123, "username": "fixture"}))
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut provider = Bangumi::authenticated(" fixture-token ").unwrap();
    provider.api_root = Url::parse(&format!("http://{root}/v0/")).unwrap();
    provider.validate(&Client::new()).await.unwrap();
    server.abort();
}

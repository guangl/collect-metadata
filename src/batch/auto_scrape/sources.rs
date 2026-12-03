use std::{future::Future, path::Path};

use serde_json::{Value, json};

use super::{ScrapePersistence, ScrapeRun};
use crate::{
    CandidateChoice, Collector, LookupResponse, MediaKind, MediaProvider,
    batch::{folder, worker},
    collect::Source,
    providers::media::episode_title::{needs_title, usable},
};

pub(super) async fn gather_private(
    collector: &Collector,
    path: &Path,
    home: &Source,
) -> Result<LookupResponse, String> {
    let code = path
        .file_stem()
        .and_then(|name| name.to_str())
        .and_then(folder::av_code)
        .or_else(|| {
            path.parent()?
                .file_name()?
                .to_str()
                .and_then(folder::av_code)
        })
        .ok_or("无法从私人影片文件名识别番号。")?;
    let mut result = collector.gather_av(&code).await?;
    if !result.has_fields() {
        return Err("未获得私人影片资料。".into());
    }
    let sources = result.record["sources"]
        .as_array_mut()
        .ok_or("采集记录缺少来源。")?;
    sources.push(json!(home));
    Ok(result)
}

impl<P: ScrapePersistence> ScrapeRun<'_, P> {
    pub(super) async fn gather_child(
        &self,
        home: &Source,
        query: &str,
    ) -> Result<LookupResponse, String> {
        let item = &home.data["item"];
        let series_id = item["SeriesId"].as_str().ok_or("Emby 条目缺少所属剧集。")?;
        let series = self
            .emby
            .item(
                &self.collector.client,
                series_id,
                "Series",
                "Path,ProviderIds,OriginalTitle,ProductionYear,PremiereDate",
            )
            .await?;
        let series = &series;
        self.with_provider_backup(MediaKind::Series, series, |choice| async move {
            let result = self
                .collector
                .gather_automatic_child(
                    self.emby,
                    home.clone(),
                    query,
                    &choice,
                    series,
                    self.timezone,
                )
                .await?;
            if self.event.item_type == "Episode"
                && needs_title(item)
                && usable(&result.record["fields"]["title"], item).is_none()
            {
                return Err("来源尚未提供可核对的分集标题。".into());
            }
            Ok(result)
        })
        .await
    }

    pub(super) async fn gather_work(
        &self,
        kind: MediaKind,
        home: &Source,
        query: &str,
    ) -> Result<LookupResponse, String> {
        self.with_provider_backup(kind, &home.data["item"], |choice| async move {
            self.collector
                .gather_automatic_work(kind, self.event.id.clone(), query, home.clone(), &choice)
                .await
        })
        .await
    }

    async fn with_provider_backup<F>(
        &self,
        kind: MediaKind,
        item: &Value,
        gather: impl Fn(CandidateChoice) -> F + Sync,
    ) -> Result<LookupResponse, String>
    where
        F: Future<Output = Result<LookupResponse, String>> + Send,
    {
        let choice = match_work(self.collector, kind, item).await?;
        let primary = choice.provider;
        let error = match gather(choice).await {
            Ok(record) => return Ok(record),
            Err(error) => error,
        };
        let backup = async {
            let other = self.collector.automatic_backup(kind, item, primary).await?;
            eprintln!(
                "Automatic scrape {} {} switching metadata provider: {} -> {}",
                self.event.item_type,
                self.event.id,
                provider_label(primary),
                provider_label(other.provider)
            );
            gather(other).await
        }
        .await;
        backup.map_err(|other| format!("主来源：{error}；备用来源：{other}"))
    }
}

async fn match_work(
    collector: &Collector,
    kind: MediaKind,
    item: &Value,
) -> Result<CandidateChoice, String> {
    let ids = &item["ProviderIds"];
    if let Some(id) = ids["Tmdb"]
        .as_str()
        .filter(|id| id.parse::<u32>().is_ok_and(|n| n > 0))
    {
        return Ok(CandidateChoice {
            provider: MediaProvider::Tmdb,
            id: id.into(),
        });
    }
    if let Some(path) = item["Path"].as_str()
        && let Some(hint) = Path::new(path)
            .components()
            .rev()
            .take(2)
            .find_map(|part| folder::catalog_query(part.as_os_str().to_str()?))
        && let Some((provider, id)) = hint.split_once(':')
    {
        return Ok(CandidateChoice {
            provider: if provider == "tmdb" {
                MediaProvider::Tmdb
            } else {
                MediaProvider::Bangumi
            },
            id: id.into(),
        });
    }
    if let Some(id) = ids["Bangumi"]
        .as_str()
        .filter(|id| id.parse::<u32>().is_ok_and(|n| n > 0))
    {
        return Ok(CandidateChoice {
            provider: MediaProvider::Bangumi,
            id: id.into(),
        });
    }
    let title = item["OriginalTitle"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
        .or_else(|| item["Name"].as_str())
        .ok_or("Emby 条目缺少可匹配的片名。")?;
    let year = item["ProductionYear"]
        .as_u64()
        .and_then(|year| year.try_into().ok());
    if let Some(year) = year {
        let candidates = collector.automatic_tmdb_search(kind, title).await;
        let normalized = worker::normalize(title);
        let mut exact = candidates.iter().filter(|candidate| {
            candidate.year == Some(year)
                && std::iter::once(&candidate.title)
                    .chain(&candidate.match_titles)
                    .any(|title| worker::normalize(title) == normalized)
        });
        if let Some(candidate) = exact.next().filter(|_| exact.next().is_none()) {
            return Ok(CandidateChoice {
                provider: MediaProvider::Tmdb,
                id: candidate.id.clone(),
            });
        }
    }
    collector
        .search_match(kind, title, year, collector.ai_configured())
        .await
        .map(|(candidate, _)| candidate)
        .map_err(|outcome| {
            outcome
                .message
                .unwrap_or_else(|| "公开来源存在多个候选，请为文件或剧集目录添加来源 ID。".into())
        })
}

fn provider_label(provider: MediaProvider) -> &'static str {
    match provider {
        MediaProvider::Tmdb => "TMDB",
        MediaProvider::Bangumi => "Bangumi",
        MediaProvider::Tvmaze => "TVmaze",
        MediaProvider::Wikidata => "Wikidata",
    }
}

mod durable;
mod mapping;
mod persistence;
mod sources;
mod writeback;

use mapping::SeasonMap;
use persistence::ScrapePersistence;

#[cfg(test)]
#[path = "../tests/automatic_scrape.rs"]
mod workflow_tests;

use std::{
    env,
    ffi::OsString,
    ops::ControlFlow,
    path::{Component, Path, PathBuf},
    time::Duration,
};

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use crate::{
    Collector, MediaKind,
    output::write_automatic,
    providers::media::{
        emby::{EPISODE_QUERY_PREFIX, Emby, is_item_id},
        episode_title::{needs_title, usable},
        validate_episode_groups,
    },
};

#[cfg(test)]
use {crate::MediaProvider, jiff::civil::Date, writeback::fill_cast_portraits};

const RETRY_WINDOW: Duration = Duration::from_secs(7 * 24 * 3600);
const MISSING_ITEM_GRACE: Duration = Duration::from_secs(15 * 60);

enum Outcome {
    Skipped,
    Written(usize),
    Enriched,
    NoVerifiedSource,
    AwaitingTitle,
    AwaitingAirdateReview,
    MissingItem,
}

pub struct AutoScrape {
    spool: PathBuf,
    url: Option<String>,
    roots: Vec<PathBuf>,
    private_roots: Vec<PathBuf>,
    central_metadata: bool,
    season_map: SeasonMap,
    database_season_map: bool,
    emby_timezone: TimeZone,
    skip_specials: bool,
}

struct ScrapeRun<'a, P> {
    collector: &'a Collector,
    event: &'a Event,
    emby: &'a Emby,
    timezone: &'a TimeZone,
    persistence: &'a P,
    central: bool,
}

struct Event {
    path: PathBuf,
    id: String,
    item_type: &'static str,
    backfill: bool,
}

impl Event {
    fn parse(path: PathBuf) -> Option<Self> {
        let backfill = match path.extension()?.to_str()? {
            "event" => false,
            "backfill" => true,
            _ => return None,
        };
        let (kind, id) = path.file_stem()?.to_str()?.split_once('-')?;
        let item_type = match kind {
            "Movie" => "Movie",
            "Series" => "Series",
            "Season" => "Season",
            "Episode" => "Episode",
            "Video" => "Video",
            _ => return None,
        };
        if !is_item_id(id) || (backfill && !matches!(item_type, "Series" | "Season" | "Episode")) {
            return None;
        }
        let id = id.to_owned();
        Some(Self {
            path,
            id,
            item_type,
            backfill,
        })
    }
}

impl AutoScrape {
    pub fn from_environment() -> Result<Option<Self>, String> {
        Self::from_settings(|name| env::var_os(name))
    }

    fn from_settings(value: impl Fn(&str) -> Option<OsString>) -> Result<Option<Self>, String> {
        let text = |name| value(name).and_then(|value| value.into_string().ok());
        let enabled = |name| text(name).is_some_and(|value| value.eq_ignore_ascii_case("true"));
        let Some(spool) = value("EMBY_AUTO_SCRAPE_SPOOL").filter(|path| !path.is_empty()) else {
            return Ok(None);
        };
        let spool = PathBuf::from(spool);
        if !spool.is_absolute() || !spool.is_dir() {
            return Err("EMBY_AUTO_SCRAPE_SPOOL 必须是已挂载的绝对目录。".into());
        }
        let roots = media_roots("EMBY_AUTO_SCRAPE_ROOTS", text("EMBY_AUTO_SCRAPE_ROOTS"))?;
        let private_roots = media_roots(
            "EMBY_AUTO_SCRAPE_PRIVATE_ROOTS",
            text("EMBY_AUTO_SCRAPE_PRIVATE_ROOTS"),
        )?;
        if roots.is_empty() && private_roots.is_empty() {
            return Err("请为自动刮削指定 Emby 媒体库路径。".into());
        }
        let url = text("EMBY_AUTO_SCRAPE_URL").filter(|value| !value.trim().is_empty());
        let central_metadata = enabled("EMBY_AUTO_SCRAPE_CENTRAL_METADATA");
        let timezone = text("EMBY_AUTO_SCRAPE_TIMEZONE").unwrap_or_else(|| "UTC".into());
        let emby_timezone = TimeZone::get(timezone.trim())
            .map_err(|_| "EMBY_AUTO_SCRAPE_TIMEZONE 必须是有效的 IANA 时区。")?;
        validate_episode_groups()?;
        let season_map = match value("EMBY_AUTO_SCRAPE_SEASON_MAP").filter(|path| !path.is_empty())
        {
            Some(path) => SeasonMap::parse(
                &std::fs::read_to_string(path)
                    .map_err(|error| format!("无法读取季集映射：{error}"))?,
            )?,
            None => SeasonMap::default(),
        };
        Ok(Some(Self {
            spool,
            url,
            roots,
            private_roots,
            central_metadata,
            season_map,
            database_season_map: enabled("EMBY_AUTO_SCRAPE_DB_SEASON_MAP"),
            emby_timezone,
            skip_specials: enabled("EMBY_AUTO_SCRAPE_SKIP_SPECIALS"),
        }))
    }

    async fn events(&self) -> std::io::Result<Vec<Event>> {
        let mut events = tokio::fs::read_dir(&self.spool).await?;
        let mut result = Vec::new();
        while let Some(entry) = events.next_entry().await? {
            if entry.file_type().await?.is_file()
                && let Some(event) = Event::parse(entry.path())
            {
                result.push(event);
            }
        }
        result.sort_unstable_by(|left, right| {
            left.backfill
                .cmp(&right.backfill)
                .then(left.id.len().cmp(&right.id.len()))
                .then(left.id.cmp(&right.id))
        });
        Ok(result)
    }

    async fn process_with(
        &self,
        collector: &Collector,
        event: &Event,
        persistence: &impl ScrapePersistence,
    ) -> Result<Outcome, String> {
        let _permit = collector.batch_permit().await;
        let emby = collector
            .emby_settings()
            .ok_or("Emby 设置不可用。")?
            .automatic_connection(self.url.as_deref())?;
        let (kind, prefix, item_type) = match event.item_type {
            "Episode" => (MediaKind::Series, EPISODE_QUERY_PREFIX, "Episode"),
            "Series" => (MediaKind::Series, "emby:", "Series"),
            "Season" => (MediaKind::Series, "emby:", "Season"),
            _ => (MediaKind::Movie, "emby:", "Movie,Video"),
        };
        let query = format!("{prefix}{}", event.id);
        // The scan may still be committing the item when its event is queued.
        let Some(home) = emby
            .automatic_item(&collector.client, &event.id, item_type)
            .await?
        else {
            return Ok(Outcome::MissingItem);
        };
        let item = &home.data["item"];
        if item["LocationType"] == "Virtual" || (self.skip_specials && is_special(item)) {
            return Ok(Outcome::Skipped);
        }
        let path = item["Path"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(Path::new)
            .ok_or("等待 Emby 完成入库并提供媒体路径。")?;
        let private = self.private_roots.iter().any(|root| path.starts_with(root));
        if !private && !self.roots.iter().any(|root| path.starts_with(root)) {
            return Ok(Outcome::Skipped);
        }
        if item["LockData"] == true
            || item["LockData"]["Enabled"] == true
            || item["IsLocked"] == true
        {
            return Ok(Outcome::Skipped);
        }
        if event.item_type == "Video" && !private {
            return Ok(Outcome::Skipped);
        }
        let central = self.central_metadata && !private;
        if event.backfill && !central {
            return Ok(Outcome::Skipped);
        }
        let episode_complete = event.item_type == "Episode" && complete_episode(item);
        let run = ScrapeRun {
            collector,
            event,
            emby: &emby,
            timezone: &self.emby_timezone,
            persistence,
            central,
        };
        let mapping = match run
            .season_mapping(item, self.database_season_map && !private, episode_complete)
            .await?
        {
            ControlFlow::Continue(mapping) => mapping,
            ControlFlow::Break(outcome) => return Ok(outcome),
        };
        let settings = collector.output_settings().ok_or("自动写回设置不可用。")?;
        let paths = settings.media_paths();
        let mapped_subjects = mapping
            .subjects
            .as_deref()
            .unwrap_or_else(|| self.season_map.subjects(item));
        let mut result = if private {
            if kind != MediaKind::Movie {
                return Ok(Outcome::Skipped);
            }
            sources::gather_private(collector, path, &home).await?
        } else if episode_complete
            || (event.backfill && event.item_type == "Episode" && mapped_subjects.is_empty())
        {
            collector
                .existing_automatic_episode(
                    &emby,
                    home,
                    &query,
                    &event.id,
                    central,
                    &self.emby_timezone,
                )
                .await?
        } else if !mapped_subjects.is_empty() {
            collector
                .gather_mapped_child(
                    &emby,
                    home,
                    &query,
                    &event.id,
                    mapped_subjects,
                    &mapping.archived,
                    mapping.airdate,
                    &self.emby_timezone,
                )
                .await?
        } else if matches!(event.item_type, "Season" | "Episode") {
            run.gather_child(&home, &query).await?
        } else {
            run.gather_work(kind, &home, &query).await?
        };
        if central {
            if let Some(outcome) = run.enrich(&mut result, item_type, mapping.server).await? {
                return Ok(outcome);
            }
        } else if event.item_type == "Episode" {
            let item =
                &crate::output::emby_source(&result.record).ok_or("缺少 Emby 文件关联。")?["item"];
            if !needs_title(item) {
                result.record["fields"]["title"] = item["Name"].clone();
                result.record["field_sources"]["title"] = json!("Emby");
            }
        }
        let item =
            &crate::output::emby_source(&result.record).ok_or("缺少 Emby 文件关联。")?["item"];
        let missing_title =
            needs_title(item) && usable(&result.record["fields"]["title"], item).is_none();
        let awaiting_title = missing_title
            && event_age(&event.path)
                .await
                .map_err(|error| format!("无法读取入库事件时间：{error}"))?
                < RETRY_WINDOW;
        let written = write_automatic(
            &collector.client,
            &emby,
            &paths,
            &result.record,
            awaiting_title,
        )
        .await?;
        if !central && (!awaiting_title || written > 0) {
            // The legacy route loads local sidecars into Emby.
            emby.refresh_sidecars(&collector.client, &event.id).await?;
        }
        if written > 0
            && let Some(error) = persistence.save_snapshot(result).await
        {
            eprintln!("Automatic scrape {} snapshot: {error}", event.id);
        }
        if awaiting_title {
            return Ok(Outcome::AwaitingTitle);
        }
        if missing_title {
            eprintln!(
                "Automatic scrape Episode {} retained its episode number after seven days without a sourced title.",
                event.id
            );
        }
        Ok(Outcome::Written(written))
    }
}

fn is_special(item: &Value) -> bool {
    match item["Type"].as_str() {
        Some("Episode") => item["ParentIndexNumber"] == 0,
        Some("Season") => item["IndexNumber"] == 0,
        _ => false,
    }
}

async fn event_age(path: &Path) -> std::io::Result<Duration> {
    Ok(tokio::fs::metadata(path)
        .await?
        .modified()?
        .elapsed()
        .unwrap_or_default())
}

fn complete_episode(item: &Value) -> bool {
    !needs_title(item)
        && item["Overview"]
            .as_str()
            .is_some_and(|value| !value.trim().is_empty())
        && item["ImageTags"]["Primary"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
}

fn media_roots(variable: &str, value: Option<String>) -> Result<Vec<PathBuf>, String> {
    value
        .unwrap_or_default()
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let path = PathBuf::from(part);
            if path.is_absolute()
                && path.parent().is_some()
                && path
                    .components()
                    .all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
            {
                Ok(path)
            } else {
                Err(format!("{variable} 必须使用明确的绝对媒体库路径。"))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_episode_requires_a_title_an_overview_and_a_primary_image() {
        let mut item = json!({"Type":"Episode","Name":"A real title","IndexNumber":7,
            "Overview":"Keep this","ImageTags":{"Primary":"existing-tag"}});
        assert!(complete_episode(&item));
        item["Name"] = json!("第 7 集");
        assert!(!complete_episode(&item));
        item["Name"] = json!("A real title");
        item["Overview"] = json!(" ");
        assert!(!complete_episode(&item));
    }
}

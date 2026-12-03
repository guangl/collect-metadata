use std::{collections::HashMap, ops::ControlFlow};

use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use serde::Deserialize;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

use super::{Outcome, ScrapePersistence, ScrapeRun};
use crate::providers::media::{
    bangumi::{MappedAirdate, mapped_episode_candidate},
    emby::{has_provider_id, is_item_id},
    episode_title::usable,
};

#[derive(Deserialize, Default)]
#[serde(transparent)]
pub(super) struct SeasonMap(HashMap<String, HashMap<u64, Vec<u32>>>);

impl SeasonMap {
    pub(super) fn parse(json: &str) -> Result<Self, String> {
        let map: Self =
            serde_json::from_str(json).map_err(|error| format!("季集映射格式无效：{error}"))?;
        for (series, seasons) in &map.0 {
            if !is_item_id(series)
                || seasons.iter().any(|(&season, subjects)| {
                    season == 0
                        || subjects.is_empty()
                        || subjects
                            .iter()
                            .enumerate()
                            .any(|(index, id)| *id == 0 || subjects[..index].contains(id))
                })
            {
                return Err(
                    "季集映射需要有效的 Emby 剧集 ID、正季号和不重复的 Bangumi 条目 ID。".into(),
                );
            }
        }
        Ok(map)
    }

    pub(super) fn subjects(&self, item: &Value) -> &[u32] {
        let number = if item["Type"] == "Episode" {
            "ParentIndexNumber"
        } else {
            "IndexNumber"
        };
        item["SeriesId"]
            .as_str()
            .zip(item[number].as_u64())
            .and_then(|(series, season)| self.0.get(series)?.get(&season))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

pub(super) struct SeasonMapping {
    pub(super) server: Option<String>,
    pub(super) subjects: Option<Vec<u32>>,
    pub(super) archived: Vec<Value>,
    pub(super) airdate: MappedAirdate,
}

impl<P: ScrapePersistence> ScrapeRun<'_, P> {
    pub(super) async fn season_mapping(
        &self,
        item: &Value,
        enabled: bool,
        episode_complete: bool,
    ) -> Result<ControlFlow<Outcome, SeasonMapping>, String> {
        let mut mapping = SeasonMapping {
            server: None,
            subjects: None,
            archived: Vec::new(),
            airdate: MappedAirdate::Legacy,
        };
        let event = self.event;
        let season_field = if event.item_type == "Episode" {
            "ParentIndexNumber"
        } else {
            "IndexNumber"
        };
        if enabled
            && (!episode_complete || self.central)
            && matches!(event.item_type, "Season" | "Episode")
            && let Some(series) = item["SeriesId"].as_str()
            && let Some(season) = item[season_field]
                .as_i64()
                .and_then(|no| i32::try_from(no).ok())
            && season > 0
        {
            let server = self
                .emby
                .automatic_server_id(&self.collector.client)
                .await?;
            mapping.subjects = self
                .persistence
                .verified_bangumi_season(&server, series, season)
                .await?;
            if mapping.subjects.is_some() {
                eprintln!(
                    "Automatic scrape {} {} using PostgreSQL season mapping.",
                    event.item_type, event.id
                );
            }
            mapping.server = Some(server);
        }
        if event.item_type == "Episode"
            && let (Some(server), Some(subjects)) = (&mapping.server, &mapping.subjects)
        {
            if episode_complete && has_provider_id(item, "Bangumi") {
                return Ok(ControlFlow::Break(
                    self.sync_mapped_episode(server, item, None).await?,
                ));
            }
            mapping.archived = match self.persistence.archived_bangumi_episodes(subjects).await {
                Ok(episodes) => episodes,
                Err(error) if episode_complete => return Err(error),
                Err(_) => Vec::new(),
            };
            let local = emby_airdate(&item["PremiereDate"], self.timezone)?;
            mapping.airdate = MappedAirdate::Local(local);
            let candidate = mapped_episode_candidate(&mapping.archived, item);
            let bangumi_id = candidate
                .and_then(|episode| episode["id"].as_u64())
                .and_then(|id| u32::try_from(id).ok())
                .filter(|&id| id > 0);
            let catalog_date = candidate
                .and_then(|episode| episode["airdate"].as_str())
                .and_then(|date| date.parse::<Date>().ok());
            if self.central
                && let Some((local, catalog_date)) = local.zip(catalog_date)
                && local != catalog_date
            {
                let Some(id) = bangumi_id else {
                    return Ok(ControlFlow::Break(Outcome::AwaitingAirdateReview));
                };
                if usable(&item["Name"], item).is_none()
                    || !self
                        .persistence
                        .verified_episode_airdate(server, item, id, local, catalog_date)
                        .await?
                {
                    return Ok(ControlFlow::Break(Outcome::AwaitingAirdateReview));
                }
                eprintln!(
                    "Automatic scrape Episode {} confirmed by official airdate {catalog_date}.",
                    event.id
                );
                return Ok(ControlFlow::Break(
                    self.sync_mapped_episode(server, item, Some(id)).await?,
                ));
            }
            // Preserve the ID-only route when conversion resolves an apparent
            // conflict, even if Emby is missing other metadata.
            let timezone_resolved_conflict = self.central
                && local.zip(catalog_date).is_some_and(|(local, catalog)| {
                    local == catalog
                        && item["PremiereDate"]
                            .as_str()
                            .and_then(|date| date.trim().get(..10))
                            .and_then(|date| date.parse::<Date>().ok())
                            .is_some_and(|stored| stored != local)
                });
            if episode_complete || timezone_resolved_conflict {
                return Ok(ControlFlow::Break(
                    self.sync_mapped_episode(server, item, bangumi_id).await?,
                ));
            }
        }
        Ok(ControlFlow::Continue(mapping))
    }
}

fn emby_airdate(value: &Value, timezone: &TimeZone) -> Result<Option<Date>, String> {
    if value.is_null() || value.as_str().is_some_and(|date| date.trim().is_empty()) {
        return Ok(None);
    }
    let parsed = value.as_str().map(str::trim).and_then(|date| {
        if date.len() == 10 {
            date.parse::<Date>().ok()
        } else if let Ok(timestamp) = date.parse::<Timestamp>() {
            Some(timezone.to_datetime(timestamp).date())
        } else if date
            .get(10..)
            .is_some_and(|time| !time.contains(['+', '-', 'Z', 'z']))
        {
            // A timestamp without an offset already represents local wall time.
            date.parse::<DateTime>().ok().map(|local| local.date())
        } else {
            None
        }
    });
    parsed
        .map(Some)
        .ok_or_else(|| "Emby 首播日格式无效，无法核对分集。".into())
}

#[cfg(test)]
#[test]
fn emby_airdate_uses_the_configured_calendar_day() {
    let shanghai = TimeZone::get("Asia/Shanghai").unwrap();
    let new_york = TimeZone::get("America/New_York").unwrap();
    for (input, zone, day) in [
        ("2021-01-11T16:00:00.0000000Z", &shanghai, "2021-01-12"),
        ("2026-11-01", &shanghai, "2026-11-01"),
        ("2026-11-01T01:00:00+09:00", &shanghai, "2026-11-01"),
        ("2026-11-01T00:00:00", &shanghai, "2026-11-01"),
        ("2026-07-01T04:30:00Z", &new_york, "2026-07-01"),
        ("2026-01-01T04:30:00Z", &new_york, "2025-12-31"),
    ] {
        assert_eq!(
            emby_airdate(&json!(input), zone),
            Ok(Some(day.parse().unwrap()))
        );
    }
    assert_eq!(emby_airdate(&Value::Null, &shanghai), Ok(None));
    assert!(emby_airdate(&json!("2021-01-11T16:00:00+99:00"), &shanghai).is_err());
    assert!(emby_airdate(&json!("2021-02-30"), &shanghai).is_err());
}

#[cfg(test)]
#[test]
fn season_map_is_scoped_to_series_and_rejects_invalid_subjects() {
    let map = SeasonMap::parse(r#"{"102":{"2":[120,140]},"103":{"2":[160]}}"#).unwrap();
    assert_eq!(
        map.subjects(&json!({"Type":"Season","SeriesId":"102","IndexNumber":2})),
        &[120, 140]
    );
    assert_eq!(
        map.subjects(
            &json!({"Type":"Episode","SeriesId":"103","ParentIndexNumber":2,"IndexNumber":1})
        ),
        &[160]
    );
    assert!(
        map.subjects(
            &json!({"Type":"Episode","SeriesId":"102","ParentIndexNumber":1,"IndexNumber":2})
        )
        .is_empty()
    );
    for invalid in [
        r#"{"102":{"0":[120]}}"#,
        r#"{"102":{"2":[]}}"#,
        r#"{"102":{"2":[0]}}"#,
        r#"{"102":{"2":[120,120]}}"#,
    ] {
        assert!(SeasonMap::parse(invalid).is_err());
    }
}

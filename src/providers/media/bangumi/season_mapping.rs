use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

use futures_util::{StreamExt, TryStreamExt, stream};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use reqwest::{Client, Url};
use serde_json::{Value, json};

use super::{
    Bangumi, NAME,
    episodes::{automatic_episode_source, normalized_title, single_episode_number},
    id,
    subjects::{image, matches_kind},
    text,
};
use crate::{
    collect::Source,
    providers::{
        field_map,
        media::{
            MediaKind, emby,
            episode_title::{self, calendar_date},
        },
    },
};

#[derive(Clone, Copy)]
pub(crate) enum MappedAirdate {
    Legacy,
    Local(Option<Date>),
}

impl MappedAirdate {
    fn matches(self, item: &Value, source: &Value) -> bool {
        match self {
            Self::Legacy => calendar_date(&item["PremiereDate"])
                .zip(calendar_date(source))
                .is_none_or(|(local, source)| (local - source).whole_days().abs() <= 1),
            Self::Local(local) => local
                .zip(text(source))
                .is_none_or(|(local, source)| source.parse().ok() == Some(local)),
        }
    }
}

impl Bangumi {
    pub(crate) async fn mapped_episode(
        &self,
        client: &Client,
        subjects: &[u32],
        archived: &[Value],
        item: &Value,
        airdate: MappedAirdate,
        language: &str,
    ) -> Result<Source, String> {
        if let Some(cached) = mapped_episode_match(archived, item, airdate)
            && let Some(id) = cached["id"].as_u64().filter(|&id| id > 0)
            && let Ok(live) = self.api(client, &format!("episodes/{id}"), None).await
            && catalog_episode_matches_live(cached, &live, item, airdate)
            && let Some(source) = automatic_episode_source(&live, item, language)
        {
            return Ok(source);
        }

        let parts: Vec<Vec<Value>> = stream::iter(subjects.iter().copied())
            .map(|subject| async move {
                self.complete_series_episodes(client, subject)
                    .await
                    .ok_or("Bangumi 未返回完整分集清单。")
            })
            .buffered(4)
            .try_collect()
            .await?;
        let episodes: Vec<_> = parts
            .into_iter()
            .flatten()
            .filter(|episode| episode["type"] == 0)
            .collect();
        let episode = mapped_episode_match(&episodes, item, airdate)
            .ok_or("无法用已核对的 Bangumi 分季映射唯一匹配此分集。")?;
        automatic_episode_source(episode, item, language)
            .ok_or_else(|| "Bangumi 分集 ID 无效。".into())
    }

    pub(crate) async fn related_season(
        &self,
        client: &Client,
        first: u32,
        number: u64,
        local: &[Value],
        timezone: &TimeZone,
    ) -> Result<Source, String> {
        let evidence = local
            .iter()
            .map(|episode| {
                let date = episode["PremiereDate"].as_str()?;
                let date = date.parse::<Date>().ok().or_else(|| {
                    date.parse::<Timestamp>()
                        .ok()
                        .map(|stamp| timezone.to_datetime(stamp).date())
                })?;
                let index = single_episode_number(episode)?;
                Some((index, date, episode))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or("本季分集缺少可核对的日期或集号。")?;
        let dates = evidence
            .iter()
            .map(|(_, date, _)| *date)
            .collect::<HashSet<_>>();
        if dates.len() < 3 || !evidence.iter().any(|(index, _, _)| *index == 1) {
            return Err("需至少三个不同放送日及首集，才能从 Bangumi 续集核对分季。".into());
        }
        let mut queue = VecDeque::from([first]);
        let mut seen = HashSet::new();
        let mut matches = Vec::new();
        while let Some(subject) = queue.pop_front() {
            if !seen.insert(subject) {
                continue;
            }
            if seen.len() > 24 {
                return Err("Bangumi 续集关系过多，需要已核对的季集映射。".into());
            }
            let identity = self
                .subject(client, subject)
                .await
                .map_err(|error| format!("Bangumi 续集：{}", error.description()))?;
            if identity["platform"] != "TV" {
                continue;
            }
            let start = identity["date"]
                .as_str()
                .and_then(|date| date.parse::<Date>().ok());
            if (subject != first || number == 1)
                && start.is_none_or(|start| {
                    evidence.iter().any(|(index, date, _)| {
                        *index == 1 && (start - *date).get_days().abs() <= 2
                    })
                })
            {
                let episodes = self
                    .complete_series_episodes(client, subject)
                    .await
                    .ok_or("Bangumi 未返回完整的续集分集清单。")?;
                if evidence.iter().all(|&(index, date, item)| {
                    related_episode(&episodes, subject, index, date, item)
                }) {
                    matches.push(subject);
                }
            }
            // Once the catalog starts after the whole local season, its sequels
            // cannot establish the identity of this season.
            if start.is_some_and(|start| dates.iter().all(|date| (start - *date).get_days() > 2)) {
                continue;
            }
            let relations = self
                .api(client, &format!("subjects/{subject}/subjects"), None)
                .await
                .map_err(|error| format!("Bangumi 续集关系：{}", error.description()))?;
            let rows = relations.as_array().ok_or("Bangumi 续集关系格式无效。")?;
            queue.extend(
                rows.iter()
                    .filter(|row| row["type"] == 2 && row["relation"] == "续集")
                    .filter_map(|row| u32::try_from(row["id"].as_u64()?).ok())
                    .filter(|&id| id > 0),
            );
        }
        if matches.len() != 1 {
            return Err("Bangumi 未找到分集日期和集次一致的唯一续集。".into());
        }
        self.mapped_season(client, &matches, number).await
    }

    pub(crate) async fn mapped_season(
        &self,
        client: &Client,
        subjects: &[u32],
        number: u64,
    ) -> Result<Source, String> {
        let parts: Vec<_> = stream::iter(subjects.iter().copied())
            .map(|id| async move {
                let subject = self
                    .subject(client, id)
                    .await
                    .map_err(|error| format!("Bangumi 条目 {id}：{}", error.description()))?;
                if !matches_kind(&subject, MediaKind::Series) {
                    return Err(format!("Bangumi 条目 {id} 不是剧集。"));
                }
                Ok(subject)
            })
            .buffered(4)
            .try_collect()
            .await?;
        let first = parts.first().ok_or("缺少已核对的 Bangumi 季条目。")?;
        let id = first["id"].as_u64().ok_or("Bangumi 季条目 ID 无效。")?;
        let page = Url::parse(&format!("https://bgm.tv/subject/{id}")).unwrap();

        // An opening cour supplies the season's lead poster. Include the
        // synopsis of every mapped cour and retain the exact source subjects.
        let poster = image(&first["images"], &["large", "common", "medium"]);
        let mut seen = HashSet::new();
        let descriptions = parts
            .iter()
            .filter_map(|subject| text(&subject["summary"]))
            .filter(|description| seen.insert(*description))
            .collect::<Vec<_>>();
        let fields = field_map([
            (
                "title",
                json!(text(&first["name_cn"]).or_else(|| text(&first["name"]))),
            ),
            (
                "description",
                json!((!descriptions.is_empty()).then(|| descriptions.join("\n\n"))),
            ),
            ("poster_url", json!(poster)),
            ("release_date", first["date"].clone()),
            ("season_number", json!(number)),
            (
                "bangumi_id",
                json!((parts.len() == 1).then(|| id.to_string())),
            ),
        ]);
        Ok(Source::found(
            NAME,
            &page,
            fields,
            json!({
                "subjects": parts.iter().map(Arc::as_ref).collect::<Vec<_>>(),
            }),
        ))
    }
}

fn related_episode(episodes: &[Value], subject: u32, index: u64, date: Date, item: &Value) -> bool {
    let known_id = emby::provider_id(item, "Bangumi")
        .and_then(id)
        .map(u64::from);
    let mut hits = episodes.iter().filter(|episode| {
        if episode["type"] != 0
            || episode["subject_id"] != subject
            || episode["ep"]
                .as_f64()
                .filter(|number| *number > 0.)
                .or_else(|| episode["sort"].as_f64())
                != Some(index as f64)
            || !episode["id"]
                .as_u64()
                .is_some_and(|id| id > 0 && known_id.is_none_or(|known| known == id))
        {
            return false;
        }
        let Some(airdate) = episode["airdate"]
            .as_str()
            .and_then(|date| date.parse::<Date>().ok())
        else {
            return false;
        };
        let same_title = [&item["OriginalTitle"], &item["Name"]]
            .into_iter()
            .filter_map(|title| episode_title::usable(title, item))
            .any(|name| {
                [&episode["name"], &episode["name_cn"]]
                    .into_iter()
                    .filter_map(text)
                    .any(|candidate| normalized_title(name) == normalized_title(candidate))
            });
        date == airdate
            || ((same_title || known_id.is_some()) && (date - airdate).get_days().abs() <= 1)
    });
    hits.next().is_some() && hits.next().is_none()
}

fn catalog_episode_matches_live(
    cached: &Value,
    live: &Value,
    item: &Value,
    airdate: MappedAirdate,
) -> bool {
    live["type"] == 0
        && ["id", "subject_id", "sort"].iter().all(|key| {
            cached[key]
                .as_u64()
                .is_some_and(|expected| live[key].as_u64() == Some(expected))
        })
        && airdate.matches(item, &live["airdate"])
}

fn mapped_episode_match<'a>(
    episodes: &'a [Value],
    item: &Value,
    airdate: MappedAirdate,
) -> Option<&'a Value> {
    let episode = mapped_episode_candidate(episodes, item)?;
    airdate
        .matches(item, &episode["airdate"])
        .then_some(episode)
}

pub(crate) fn mapped_episode_candidate<'a>(
    episodes: &'a [Value],
    item: &Value,
) -> Option<&'a Value> {
    let number = single_episode_number(item)?;
    let first = episodes.first()?["sort"]
        .as_u64()
        .filter(|&sort| sort > 0)?;
    // A mapped cour may restart "ep" at 1. "sort" must prove a
    // contiguous sequence across all mapped regular episodes.
    if episodes
        .iter()
        .enumerate()
        .any(|(index, episode)| episode["sort"].as_u64() != first.checked_add(index as u64))
    {
        return None;
    }
    let episode = episodes.get(usize::try_from(number - 1).ok()?)?;
    if let Some(expected) = emby::provider_id(item, "Bangumi").and_then(id)
        && episode["id"].as_u64() != Some(u64::from(expected))
    {
        return None;
    }
    Some(episode)
}

#[cfg(test)]
mod tests;

use super::check;
use crate::browser::catalog::{CatalogError, Entry};
use std::sync::atomic::AtomicBool;

mod fuzzy;
mod pinyin;
mod syntax;
mod text;
use syntax::{Condition, Token};

pub struct Query(Vec<Token>);

// B04 字段名禁止控制字符。用零字节隔开，避免字段名或值含等号时拼接出另一组条件。
pub(super) fn attribute_key(name: &str, value: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let pair = format!("{name}\0{value}");
    fast2s::convert(&pair.nfc().collect::<String>().to_lowercase())
}

pub struct Match {
    pub rank: u32,
    pub source: &'static str,
    pub excerpt: String,
    pub ranges: Vec<[usize; 2]>,
}

impl Query {
    pub const MAX_BYTES: usize = 4096;

    pub fn parse(input: &str) -> Result<Self, &'static str> {
        Ok(Self(syntax::parse(input)?))
    }

    pub fn matches(
        &self,
        entry: &Entry,
        root: &str,
        fields: &[(&'static str, String)],
        cancelled: &AtomicBool,
    ) -> Result<Option<Match>, CatalogError> {
        check(cancelled)?;
        if self.0.is_empty() {
            return Ok(None);
        }
        let mut hits = Vec::new();
        for token in &self.0 {
            check(cancelled)?;
            let matched = match &token.condition {
                Condition::Text(_) | Condition::Regex(_) => {
                    let hit = best_text_hit(&token.condition, fields, token.excluded, cancelled)?;
                    let found = hit.is_some();
                    if !token.excluded {
                        hits.extend(hit);
                    }
                    found
                }
                Condition::Extension(expected) => {
                    entry.kind == "file"
                        && entry.path.last().is_some_and(|name| {
                            name.rsplit_once('.').is_some_and(|(stem, ext)| {
                                !stem.is_empty() && ext.to_lowercase() == *expected
                            })
                        })
                }
                Condition::Kind(expected) => entry.kind == *expected,
                Condition::Size(op, target) => {
                    entry.size.is_some_and(|actual| op.test(actual, *target))
                }
                Condition::Modified(days) => entry
                    .modified_ms
                    .is_some_and(|time| days.contains(&time.div_euclid(86_400_000))),
                Condition::Tag(expected) => fields.iter().any(|(source, text)| {
                    *source == "tag" && fast2s::convert(&text.to_lowercase()) == *expected
                }),
                Condition::Attribute(expected) => fields
                    .iter()
                    .any(|(source, value)| *source == "attr" && value == expected),
                Condition::Status(expected) => {
                    entry.state.eq_ignore_ascii_case(expected)
                        || fields.iter().any(|(source, value)| {
                            *source == "status" && value.eq_ignore_ascii_case(expected)
                        })
                }
                Condition::Project(expected) => {
                    fast2s::convert(&root.to_lowercase()) == *expected
                        || fields.iter().any(|(source, value)| {
                            *source == "project"
                                && fast2s::convert(&value.to_lowercase()) == *expected
                        })
                }
            };
            if token.excluded == matched {
                return Ok(None);
            }
        }
        Ok(Some(make_match(entry, fields, &hits)))
    }
}

struct Location {
    field: usize,
    rank: u32,
    range: [usize; 2],
}

fn best_text_hit(
    condition: &Condition,
    fields: &[(&'static str, String)],
    excluded: bool,
    cancelled: &AtomicBool,
) -> Result<Option<Location>, CatalogError> {
    match condition {
        Condition::Regex(regex) => best_location(fields, cancelled, |_, value, _| {
            Ok(regex.find(value).map(|hit| {
                let start = value[..hit.start()].chars().count();
                (8, [start, start + hit.as_str().chars().count()])
            }))
        }),
        Condition::Text(term) => {
            if let Some(hit) = best_location(fields, cancelled, |source, value, _| {
                Ok(term.literal(source, value))
            })? {
                return Ok(Some(hit));
            }
            let translated = best_location(fields, cancelled, |_, value, cutoff| {
                term.translated(value, cutoff, cancelled)
            })?;
            if translated.is_some() || excluded {
                return Ok(translated);
            }
            best_location(fields, cancelled, |_, value, cutoff| {
                if cutoff <= 40 {
                    return Ok(None);
                }
                term.fuzzy(value, cancelled)
            })
        }
        _ => unreachable!(),
    }
}

fn best_location(
    fields: &[(&'static str, String)],
    cancelled: &AtomicBool,
    mut locate: impl FnMut(&str, &str, u32) -> Result<Option<(u32, [usize; 2])>, CatalogError>,
) -> Result<Option<Location>, CatalogError> {
    let mut best: Option<Location> = None;
    for (field, (source, value)) in fields.iter().enumerate() {
        check(cancelled)?;
        if matches!(*source, "status" | "project" | "attr") {
            continue;
        }
        let priority = source_rank(source);
        let cutoff = best.as_ref().map_or(u32::MAX, |prior| prior.rank);
        let Some((quality, range)) = locate(source, value, cutoff.saturating_sub(priority))? else {
            continue;
        };
        check(cancelled)?;
        let rank = quality + priority;
        if rank < cutoff {
            best = Some(Location { field, rank, range });
            if rank == 0 {
                break;
            }
        }
    }
    Ok(best)
}

fn source_rank(source: &str) -> u32 {
    match source {
        "name" => 0,
        "path" => 1,
        "tag" => 2,
        "note" => 3,
        "basic" => 4,
        _ => 5,
    }
}

fn make_match(entry: &Entry, fields: &[(&'static str, String)], hits: &[Location]) -> Match {
    let Some(best) = hits.iter().min_by_key(|hit| (hit.rank, hit.field)) else {
        return Match {
            rank: 0,
            source: "name",
            excerpt: entry.path.last().cloned().unwrap_or_default(),
            ranges: Vec::new(),
        };
    };
    let (source, value) = &fields[best.field];
    let start = if *source == "name" {
        0
    } else {
        best.range[0].saturating_sub(40)
    };
    let excerpt: String = if *source == "name" {
        value.clone()
    } else {
        value.chars().skip(start).take(160).collect()
    };
    let end = start + excerpt.chars().count();
    let mut ranges: Vec<[usize; 2]> = Vec::new();
    let mut locations: Vec<_> = hits
        .iter()
        .filter(|hit| hit.field == best.field)
        .map(|hit| hit.range)
        .collect();
    locations.sort_unstable();
    for [first, last] in locations {
        let first = first.max(start);
        let last = last.min(end);
        if first >= last {
            continue;
        }
        let first = first - start;
        let last = last - start;
        if let Some(current) = ranges.last_mut().filter(|range| first <= range[1]) {
            current[1] = current[1].max(last);
        } else {
            ranges.push([first, last]);
        }
    }
    Match {
        rank: hits.iter().map(|hit| hit.rank).max().unwrap_or_default() * 256
            + hits.iter().map(|hit| hit.rank).sum::<u32>(),
        source,
        excerpt,
        ranges,
    }
}

#[cfg(test)]
mod tests;

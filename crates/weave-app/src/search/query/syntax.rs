use super::text::Term;

pub(super) const INVALID_QUERY: &str = "INVALID_QUERY";
const MAX_TERMS: usize = 32;

pub(super) struct Token {
    pub(super) excluded: bool,
    pub(super) condition: Condition,
}

pub(super) fn parse(input: &str) -> Result<Vec<Token>, &'static str> {
    if input.len() > super::Query::MAX_BYTES {
        return Err(INVALID_QUERY);
    }
    let mut tokens = Vec::new();
    let mut input = input.chars().peekable();
    while input.peek().is_some() {
        if input.next_if(|ch| ch.is_whitespace()).is_some() {
            continue;
        }
        if tokens.len() == MAX_TERMS {
            return Err(INVALID_QUERY);
        }
        let excluded = input.next_if_eq(&'!').is_some();
        let mut text = String::new();
        let mut prefix = None;
        let mut quoted = false;
        while let Some(ch) = input.next_if(|ch| !ch.is_whitespace()) {
            if ch != '"' {
                text.push(ch);
                continue;
            }
            quoted = true;
            if !text.is_empty() {
                prefix = text.strip_suffix(':').and_then(canonical_key);
                if prefix.is_none() {
                    return Err(INVALID_QUERY);
                }
                text.clear();
            }
            loop {
                match input.next() {
                    Some('"') => break,
                    Some('\\') => match input.next() {
                        Some(ch @ ('"' | '\\')) => text.push(ch),
                        Some(ch) => {
                            text.push('\\');
                            text.push(ch);
                        }
                        None => return Err(INVALID_QUERY),
                    },
                    Some(ch) => text.push(ch),
                    None => return Err(INVALID_QUERY),
                }
            }
            if input.peek().is_some_and(|ch| !ch.is_whitespace()) {
                return Err(INVALID_QUERY);
            }
        }
        if text.trim().is_empty() {
            return Err(INVALID_QUERY);
        }
        let (key, value) = match prefix {
            Some(key) => (key, text.as_str()),
            None if quoted => ("", text.as_str()),
            None => text
                .split_once(':')
                .and_then(|(key, value)| canonical_key(key).map(|key| (key, value)))
                .unwrap_or(("", &text)),
        };
        tokens.push(Token {
            excluded,
            condition: condition(key, value, quoted)?,
        });
    }
    Ok(tokens)
}

pub(super) enum Condition {
    Regex(regex::Regex),
    Text(Term),
    Extension(String),
    Kind(String),
    Size(SizeOp, u64),
    Modified(std::ops::RangeInclusive<i64>),
    Tag(String),
    Attribute(String),
    Status(String),
    Project(String),
}

fn canonical_key(key: &str) -> Option<&'static str> {
    [
        "ext", "type", "size", "modified", "tag", "attr", "status", "project", "regex",
    ]
    .into_iter()
    .find(|candidate| candidate.eq_ignore_ascii_case(key))
}

fn condition(key: &str, value: &str, quoted: bool) -> Result<Condition, &'static str> {
    if value.trim().is_empty() {
        return Err(INVALID_QUERY);
    }
    let folded = value.to_lowercase();
    let result = match key {
        "ext" => {
            let extension = folded.strip_prefix('.').unwrap_or(&folded);
            if extension.is_empty()
                || extension
                    .chars()
                    .any(|ch| ch.is_whitespace() || matches!(ch, '/' | '\\'))
            {
                return Err(INVALID_QUERY);
            }
            Condition::Extension(extension.to_owned())
        }
        "type" if matches!(folded.as_str(), "file" | "folder") => Condition::Kind(folded),
        "status"
            if matches!(
                folded.as_str(),
                "present"
                    | "missing"
                    | "review"
                    | "notstarted"
                    | "inprogress"
                    | "paused"
                    | "completed"
                    | "cancelled"
                    | "archived"
            ) =>
        {
            Condition::Status(folded)
        }
        "type" | "status" => return Err(INVALID_QUERY),
        "size" => size(&folded)?,
        "modified" => {
            let (first, last) = folded.split_once("..").unwrap_or((&folded, &folded));
            let first = day(first)?;
            let last = day(last)?;
            if first > last {
                return Err(INVALID_QUERY);
            }
            Condition::Modified(first..=last)
        }
        "regex" => Condition::Regex(
            regex::RegexBuilder::new(value)
                .case_insensitive(true)
                .size_limit(256 * 1024)
                .dfa_size_limit(512 * 1024)
                .build()
                .map_err(|_| "INVALID_REGEX")?,
        ),
        "attr" => {
            let (name, value) = attribute(value)?;
            if name.trim().is_empty() || name.contains(char::is_control) || value.trim().is_empty()
            {
                return Err(INVALID_QUERY);
            }
            Condition::Attribute(super::attribute_key(name.trim(), value))
        }
        "tag" => Condition::Tag(fast2s::convert(&folded)),
        "project" => Condition::Project(fast2s::convert(&folded)),
        _ => Condition::Text(Term::new(folded, quoted)),
    };
    Ok(result)
}

// 外层引号已解码。只对字段名解开 \= 和 \\，分隔符后的路径、等号等原样保留。
fn attribute(input: &str) -> Result<(String, &str), &'static str> {
    let mut name = String::new();
    let mut chars = input.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        match ch {
            '=' => return Ok((name, &input[i + 1..])),
            '\\' => {
                let escape = chars.next_if(|(_, next)| matches!(next, '=' | '\\'));
                name.push(escape.map_or('\\', |(_, next)| next));
            }
            _ => name.push(ch),
        }
    }
    Err(INVALID_QUERY)
}

pub(super) enum SizeOp {
    Equal,
    Greater,
    Less,
    AtLeast,
    AtMost,
}

impl SizeOp {
    pub(super) fn test(&self, actual: u64, target: u64) -> bool {
        match self {
            Self::Equal => actual == target,
            Self::Greater => actual > target,
            Self::Less => actual < target,
            Self::AtLeast => actual >= target,
            Self::AtMost => actual <= target,
        }
    }
}

fn size(value: &str) -> Result<Condition, &'static str> {
    let (op, value) = [
        (">=", SizeOp::AtLeast),
        ("<=", SizeOp::AtMost),
        (">", SizeOp::Greater),
        ("<", SizeOp::Less),
        ("=", SizeOp::Equal),
    ]
    .into_iter()
    .find_map(|(prefix, op)| value.strip_prefix(prefix).map(|rest| (op, rest)))
    .unwrap_or((SizeOp::Equal, value));
    let (number, unit) = value.split_at(
        value
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(value.len()),
    );
    let number = number.parse::<u64>().map_err(|_| INVALID_QUERY)?;
    let factor = match unit {
        "" | "b" => 1,
        "kb" | "kib" => 1 << 10,
        "mb" | "mib" => 1 << 20,
        "gb" | "gib" => 1 << 30,
        "tb" | "tib" => 1 << 40,
        _ => return Err(INVALID_QUERY),
    };
    Ok(Condition::Size(
        op,
        number.checked_mul(factor).ok_or(INVALID_QUERY)?,
    ))
}

fn day(value: &str) -> Result<i64, &'static str> {
    let (year, rest) = value.split_once('-').ok_or(INVALID_QUERY)?;
    let (month, day) = rest.split_once('-').ok_or(INVALID_QUERY)?;
    fn part(value: &str, width: usize) -> Result<i64, &'static str> {
        if value.len() != width || !value.bytes().all(|ch| ch.is_ascii_digit()) {
            return Err(INVALID_QUERY);
        }
        value.parse().map_err(|_| INVALID_QUERY)
    }
    let year = part(year, 4)?;
    let month = part(month, 2)?;
    let day = part(day, 2)?;
    if year == 0 || !(1..=12).contains(&month) {
        return Err(INVALID_QUERY);
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let month = month as usize - 1;
    if day == 0 || day > lengths[month] {
        return Err(INVALID_QUERY);
    }
    let prior = year - 1;
    let days = prior * 365 + prior / 4 - prior / 100 + prior / 400;
    // 1970-01-01 UTC 之前的公历日数。
    Ok(days + lengths[..month].iter().sum::<i64>() + day - 1 - 719_162)
}

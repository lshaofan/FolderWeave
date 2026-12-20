use super::*;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Text,
    Multiline,
    Number,
    Money,
    Percent,
    Date,
    DateRange,
    SingleSelect,
    MultiSelect,
    Boolean,
    File,
    Project,
    Knowledge,
    Url,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub options: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub field_ids: Vec<String>,
}

impl Field {
    pub(super) fn valid(&self) -> bool {
        if !uuid(&self.id) || !name_ok(&self.name) {
            return false;
        }
        match self.kind {
            Kind::SingleSelect | Kind::MultiSelect => {
                !self.options.is_empty()
                    && self.options.len() <= 128
                    && distinct(&self.options)
                    && self.options.iter().all(|s| name_ok(s))
            }
            _ => self.options.is_empty(),
        }
    }

    pub(super) fn check(&self, values: &[String]) -> Result<()> {
        use Kind::*;
        let valid = match self.kind {
            DateRange => {
                values.len() == 2 && values.iter().all(|s| date(s)) && values[0] <= values[1]
            }
            MultiSelect => {
                !values.is_empty()
                    && values.len() <= self.options.len()
                    && distinct(values)
                    && values.iter().all(|s| self.options.contains(s))
            }
            Knowledge => return Err(KnowledgePending),
            _ if values.len() != 1 => false,
            _ => {
                let s = values[0].as_str();
                match self.kind {
                    Text => s.chars().count() <= 512 && !s.contains(char::is_control),
                    Multiline => {
                        s.chars().count() <= 4096
                            && !s
                                .chars()
                                .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
                    }
                    Number => decimal(s, 12),
                    Money => decimal(s, 2),
                    Percent => {
                        decimal(s, 6)
                            && !s.starts_with('-')
                            && s.parse::<f64>().is_ok_and(|v| v <= 100.0)
                    }
                    Date => date(s),
                    SingleSelect => self.options.iter().any(|option| option == s),
                    Boolean => matches!(s, "true" | "false"),
                    Project | File => uuid(s),
                    Url => web_url(s),
                    _ => false,
                }
            }
        };
        if !valid {
            return Err(InvalidMetadata);
        }
        Ok(())
    }
}

// 数字原样保存，尤其避免金额经过浮点或 JavaScript 数值转换。
fn decimal(s: &str, scale: usize) -> bool {
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    let digits =
        |s: &str, limit| !s.is_empty() && s.len() <= limit && s.bytes().all(|b| b.is_ascii_digit());
    match unsigned.split_once('.') {
        Some((whole, fraction)) => digits(whole, 18) && digits(fraction, scale),
        None => digits(unsigned, 18),
    }
}

fn date(s: &str) -> bool {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 4 | 7) {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let year = s[0..4].parse::<u16>().unwrap_or_default();
    let day = s[8..10].parse::<u8>().unwrap_or_default();
    let days = match &s[5..7] {
        "01" | "03" | "05" | "07" | "08" | "10" | "12" => 31,
        "04" | "06" | "09" | "11" => 30,
        "02" if year.is_multiple_of(400)
            || (year.is_multiple_of(4) && !year.is_multiple_of(100)) =>
        {
            29
        }
        "02" => 28,
        _ => 0,
    };
    year != 0 && (1..=days).contains(&day)
}

// 网址只作为文本保存。限制格式，不解析文件路径、不请求网络。
fn web_url(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    s.chars().count() <= 2048
        && !s.contains(|c: char| c.is_control() || c.is_whitespace() || c == '\\')
        && !authority.is_empty()
        && !authority.contains('@')
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && url::Url::parse(s).is_ok_and(|url| url.has_host())
}

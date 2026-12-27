//! 本机源键、身份凭据与排除清单只参与核对，不序列化到成品。
//! 只有固定受信的代码能运行。用户内容只写入已转义的文本节点。
use super::*;
use std::fmt::Write;

const CSS: &str = include_str!("reader.css");
const JS: &str = include_str!("reader.js");

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn integrity(value: &str) -> String {
    let hash = weave_app::sha256_hex(value.as_bytes());
    let bytes = (0..hash.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hash[i..i + 2], 16).expect("SHA256 固定十六进制"))
        .collect::<Vec<_>>();
    BASE64_STANDARD.encode(bytes)
}

struct Tree<'a> {
    children: BTreeMap<Option<&'a str>, Vec<&'a Node>>,
    links: BTreeMap<&'a str, Vec<&'a Link>>,
    labels: BTreeMap<&'a str, usize>,
}

impl Tree<'_> {
    fn append(&self, key: Option<&str>, html: &mut String) -> Result<()> {
        let Some(children) = self.children.get(&key) else {
            return Ok(());
        };
        html.push_str("<ul>");
        for n in children {
            let label = match n.kind {
                "text" => "文本",
                "folder" => "目录",
                "file" => "文件",
                _ => "主题",
            };
            let order = self.labels[n.id.as_str()];
            let branch = self.children.contains_key(&Some(n.id.as_str()));
            write!(html, "<li id=\"{}\">", n.id).unwrap();
            if branch {
                html.push_str("<details open><summary>")
            } else {
                html.push_str("<div class=\"leaf\">")
            }
            write!(
                html,
                "<span class=\"tag\">{label} {order:02}</span><span class=\"title\">{}</span>",
                escape(&n.title)
            )
            .unwrap();
            html.push_str(if branch { "</summary>" } else { "</div>" });
            if !n.content.is_empty() {
                write!(html, "<p>{}</p>", escape(&n.content)).unwrap()
            }
            if let Some(links) = self.links.get(n.id.as_str()) {
                for l in links {
                    let to = self.labels[l.to_id.as_str()];
                    write!(html,"<button type=\"button\" class=\"relation\" data-jump=\"{}\">{} ↗ {to:02}</button>",l.to_id,escape(&l.label)).unwrap();
                }
            }
            if branch {
                self.append(Some(&n.id), html)?;
                html.push_str("</details>")
            }
            html.push_str("</li>");
            if html.len() > 8 * 1024 * 1024 {
                return Err(fault("REPORT_TOO_LARGE"));
            }
        }
        html.push_str("</ul>");
        Ok(())
    }
}

pub(super) fn render(data: &Projection) -> Result<String> {
    let mut tree = Tree {
        children: BTreeMap::new(),
        labels: BTreeMap::new(),
        links: BTreeMap::new(),
    };
    for (i, n) in data.nodes.iter().enumerate() {
        tree.children
            .entry(n.parent_id.as_deref())
            .or_default()
            .push(n);
        tree.labels.insert(&n.id, i + 1);
    }
    for l in &data.links {
        tree.links.entry(&l.from_id).or_default().push(l);
    }
    let mut html = format!(
        r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; form-action 'none'; script-src 'sha256-{}'; style-src 'sha256-{}'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>画布分享</title><style>{CSS}</style></head>
<body><header><nav aria-label="画布工具">
<h1>画布分享</h1><input id="search" type="search" placeholder="搜索标题和内容" aria-label="搜索" autocomplete="off">
<div><button id="expand">展开全部</button><button id="collapse">收起全部</button></div>
<div><button id="minus" aria-label="缩小">−</button><button id="zoom" aria-label="重置缩放">100%</button><button id="plus" aria-label="放大">＋</button></div>
<div><button id="play" aria-pressed="false">逐支演示</button><button id="prev" hidden>上一支</button><button id="next" hidden>下一支</button></div>
<output aria-live="polite" id="status"></output></nav></header><main>"#,
        integrity(JS),
        integrity(CSS)
    );
    tree.append(None, &mut html)?;
    write!(html, "</main><script>{JS}</script></body></html>").unwrap();
    Ok(html)
}

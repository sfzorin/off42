//! Unsigned provenance metadata: XMP (IPTC Digital Source Type and AI properties), IPTC IIM, generator text in PNG
//! chunks and EXIF comments (Stable Diffusion WebUI, ComfyUI, NovelAI, InvokeAI, Fooocus, SwarmUI, Midjourney), and
//! EXIF camera and software fields.
use serde_json::Value;

/// Properties read from XMP packets, as (prefix:name, value) in document order; the first occurrence wins.
pub fn xmp(packets: &[String]) -> Vec<(&'static str, String)> {
    const WANTED: &[(&str, &str, &str)] = &[
        ("http://iptc.org/std/Iptc4xmpExt/2008-02-29/", "DigitalSourceType", "Iptc4xmpExt:DigitalSourceType"),
        ("http://iptc.org/std/Iptc4xmpExt/2008-02-29/", "AISystemUsed", "Iptc4xmpExt:AISystemUsed"),
        ("http://iptc.org/std/Iptc4xmpExt/2008-02-29/", "AISystemVersionUsed", "Iptc4xmpExt:AISystemVersionUsed"),
        ("http://iptc.org/std/Iptc4xmpExt/2008-02-29/", "AIPromptInformation", "Iptc4xmpExt:AIPromptInformation"),
        ("http://iptc.org/std/Iptc4xmpExt/2008-02-29/", "AIPromptWriterName", "Iptc4xmpExt:AIPromptWriterName"),
        ("http://ns.adobe.com/xap/1.0/", "CreatorTool", "xmp:CreatorTool"),
        ("http://ns.adobe.com/xap/1.0/", "CreateDate", "xmp:CreateDate"),
        ("http://ns.adobe.com/photoshop/1.0/", "Credit", "photoshop:Credit"),
        ("http://ns.adobe.com/photoshop/1.0/", "Source", "photoshop:Source"),
        ("http://ns.adobe.com/photoshop/1.0/", "DateCreated", "photoshop:DateCreated"),
        ("http://purl.org/dc/elements/1.1/", "creator", "dc:creator"),
        ("http://purl.org/dc/elements/1.1/", "title", "dc:title"),
        ("http://purl.org/dc/elements/1.1/", "description", "dc:description"),
        ("http://ns.adobe.com/tiff/1.0/", "Make", "tiff:Make"),
        ("http://ns.adobe.com/tiff/1.0/", "Model", "tiff:Model"),
        ("http://ns.adobe.com/exif/1.0/", "DateTimeOriginal", "exif:DateTimeOriginal"),
    ];
    const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut put = |key: &'static str, value: String| {
        let value = value.trim().to_string();
        if !value.is_empty() && !out.iter().any(|(k, _)| *k == key) {
            out.push((key, value));
        }
    };
    for packet in packets {
        let start = packet.find("<x:xmpmeta").or_else(|| packet.find("<rdf:RDF")).unwrap_or(0);
        let end = packet.rfind("</x:xmpmeta>").map(|e| e + 12).or_else(|| packet.rfind("</rdf:RDF>").map(|e| e + 10)).unwrap_or(packet.len());
        let Some(xml) = packet.get(start..end) else { continue };
        let Ok(doc) = roxmltree::Document::parse(xml) else { continue };
        for node in doc.descendants().filter(|n| n.is_element()) {
            // Simple properties written as attributes of rdf:Description.
            for attr in node.attributes() {
                if let Some(&(_, _, key)) = WANTED.iter().find(|(ns, name, _)| attr.namespace() == Some(ns) && attr.name() == *name) {
                    put(key, attr.value().to_string());
                }
            }
            let name = node.tag_name();
            let Some(&(_, _, key)) = WANTED.iter().find(|(ns, n, _)| name.namespace() == Some(ns) && name.name() == *n) else { continue };
            if let Some(resource) = node.attribute((RDF, "resource")) {
                put(key, resource.to_string());
                continue;
            }
            // Arrays (rdf:Seq/Bag/Alt) list their items; language alternatives keep the first.
            let items: Vec<String> = node
                .descendants()
                .filter(|n| n.tag_name().namespace() == Some(RDF) && n.tag_name().name() == "li")
                .filter_map(|n| n.text().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string))
                .collect();
            let value = if items.is_empty() {
                node.text().unwrap_or_default().to_string()
            } else if node.descendants().any(|n| n.tag_name().name() == "Alt") {
                items[0].clone()
            } else {
                items.join("; ")
            };
            put(key, value);
        }
    }
    out
}

/// IPTC IIM application record (2:xx) datasets: (dataset number, text).
pub fn iim(data: &[u8]) -> Vec<(u8, String)> {
    let mut out = Vec::new();
    let mut utf8 = false;
    let mut at = 0;
    while at + 5 <= data.len() && data[at] == 0x1c {
        let (record, dataset) = (data[at + 1], data[at + 2]);
        let mut len = u16::from_be_bytes([data[at + 3], data[at + 4]]) as usize;
        at += 5;
        if len & 0x8000 != 0 {
            let n = len & 0x7fff;
            let Some(bytes) = data.get(at..at + n).filter(|_| n <= 4) else { break };
            len = bytes.iter().fold(0, |acc, &b| (acc << 8) | b as usize);
            at += n;
        }
        let Some(value) = data.get(at..at.saturating_add(len)) else { break };
        at += len;
        if record == 1 && dataset == 90 {
            utf8 = value == b"\x1b%G";
        }
        if record == 2 {
            let text = match std::str::from_utf8(value) {
                Ok(t) if utf8 || !t.is_empty() => t.to_string(),
                _ => value.iter().map(|&b| b as char).collect(),
            };
            let text = text.trim().to_string();
            if !text.is_empty() {
                out.push((dataset, text));
            }
        }
    }
    out
}

/// Generation settings read from text metadata.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Generation {
    pub tool: String,
    pub prompt: String,
    pub negative_prompt: String,
    pub model: String,
    pub seed: String,
    pub sampler: String,
    pub steps: String,
    pub guidance: String,
    pub size: String,
}

impl Generation {
    fn fill_from_json(&mut self, v: &Value) {
        fn text(v: &Value) -> Option<String> {
            match v {
                Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                Value::Number(n) => Some(n.to_string()),
                Value::Object(o) => ["name", "model_name", "title"].iter().find_map(|k| o.get(*k).and_then(text)),
                _ => None,
            }
        }
        fn find(v: &Value, keys: &[&str], depth: usize) -> Option<String> {
            let Value::Object(o) = v else { return None };
            for k in keys {
                if let Some(t) = o.iter().find(|(key, _)| key.eq_ignore_ascii_case(k)).and_then(|(_, v)| text(v)) {
                    return Some(t);
                }
            }
            if depth == 0 {
                return None;
            }
            o.values().find_map(|child| find(child, keys, depth - 1))
        }
        let set = |field: &mut String, keys: &[&str]| {
            if field.is_empty() {
                *field = find(v, keys, 3).unwrap_or_default();
            }
        };
        set(&mut self.prompt, &["prompt", "positive_prompt", "positive"]);
        set(&mut self.negative_prompt, &["negative_prompt", "negativeprompt", "uc", "negative"]);
        set(&mut self.model, &["model", "base_model", "model_name", "checkpoint"]);
        set(&mut self.seed, &["seed", "noise_seed"]);
        set(&mut self.sampler, &["sampler", "sampler_name", "scheduler"]);
        set(&mut self.steps, &["steps"]);
        set(&mut self.guidance, &["cfg_scale", "scale", "guidance_scale", "cfgscale", "cfg"]);
    }
}

/// Stable Diffusion WebUI (AUTOMATIC1111, Forge, SD.Next) "parameters": prompt, optional "Negative prompt:"
/// paragraph, then a "Steps: …, Sampler: …, Seed: …" settings line.
pub fn webui_parameters(text: &str) -> Option<Generation> {
    let lines: Vec<&str> = text.lines().collect();
    let settings_line = lines.iter().rposition(|l| l.trim_start().starts_with("Steps: "))?;
    let body = lines[..settings_line].join("\n");
    let (prompt, negative) = match body.find("Negative prompt:") {
        Some(i) => (body[..i].trim(), body[i + 16..].trim()),
        None => (body.trim(), ""),
    };
    let mut g = Generation { tool: "Stable Diffusion WebUI".into(), prompt: prompt.into(), negative_prompt: negative.into(), ..Default::default() };
    // Settings are "Key: value" pairs split at commas outside quotes.
    let settings = lines[settings_line..].join(", ");
    let mut pairs = Vec::new();
    let (mut current, mut quoted) = (String::new(), false);
    for c in settings.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                current.push(c);
            }
            ',' if !quoted => pairs.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    pairs.push(current);
    for pair in pairs {
        let Some((key, value)) = pair.split_once(':') else { continue };
        let value = value.trim().trim_matches('"').to_string();
        match key.trim() {
            "Seed" => g.seed = value,
            "Sampler" => g.sampler = value,
            "Schedule type" if !g.sampler.is_empty() => g.sampler = format!("{} ({value})", g.sampler),
            "Model" => g.model = value,
            "Model hash" if g.model.is_empty() => g.model = value,
            "Steps" => g.steps = value,
            "CFG scale" => g.guidance = value,
            "Size" => g.size = value,
            "Version" if value.starts_with('f') => g.tool = "Stable Diffusion WebUI Forge".into(),
            _ => {}
        }
    }
    Some(g)
}

/// ComfyUI "prompt" (the executed node graph): checkpoint, sampler settings and the texts wired to the sampler.
fn comfyui(prompt: &Value) -> Option<Generation> {
    let nodes = prompt.as_object()?;
    let class = |n: &Value| n.get("class_type").and_then(Value::as_str).unwrap_or("").to_string();
    let inputs = |n: &Value| n.get("inputs").cloned().unwrap_or(Value::Null);
    if !nodes.values().any(|n| n.get("class_type").is_some()) {
        return None;
    }
    let mut g = Generation { tool: "ComfyUI".into(), ..Default::default() };
    let text_of = |link: Option<&Value>| -> String {
        // A link is [node id, output index]; follow it to a text encoder (one hop through conditioning nodes).
        let mut node = link.and_then(|l| l.get(0)).and_then(|id| nodes.get(&id.to_string().trim_matches('"').to_string()));
        for _ in 0..4 {
            let Some(n) = node else { break };
            let i = inputs(n);
            if let Some(t) = i.get("text").and_then(Value::as_str).or_else(|| i.get("text_g").and_then(Value::as_str)) {
                return t.trim().to_string();
            }
            node = i
                .get("conditioning")
                .or_else(|| i.get("conditioning_1"))
                .and_then(|l| l.get(0))
                .and_then(|id| nodes.get(&id.to_string().trim_matches('"').to_string()));
        }
        String::new()
    };
    let mut sampler_found = false;
    for n in nodes.values() {
        let c = class(n);
        let i = inputs(n);
        let s = |k: &str| match i.get(k) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(v)) => v.to_string(),
            _ => String::new(),
        };
        if c.contains("CheckpointLoader") || c == "UNETLoader" || c.contains("ModelLoader") {
            if g.model.is_empty() {
                g.model = [s("ckpt_name"), s("unet_name"), s("model_name")].into_iter().find(|m| !m.is_empty()).unwrap_or_default();
            }
        } else if (c.starts_with("KSampler") || c.contains("Sampler") && i.get("positive").is_some()) && !sampler_found {
            sampler_found = true;
            g.seed = [s("seed"), s("noise_seed")].into_iter().find(|v| !v.is_empty()).unwrap_or_default();
            g.sampler = [s("sampler_name"), s("scheduler")].into_iter().filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" / ");
            g.steps = s("steps");
            g.guidance = s("cfg");
            g.prompt = text_of(i.get("positive"));
            g.negative_prompt = text_of(i.get("negative"));
        }
    }
    if g.prompt.is_empty() {
        g.prompt = nodes
            .values()
            .filter(|n| class(n).starts_with("CLIPTextEncode"))
            .find_map(|n| inputs(n).get("text").and_then(Value::as_str).map(|t| t.trim().to_string()))
            .unwrap_or_default();
    }
    Some(g)
}

/// Generator settings from PNG text chunks (keyword, text). Returns `None` when no known generator wrote them.
pub fn png_generation(text: &[(String, String)]) -> Option<Generation> {
    let get = |key: &str| text.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let json = |key: &str| get(key).and_then(|v| serde_json::from_str::<Value>(v.trim()).ok()).filter(Value::is_object);
    if let Some(p) = get("parameters") {
        if let Some(g) = webui_parameters(p) {
            return Some(g);
        }
        if let Some(v) = json("parameters") {
            let tool = if get("fooocus_scheme").is_some() || v.get("Fooocus V2 Expansion").is_some() {
                "Fooocus"
            } else if v.get("sui_image_params").is_some() {
                "SwarmUI"
            } else {
                "Stable Diffusion"
            };
            let mut g = Generation { tool: tool.into(), ..Default::default() };
            g.fill_from_json(&v);
            return Some(g);
        }
    }
    if let Some(g) = json("prompt").as_ref().and_then(comfyui) {
        return Some(g);
    }
    if get("workflow").is_some_and(|w| w.contains("\"nodes\"")) {
        return Some(Generation { tool: "ComfyUI".into(), ..Default::default() });
    }
    if get("Software").is_some_and(|s| s.contains("NovelAI")) {
        let mut g = Generation { tool: "NovelAI".into(), ..Default::default() };
        if let Some(c) = json("Comment") {
            g.fill_from_json(&c);
        }
        if g.prompt.is_empty() {
            g.prompt = get("Description").unwrap_or_default().trim().to_string();
        }
        g.model = get("Source").unwrap_or_default().trim().to_string();
        return Some(g);
    }
    for key in ["invokeai_metadata", "sd-metadata"] {
        if let Some(v) = json(key) {
            let mut g = Generation { tool: "InvokeAI".into(), ..Default::default() };
            g.fill_from_json(&v);
            if g.prompt.is_empty() {
                // sd-metadata: {"image": {"prompt": [{"prompt": "…"}]}}
                g.prompt = v.pointer("/image/prompt/0/prompt").and_then(Value::as_str).unwrap_or_default().to_string();
            }
            return Some(g);
        }
    }
    if let Some(dream) = get("Dream") {
        // InvokeAI 2: "\"prompt\" -s 50 -S 42 -A k_lms"
        let mut g = Generation { tool: "InvokeAI".into(), ..Default::default() };
        let mut parts = dream.split('"');
        g.prompt = parts.nth(1).unwrap_or_default().to_string();
        let args: Vec<&str> = dream.rsplit('"').next().unwrap_or_default().split_whitespace().collect();
        for w in args.windows(2) {
            match w[0] {
                "-S" => g.seed = w[1].into(),
                "-A" => g.sampler = w[1].into(),
                "-s" => g.steps = w[1].into(),
                "-C" => g.guidance = w[1].into(),
                _ => {}
            }
        }
        return Some(g);
    }
    let software = get("Software").unwrap_or_default();
    if let Some(tool) = known_ai_tool(software) {
        // Midjourney and others: the prompt is in "Description".
        return Some(Generation { tool: tool.into(), prompt: get("Description").unwrap_or_default().trim().to_string(), ..Default::default() });
    }
    None
}

/// Generator text written into EXIF/XMP comments of JPEG and WebP files (Stable Diffusion WebUI, NovelAI).
pub fn comment_generation(comment: &str) -> Option<Generation> {
    if let Some(g) = webui_parameters(comment) {
        return Some(g);
    }
    let v: Value = serde_json::from_str(comment.trim()).ok().filter(Value::is_object)?;
    let mut g = Generation::default();
    g.fill_from_json(&v);
    (!g.prompt.is_empty() && (!g.seed.is_empty() || !g.sampler.is_empty())).then(|| Generation { tool: "Stable Diffusion".into(), ..g })
}

/// Generative tools recognised by name in Software/CreatorTool/program fields (whole words, case-insensitive).
pub fn known_ai_tool(name: &str) -> Option<&'static str> {
    const TOOLS: &[(&str, &str)] = &[
        ("novelai", "NovelAI"),
        ("midjourney", "Midjourney"),
        ("stable diffusion", "Stable Diffusion"),
        ("stablediffusion", "Stable Diffusion"),
        ("comfyui", "ComfyUI"),
        ("automatic1111", "Stable Diffusion WebUI"),
        ("invokeai", "InvokeAI"),
        ("fooocus", "Fooocus"),
        ("swarmui", "SwarmUI"),
        ("dall-e", "DALL·E"),
        ("dall·e", "DALL·E"),
        ("dalle", "DALL·E"),
        ("adobe firefly", "Adobe Firefly"),
        ("imagen", "Imagen"),
        ("leonardo.ai", "Leonardo.Ai"),
        ("ideogram", "Ideogram"),
        ("draw things", "Draw Things"),
        ("diffusionbee", "DiffusionBee"),
        ("bing image creator", "Bing Image Creator"),
        ("nightcafe", "NightCafe"),
    ];
    let lower = name.to_lowercase();
    TOOLS.iter().find(|(needle, _)| {
        lower.match_indices(needle).any(|(i, m)| {
            let before = lower[..i].chars().next_back();
            let after = lower[i + m.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    }).map(|(_, tool)| *tool)
}

/// Editors and raw developers recognised in EXIF Software / XMP CreatorTool.
pub fn known_editor(name: &str) -> bool {
    const EDITORS: &[&str] = &[
        "photoshop", "lightroom", "gimp", "affinity", "pixelmator", "snapseed", "capture one", "darktable", "rawtherapee",
        "paint.net", "photopea", "luminar", "canva", "picsart", "acdsee", "photoscape", "krita",
    ];
    let lower = name.to_lowercase();
    EDITORS.iter().any(|e| lower.contains(e))
}

/// The EXIF fields that matter for provenance.
#[derive(Default)]
pub struct Exif {
    pub make: String,
    pub model: String,
    pub software: String,
    pub artist: String,
    pub date_original: String,
    pub description: String,
    pub comment: String,
    /// Exposure time, aperture, ISO or focal length is present (written by capture devices).
    pub exposure: bool,
}

pub fn exif(bytes: &[u8]) -> Option<Exif> {
    use exif::{In, Tag, Value as V};
    let data = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(std::io::Cursor::new(bytes))).ok()?;
    let ascii = |tag| match data.get_field(tag, In::PRIMARY).map(|f| &f.value) {
        Some(V::Ascii(parts)) => parts
            .iter()
            .map(|p| String::from_utf8_lossy(p).trim_end_matches('\0').trim().to_string())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    };
    let mut date = ascii(Tag::DateTimeOriginal);
    if date.len() >= 10 && date.as_bytes()[4] == b':' && date.as_bytes()[7] == b':' {
        date.replace_range(4..5, "-");
        date.replace_range(7..8, "-");
    }
    let comment = match data.get_field(Tag::UserComment, In::PRIMARY).map(|f| &f.value) {
        Some(V::Undefined(b, _)) => user_comment(b),
        _ => String::new(),
    };
    let comment = if comment.is_empty() {
        // XPComment (Windows): UTF-16LE bytes.
        match data.get_field(Tag(exif::Context::Tiff, 0x9c9c), In::PRIMARY).map(|f| &f.value) {
            Some(V::Byte(b)) | Some(V::Undefined(b, _)) => {
                let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                String::from_utf16_lossy(&units).trim_end_matches('\0').trim().to_string()
            }
            _ => String::new(),
        }
    } else {
        comment
    };
    Some(Exif {
        make: ascii(Tag::Make),
        model: ascii(Tag::Model),
        software: ascii(Tag::Software),
        artist: ascii(Tag::Artist),
        date_original: date,
        description: ascii(Tag::ImageDescription),
        comment,
        exposure: [Tag::ExposureTime, Tag::FNumber, Tag::PhotographicSensitivity, Tag::FocalLength]
            .iter()
            .any(|&t| data.get_field(t, In::PRIMARY).is_some()),
    })
}

/// EXIF UserComment: an 8-byte character code, then the text. "UNICODE" is UTF-16 in either byte order.
fn user_comment(b: &[u8]) -> String {
    if b.len() < 8 {
        return String::new();
    }
    let (code, text) = b.split_at(8);
    let s = if code.starts_with(b"UNICODE") {
        let big = text.first() == Some(&0) && text.get(1).is_some_and(|&c| c != 0);
        let units: Vec<u16> =
            text.as_chunks::<2>().0.iter().map(|c| if big { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) }).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(text).into_owned()
    };
    s.trim_end_matches('\0').trim().to_string()
}

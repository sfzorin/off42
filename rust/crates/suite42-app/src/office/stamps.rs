use super::json_string;
use super::Result;
use marks42::seal::{self, SealSpec};
use marks42::signature::{self, Pen, SignatureForm};
use marks42::{InkColor, SeededRandom};
use serde_json::{json, Value};

fn ink_color(name: &str) -> Result<InkColor> {
    InkColor::ALL
        .into_iter()
        .find(|c| format!("{c:?}").eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| format!("Unknown ink: {name}"))
}

fn parse_seed(text: &str) -> Result<u64> {
    text.trim()
        .parse()
        .map_err(|_| format!("Invalid seed: {text}"))
}

/// Signature forms, pens and inks as JSON (raw values match the macOS apps).
pub fn signature_options() -> String {
    json_string(&json!({
        "forms": SignatureForm::ALL.iter().map(|f| json!({"value": f.raw_value(), "title": f.title()})).collect::<Vec<_>>(),
        "pens": Pen::ALL.iter().map(|p| json!({"value": p.raw_value(), "title": p.title()})).collect::<Vec<_>>(),
        "inks": InkColor::ALL.iter().map(|c| json!({"value": format!("{c:?}").to_lowercase(), "title": c.title()})).collect::<Vec<_>>(),
    }))
}

/// `count` signature designs for a form, drawn from `seed` (the host supplies randomness, e.g. Web Crypto).
/// Design seeds are returned as decimal strings because they exceed JavaScript's safe integers.
pub fn signature_designs(count: usize, form: u8, seed: &str) -> Result<String> {
    let form = SignatureForm::from_raw_value(form).ok_or("Unknown signature form")?;
    let mut rng = SeededRandom::new(parse_seed(seed)?);
    let designs: Vec<String> = signature::design_seeds_with(count.clamp(1, 12), form, &mut rng)
        .into_iter()
        .map(|d| d.to_string())
        .collect();
    serde_json::to_string(&designs).map_err(|e| e.to_string())
}

/// A handwritten signature as a transparent PNG.
pub fn signature_png(
    name: &str,
    design: &str,
    impression: &str,
    ink: &str,
    pen: u8,
    pixel_height: f64,
) -> Result<Vec<u8>> {
    if name.trim().is_empty() {
        return Err("Enter a name.".into());
    }
    let pen = Pen::from_raw_value(pen).ok_or("Unknown pen")?;
    let height = pixel_height.clamp(20.0, signature::MAXIMUM_PIXEL_HEIGHT);
    let image = signature::render(
        name,
        parse_seed(design)?,
        parse_seed(impression)?,
        ink_color(ink)?.pen(),
        pen,
        height,
    )
    .ok_or("This name cannot be drawn as a signature.")?;
    marks42::png(&image)
}

/// Stamp templates as JSON: `[{id, title, category, round, ink, fields: [{key, label, example, multiline, date}]}]`.
/// marks42 has template titles in English, Russian and Turkish; other languages get English. Categories and field
/// labels are English (the desktop apps translate them in their own string tables).
pub fn stamp_templates(language: &str) -> String {
    let index = match language.split(['-', '_']).next().unwrap_or("") {
        "ru" => 1,
        "tr" => 2,
        _ => 0,
    };
    let templates: Vec<Value> = seal::templates()
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.titles[index],
                "category": t.category.title(),
                "round": t.is_round(),
                "ink": format!("{:?}", t.ink).to_lowercase(),
                "fields": t.fields().iter().map(|f| json!({
                    "key": f.key,
                    "label": f.label,
                    "example": f.example,
                    "multiline": f.multiline,
                    "date": f.label.starts_with("Date"),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json_string(&Value::Array(templates))
}

/// A stamp impression as a transparent PNG. `values` is a JSON object of field texts; missing fields use the
/// template's examples. Date fields must be supplied by the host (the browser knows the local date).
pub fn stamp_png(
    template: &str,
    values: &str,
    ink: &str,
    impression: &str,
    pixel_scale: f64,
) -> Result<Vec<u8>> {
    let t = seal::named(template).ok_or_else(|| format!("Unknown stamp template: {template}"))?;
    let values: std::collections::HashMap<String, String> =
        serde_json::from_str(values).map_err(|e| e.to_string())?;
    // An empty date field means "today" to the core, which reads the system clock; wasm32-unknown-unknown has
    // none, so the browser must pass the date itself.
    if cfg!(target_arch = "wasm32") {
        for field in t.fields().iter().filter(|f| f.label.starts_with("Date")) {
            let given = values.get(field.key).map(String::as_str);
            if given.unwrap_or(field.example).trim().is_empty()
                && given != Some(" ")
                && field.example != " "
            {
                return Err(format!("Enter a value for “{}”.", field.label));
            }
        }
    }
    let ink = if ink.trim().is_empty() {
        t.ink
    } else {
        ink_color(ink)?
    };
    let spec = SealSpec {
        template_id: t.id.into(),
        values,
        ink: ink.stamp_pad(),
        design_seed: 42,
    };
    let image = seal::render(&spec, parse_seed(impression)?, pixel_scale.clamp(0.25, 4.0))
        .ok_or("Could not draw this stamp.")?;
    marks42::png(&image)
}

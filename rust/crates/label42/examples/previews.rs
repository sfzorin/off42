//! Renders every template (and its variants on sample stocks) to PNG: `cargo run -p label42 --example previews -- OUT_DIR`.
//! With `PALETTE=id` each template is also recoloured with that palette (`*-palette.png`).
use label42::templates::{self, Placement};

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "previews".into());
    std::fs::create_dir_all(&dir).unwrap();
    let stocks: Vec<String> = std::env::args().skip(2).collect();
    for lang in ["ru", "en"] {
        for info in templates::templates(lang) {
            let doc = templates::template(info.id, lang, None).unwrap();
            let png = label42::output::label_png(&doc, 0, 200.0).unwrap();
            std::fs::write(format!("{dir}/{}-{lang}.png", info.id), png).unwrap();
            if let Some(p) = std::env::var("PALETTE").ok().and_then(|id| label42::palettes::find(&id)) {
                let mut recoloured = doc.clone();
                label42::palettes::apply(&mut recoloured, p, true);
                let png = label42::output::label_png(&recoloured, 0, 200.0).unwrap();
                std::fs::write(format!("{dir}/{}-{lang}-palette.png", info.id), png).unwrap();
            }
            if lang != "ru" {
                continue;
            }
            for stock in &stocks {
                let size = stock.split_once('x').and_then(|(w, h)| Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?)));
                let placement = if let Some((w, h)) = size {
                    Placement { width: Some(w), height: Some(h), ..Placement::default() }
                } else {
                    Placement { stock: Some(stock.clone()), ..Placement::default() }
                };
                for v in templates::variants(info.id, lang, &placement).unwrap() {
                    let png = label42::output::label_png(&v.document, 0, 200.0).unwrap();
                    std::fs::write(format!("{dir}/{}-{}-{}.png", info.id, stock, v.id), png).unwrap();
                }
            }
        }
    }
}

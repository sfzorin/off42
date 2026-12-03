//! How many catalogue sizes each template has a passing layout for.
use label42::showcase::Class;
use label42::templates::{self, Placement};

fn main() {
    let mut sizes: Vec<(f64, f64, label42::Shape, String)> = vec![];
    for s in label42::Stock::catalog().unwrap() {
        if !sizes.iter().any(|(w, h, sh, _)| (*w - s.width).abs() < 0.3 && (*h - s.height).abs() < 0.3 && *sh == s.shape) {
            sizes.push((s.width, s.height, s.shape, s.id.clone()));
        }
    }
    println!("{} distinct sizes", sizes.len());
    for info in templates::templates("ru") {
        let mut fails: Vec<String> = vec![];
        let mut per_class = std::collections::BTreeMap::new();
        for (w, h, sh, id) in &sizes {
            let v = templates::variants(info.id, "ru", &Placement { stock: Some(id.clone()), ..Placement::default() }).unwrap();
            let c = format!("{:?}", Class::of(*w, *h, *sh));
            let e = per_class.entry(c).or_insert((0, 0));
            e.1 += 1;
            if v.is_empty() {
                fails.push(format!("{w}x{h}{}", if *sh == label42::Shape::Rectangle { "" } else { "o" }));
            } else {
                e.0 += 1;
            }
        }
        println!("{:12} {:?} fails: {}", info.id, per_class, fails.join(" "));
    }
}

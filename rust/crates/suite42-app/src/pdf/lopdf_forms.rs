//! Text-only view of invoked Form XObjects for lopdf, whose page extractor ignores Do.
use lopdf::{
    content::{Content, Operation},
    dictionary, Dictionary, Document, Error, Object, ObjectId, Stream,
};
use std::collections::HashMap;

const MAX_STREAM_BYTES: usize = 16 * 1024 * 1024;
const MAX_OPERATIONS: usize = 200_000;
const MAX_INVOCATIONS: usize = 4096;

fn limit() -> Error {
    Error::Syntax("PDF Form text extraction exceeds limits".into())
}

fn foreign_form<'a>(doc: &'a Document, object: &'a Object) -> Option<(ObjectId, &'a Stream)> {
    let (id, object) = doc.dereference(object).ok()?;
    let stream = object.as_stream().ok()?;
    if stream.dict.get(b"Subtype").ok()?.as_name().ok()? != b"Form" {
        return None;
    }
    if stream.dict.get(b"Off42OCR").and_then(Object::as_bool).ok() == Some(true)
        && stream
            .dict
            .get(b"Off42OCRVersion")
            .and_then(Object::as_i64)
            .ok()
            == Some(1)
    {
        return None;
    }
    Some((id?, stream))
}

#[derive(Default)]
struct TextView {
    operations: Vec<Operation>,
    fonts: Dictionary,
    // Resource objects live in the original, immutable PDF throughout the walk.
    aliases: HashMap<*const Object, usize>,
    last_font: Option<usize>,
    visited_bytes: usize,
    visited_ops: usize,
    invocations: usize,
}

impl TextView {
    fn font(
        &mut self,
        doc: &Document,
        resources: &Dictionary,
        name: &[u8],
    ) -> lopdf::Result<Option<usize>> {
        let Some(font) = doc
            .get_dict_in_dict(resources, b"Font")
            .ok()
            .and_then(|fonts| fonts.get(name).ok())
        else {
            return Ok(None);
        };
        let key = std::ptr::from_ref(font);
        if let Some(&alias) = self.aliases.get(&key) {
            return Ok(Some(alias));
        }
        let alias = self.aliases.len();
        if alias >= 256 {
            return Err(limit());
        }
        self.fonts.set(format!("F{alias}"), font.clone());
        self.aliases.insert(key, alias);
        Ok(Some(alias))
    }

    fn collect(
        &mut self,
        doc: &Document,
        resources: &Dictionary,
        data: &[u8],
        ancestors: &mut Vec<ObjectId>,
        mut font: Option<usize>,
    ) -> lopdf::Result<()> {
        self.visited_bytes += data.len();
        if self.visited_bytes > MAX_STREAM_BYTES {
            return Err(limit());
        }
        let content = Content::decode(data)?;
        self.visited_ops += content.operations.len();
        if self.visited_ops > MAX_OPERATIONS {
            return Err(limit());
        }
        let mut saved_fonts = Vec::new();
        for op in content.operations {
            match (op.operator.as_str(), op.operands.as_slice()) {
                ("Do", [Object::Name(name)]) => {
                    let Some((id, form)) = doc
                        .get_dict_in_dict(resources, b"XObject")
                        .ok()
                        .and_then(|objects| objects.get(name).ok())
                        .and_then(|o| foreign_form(doc, o))
                    else {
                        continue;
                    };
                    if ancestors.contains(&id) {
                        return Err(Error::ReferenceCycle(id));
                    }
                    self.invocations += 1;
                    if ancestors.len() >= 32 || self.invocations > MAX_INVOCATIONS {
                        return Err(limit());
                    }
                    // Older forms omit /Resources and use the caller's dictionary.
                    let local = if form.dict.has(b"Resources") {
                        doc.get_dict_in_dict(&form.dict, b"Resources")?
                    } else {
                        resources
                    };
                    let bytes =
                        form.get_plain_content_with_limit(MAX_STREAM_BYTES - self.visited_bytes)?;
                    ancestors.push(id);
                    self.collect(doc, local, &bytes, ancestors, font)?;
                    ancestors.pop();
                }
                ("q", _) => saved_fonts.push(font),
                ("Q", _) => font = saved_fonts.pop().flatten(),
                ("Tf", [Object::Name(name), _]) => font = self.font(doc, resources, name)?,
                ("Tj" | "TJ" | "'" | "\"", _) if !ancestors.is_empty() => {
                    let Some(alias) = font else { continue };
                    if self.last_font != font {
                        self.operations.push(Operation::new(
                            "Tf",
                            vec![format!("F{alias}").into(), 1.into()],
                        ));
                        self.last_font = font;
                    }
                    self.operations.push(op);
                }
                ("ET" | "T*", _) if !ancestors.is_empty() => self.operations.push(op),
                _ => (),
            }
        }
        Ok(())
    }
}

/// Only called when normal page text and the separate off42 OCR layer are both empty.
pub(super) fn extract(doc: &mut Document, page: ObjectId, number: u32) -> lopdf::Result<String> {
    let (direct, ids) = doc.get_page_resources(page)?;
    let Some(resources) =
        direct.or_else(|| ids.first().and_then(|id| doc.get_dictionary(*id).ok()))
    else {
        return Ok(String::new());
    };
    let has_forms = doc
        .get_dict_in_dict(resources, b"XObject")
        .is_ok_and(|objects| {
            objects
                .iter()
                .any(|(_, value)| foreign_form(doc, value).is_some())
        });
    if !has_forms {
        return Ok(String::new());
    }
    let content = doc.get_page_content_with_limit(page, MAX_STREAM_BYTES)?;
    let mut view = TextView::default();
    view.collect(doc, resources, &content, &mut Vec::new(), None)?;
    if view.last_font.is_none() {
        return Ok(String::new());
    }
    let bytes = Content {
        operations: view.operations,
    }
    .encode()?;
    if bytes.len() > MAX_STREAM_BYTES {
        return Err(limit());
    }

    // Run lopdf's standard string/font/CMap extraction in the source document so all font
    // references resolve. Restore the original page even if decoding fails; no PDF is serialized.
    let highest_id = doc
        .objects
        .last_key_value()
        .map_or(doc.max_id, |(&(id, _), _)| doc.max_id.max(id));
    let stream = (highest_id.checked_add(1).ok_or_else(limit)?, 0);
    let synthetic = dictionary! { "Type"=>"Page", "Contents"=>stream, "Resources"=>dictionary!{"Font"=>view.fonts} };
    let original = std::mem::replace(doc.get_object_mut(page)?, synthetic.into());
    doc.objects
        .insert(stream, Stream::new(dictionary! {}, bytes).into());
    let result = doc.extract_text_with_limit(&[number], MAX_STREAM_BYTES);
    doc.objects.remove(&stream);
    doc.objects.insert(page, original);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(doc: &mut Document, resources: Option<Dictionary>, operators: &[u8]) -> ObjectId {
        let mut dict = dictionary! {"Type"=>"XObject","Subtype"=>"Form","BBox"=>vec![0.into(),0.into(),200.into(),200.into()]};
        if let Some(resources) = resources {
            dict.set("Resources", resources);
        }
        doc.add_object(Stream::new(dict, operators.to_vec()))
    }

    fn page(doc: &mut Document, resources: Dictionary, operators: &[u8]) -> ObjectId {
        let parent = doc.new_object_id();
        let content = doc.add_object(Stream::new(dictionary! {}, operators.to_vec()));
        let page =
            doc.add_object(dictionary! {"Type"=>"Page","Parent"=>parent,"Contents"=>content});
        doc.objects.insert(parent, dictionary!{"Type"=>"Pages","Kids"=>vec![page.into()],"Count"=>1,"Resources"=>resources}.into());
        let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>parent});
        doc.trailer.set("Root", root);
        page
    }

    #[test]
    fn follows_painted_nested_forms_in_order_with_scoped_fonts_and_repeated_calls() {
        let mut doc = Document::new();
        let font = |encoding: &str| dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>encoding};
        let shared = form(&mut doc, None, b"BT /F 12 Tf <80> Tj ET");
        let outer_fonts = dictionary! {"Font"=>dictionary!{"F"=>font("MacRomanEncoding")}, "XObject"=>dictionary!{"Shared"=>shared}};
        let outer = form(
            &mut doc,
            Some(outer_fonts),
            b"/Shared Do BT /F 12 Tf (last) Tj ET",
        );
        let unused = form(&mut doc, None, b"BT /F 12 Tf (unused) Tj ET");
        let image = doc.add_object(Stream::new(
            dictionary! {"Type"=>"XObject","Subtype"=>"Image","Filter"=>"DCTDecode"},
            vec![],
        ));
        let resources = dictionary! {"Font"=>dictionary!{"F"=>font("WinAnsiEncoding")},
        "XObject"=>dictionary!{"Outer"=>outer,"Shared"=>shared,"Unused"=>unused,"Photo"=>image}};
        let page = page(
            &mut doc,
            resources,
            b"/Shared Do /Photo Do /Outer Do /Shared Do",
        );
        let original = doc.get_dictionary(page).unwrap().clone();
        let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        // A damaged trailer may underestimate the largest live object number.
        doc.max_id = root.0 - 1;
        assert_eq!(
            extract(&mut doc, page, 1).unwrap().trim_end(),
            "€\nÄ\nlast\n€"
        );
        assert_eq!(&original, doc.get_dictionary(page).unwrap());
        assert_eq!(
            doc.catalog()
                .unwrap()
                .get(b"Type")
                .unwrap()
                .as_name()
                .unwrap(),
            b"Catalog"
        );
    }

    #[test]
    fn rejects_a_recursive_invocation_but_ignores_an_unpainted_cycle() {
        let mut doc = Document::new();
        let id = form(&mut doc, None, b"/Self Do");
        let resources = dictionary! {"XObject"=>dictionary!{"Self"=>id}};
        let page = page(&mut doc, resources, b"");
        assert_eq!(extract(&mut doc, page, 1).unwrap(), "");
        let content = doc.get_page_contents(page)[0];
        doc.get_object_mut(content)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .set_plain_content(b"/Self Do".to_vec());
        assert!(matches!(
            extract(&mut doc, page, 1),
            Err(Error::ReferenceCycle(_))
        ));
    }
}

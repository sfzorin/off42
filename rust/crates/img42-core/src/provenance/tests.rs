//! Provenance fixtures. The C2PA files in tests/fixtures/provenance were signed with the official C2PA SDK
//! (`c2pa` 0.92.5, `rust_native_crypto`) for 24×16 pictures made by the generator, using a throwaway test CA
//! ("OFF42 Test Root CA") and leaf certificates for "Example Imaging AI" (ES256/ES384/ES512 on P-256/384/521, PS256
//! on RSA-2048), without a time-stamp authority. They cover v1 and v2 claims, JPEG/PNG/WebP/TIFF containers, an AI
//! creation, a signed camera capture, an AI edit of that capture (one parent ingredient) and a manifest store split
//! over two JPEG APP11 segments. All other fixtures are built here.
use super::*;
use std::io::Cursor;

const AI_JPEG: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-es256.jpg");
const AI_PNG: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-es256.png");
const AI_WEBP_PS256: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-ps256.webp");
const AI_JPEG_V1_PS256: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-v1-ps256.jpg");
const AI_PNG_ES384: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-es384.png");
const AI_JPEG_ES512: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-es512.jpg");
const AI_TIFF: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-es256.tif");
/// A 70 KB custom assertion makes the manifest store span two APP11 segments.
const AI_JPEG_MULTISEGMENT: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-multisegment.jpg");
const CAPTURE_JPEG: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-capture-es256.jpg");
const AI_EDIT_JPEG: &[u8] = include_bytes!("../../tests/fixtures/provenance/c2pa-ai-edit-es256.jpg");

/// Signature checks exist only with the `c2pa-verify` feature; without it intact files are "unverified".
fn intact() -> SignatureStatus {
    if cfg!(feature = "c2pa-verify") { SignatureStatus::Valid } else { SignatureStatus::Unverified }
}

fn field<'a>(p: &'a Provenance, key: &str) -> Option<&'a str> {
    p.fields.iter().find(|f| f.key == key).map(|f| f.value.as_str())
}

fn picture(format: image::ImageFormat) -> Vec<u8> {
    let img = image::RgbImage::from_fn(8, 8, |x, y| image::Rgb([(x * 30) as u8, (y * 30) as u8, 90]));
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img).write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// A JPEG with the given marker segments right after SOI.
fn jpeg_with(segments: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let base = picture(image::ImageFormat::Jpeg);
    let mut out = base[..2].to_vec();
    for (marker, data) in segments {
        out.extend([0xff, *marker]);
        out.extend(((data.len() + 2) as u16).to_be_bytes());
        out.extend(data);
    }
    out.extend(&base[2..]);
    out
}

/// A PNG with the given chunks right after IHDR.
fn png_with(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let base = picture(image::ImageFormat::Png);
    let mut out = base[..33].to_vec();
    for (kind, data) in chunks {
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(*kind);
        out.extend(data);
        let mut crc = crc32fast::Hasher::new();
        crc.update(*kind);
        crc.update(data);
        out.extend(crc.finalize().to_be_bytes());
    }
    out.extend(&base[33..]);
    out
}

fn text_chunk(keyword: &str, text: &str) -> Vec<u8> {
    [keyword.as_bytes(), &[0], text.as_bytes()].concat()
}

fn itxt_chunk(keyword: &str, text: &str) -> Vec<u8> {
    [keyword.as_bytes(), &[0, 0, 0, 0, 0], text.as_bytes()].concat()
}

fn ztxt_chunk(keyword: &str, text: &str) -> Vec<u8> {
    use std::io::Write;
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(text.as_bytes()).unwrap();
    [keyword.as_bytes(), &[0, 0], &z.finish().unwrap()].concat()
}

fn xmp_app1(packet: &str) -> (u8, Vec<u8>) {
    (0xe1, [b"http://ns.adobe.com/xap/1.0/\0".as_slice(), packet.as_bytes()].concat())
}

/// EXIF APP1 with the given fields.
fn exif_app1(fields: &[exif::Field]) -> (u8, Vec<u8>) {
    let mut writer = exif::experimental::Writer::new();
    for f in fields {
        writer.push_field(f);
    }
    let mut tiff = Cursor::new(Vec::new());
    writer.write(&mut tiff, false).unwrap();
    (0xe1, [b"Exif\0\0".as_slice(), &tiff.into_inner()].concat())
}

fn ascii(tag: exif::Tag, value: &str) -> exif::Field {
    exif::Field { tag, ifd_num: exif::In::PRIMARY, value: exif::Value::Ascii(vec![value.as_bytes().to_vec()]) }
}

fn rational(tag: exif::Tag, num: u32, denom: u32) -> exif::Field {
    exif::Field { tag, ifd_num: exif::In::PRIMARY, value: exif::Value::Rational(vec![exif::Rational { num, denom }]) }
}

fn camera_fields() -> Vec<exif::Field> {
    vec![
        ascii(exif::Tag::Make, "Canon"),
        ascii(exif::Tag::Model, "Canon EOS R6"),
        ascii(exif::Tag::DateTimeOriginal, "2026:05:01 09:30:00"),
        rational(exif::Tag::ExposureTime, 1, 250),
        rational(exif::Tag::FNumber, 28, 10),
    ]
}

fn xmp_packet(body: &str) -> String {
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">{body}</rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>"
    )
}

/// Flips one bit `back` bytes before the end of a JPEG's entropy-coded data (outside every C2PA exclusion).
fn tamper_jpeg_pixels(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let sos = containers::find(&out, &[0xff, 0xda]).unwrap();
    let at = out.len() - 6;
    assert!(at > sos + 20 && out[at] != 0xff);
    out[at] ^= 0x01;
    out
}

fn replace(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let at = containers::find(bytes, from).unwrap();
    let mut out = bytes.to_vec();
    out[at..at + to.len()].copy_from_slice(to);
    out
}

#[test]
fn c2pa_ai_generated_jpeg_is_read_and_verified() {
    let p = provenance(AI_JPEG);
    assert_eq!(p.verdict, Verdict::AiGenerated);
    assert_eq!(p.source, VerdictSource::C2pa);
    assert_eq!(p.digital_source_type, "trainedAlgorithmicMedia");
    assert_eq!(p.signature, intact(), "{}", p.signature_detail);
    assert_eq!(p.generator, "Example Imaging AI 2.1");
    assert_eq!(p.organisation, "Example Imaging AI");
    assert_eq!(p.signer, "Example Imaging AI Signer");
    assert_eq!(p.issuer, "OFF42 Test Root");
    assert_eq!(p.model, "ExampleDiffusion 3.0");
    assert_eq!(p.when, "2026-11-30T10:00:00Z");
    assert_eq!(p.title, "Lighthouse at dusk");
    assert_eq!(p.ingredients, 0);
    assert_eq!(
        p.actions,
        vec![ProvenanceAction {
            action: "c2pa.created".into(),
            digital_source_type: "trainedAlgorithmicMedia".into(),
            software_agent: "ExampleDiffusion 3.0".into(),
            when: "2026-11-30T10:00:00Z".into(),
            description: String::new(),
        }]
    );
    assert_eq!(field(&p, "c2pa.algorithm"), Some("ES256"));
    assert_eq!(field(&p, "c2pa.claim_version"), Some("2"));
    assert!(field(&p, "c2pa.status").unwrap().starts_with(if cfg!(feature = "c2pa-verify") { "Valid" } else { "Not verified" }));
}

#[test]
fn c2pa_ai_generated_in_other_containers_and_algorithms_is_verified() {
    for (bytes, alg, signer) in [
        (AI_PNG, "ES256", "Example Imaging AI Signer"),
        (AI_WEBP_PS256, "PS256", "Example Imaging AI RSA Signer"),
        (AI_JPEG_V1_PS256, "PS256", "Example Imaging AI RSA Signer"),
        (AI_PNG_ES384, "ES384", "Example Imaging AI ES384 Signer"),
        (AI_JPEG_ES512, "ES512", "Example Imaging AI ES512 Signer"),
        (AI_TIFF, "ES256", "Example Imaging AI Signer"),
        (AI_JPEG_MULTISEGMENT, "ES256", "Example Imaging AI Signer"),
    ] {
        let p = provenance(bytes);
        assert_eq!((p.verdict, p.source), (Verdict::AiGenerated, VerdictSource::C2pa), "{alg} {signer}");
        assert_eq!(p.signature, intact(), "{alg}: {}", p.signature_detail);
        assert_eq!(p.signer, signer);
        assert_eq!(p.model, "ExampleDiffusion 3.0");
        assert_eq!(field(&p, "c2pa.algorithm"), Some(alg));
    }
    assert_eq!(field(&provenance(AI_JPEG_V1_PS256), "c2pa.claim_version"), Some("1"));
    assert_eq!(AI_JPEG_MULTISEGMENT.windows(2).filter(|w| w == &[0xff, 0xeb]).count(), 2);
}

#[test]
fn c2pa_capture_and_ai_edit_with_ingredient() {
    let capture = provenance(CAPTURE_JPEG);
    assert_eq!((capture.verdict, capture.source), (Verdict::CameraCapture, VerdictSource::C2pa));
    assert_eq!(capture.digital_source_type, "digitalCapture");
    assert_eq!(capture.signature, intact());
    assert_eq!(capture.model, "Example Camera Firmware 1.0");

    let edit = provenance(AI_EDIT_JPEG);
    assert_eq!((edit.verdict, edit.source), (Verdict::AiEdited, VerdictSource::C2pa));
    assert_eq!(edit.signature, intact(), "{}", edit.signature_detail);
    assert_eq!(edit.ingredients, 1);
    assert_eq!(edit.model, "Example Generative Fill 5");
    assert_eq!(edit.title, "Harbour (edited)");
    let actions: Vec<_> = edit.actions.iter().map(|a| a.action.as_str()).collect();
    assert_eq!(actions, ["c2pa.opened", "c2pa.edited"]);
    assert_eq!(edit.actions[1].description, "Generative fill");
    assert_eq!(field(&edit, "c2pa.ingredient"), Some("Harbour (parentOf)"));
}

#[test]
fn tampered_pixels_fail_the_content_hash() {
    let p = provenance(&tamper_jpeg_pixels(AI_JPEG));
    assert_eq!(p.signature, SignatureStatus::Invalid);
    assert!(p.signature_detail.contains("content hash mismatch"), "{}", p.signature_detail);
    // The AI declaration is still reported, flagged by the invalid status.
    assert_eq!(p.verdict, Verdict::AiGenerated);
    assert!(field(&p, "c2pa.status").unwrap().starts_with("Invalid"));

    // PNG: one bit of compressed pixel data.
    let mut png = AI_PNG.to_vec();
    let idat = containers::find(&png, b"IDAT").unwrap();
    png[idat + 10] ^= 0x01;
    assert_eq!(provenance(&png).signature, SignatureStatus::Invalid);

    // A signed capture that was altered no longer counts as a capture.
    let p = provenance(&tamper_jpeg_pixels(CAPTURE_JPEG));
    assert_eq!((p.signature, p.verdict), (SignatureStatus::Invalid, Verdict::Unknown));
}

#[test]
fn tampered_credentials_are_invalid() {
    // An assertion edited after signing no longer matches the claim's hash for it.
    let p = provenance(&replace(AI_JPEG, b"ExampleDiffusion", b"ExampleDiffusioN"));
    assert_eq!(p.signature, SignatureStatus::Invalid);
    assert!(p.signature_detail.contains("c2pa.actions"), "{}", p.signature_detail);

    // The claim itself (its title) is covered only by the signature.
    let p = provenance(&replace(AI_JPEG, b"Lighthouse at dusk", b"Lighthouse at dawn"));
    if cfg!(feature = "c2pa-verify") {
        assert_eq!(p.signature, SignatureStatus::Invalid);
        assert!(p.signature_detail.contains("signature does not match"), "{}", p.signature_detail);
    } else {
        assert_eq!(p.signature, SignatureStatus::Unverified);
    }
    assert_eq!(p.title, "Lighthouse at dawn");
}

#[test]
fn iptc_digital_source_type_without_c2pa() {
    // Attribute form in JPEG XMP, with IIM credit in Photoshop resources.
    let packet = xmp_packet(
        "<rdf:Description rdf:about=\"\" xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" \
         xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\" \
         Iptc4xmpExt:DigitalSourceType=\"http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia\" \
         xmp:CreatorTool=\"Example Image Model\" xmp:CreateDate=\"2026-10-02T08:00:00Z\" photoshop:Credit=\"Made with Example AI\"/>",
    );
    let iim = [&[0x1c, 0x02, 0x6e, 0x00, 0x0a][..], b"Example AI"].concat();
    let resources = [b"Photoshop 3.0\0".as_slice(), b"8BIM", &[0x04, 0x04, 0, 0], &(iim.len() as u32).to_be_bytes(), &iim].concat();
    let p = provenance(&jpeg_with(&[xmp_app1(&packet), (0xed, resources)]));
    assert_eq!((p.verdict, p.source), (Verdict::AiGenerated, VerdictSource::Iptc));
    assert_eq!(p.digital_source_type, "trainedAlgorithmicMedia");
    assert_eq!(p.signature, SignatureStatus::None);
    assert_eq!(p.generator, "Example Image Model");
    assert_eq!(p.organisation, "Made with Example AI");
    assert_eq!(p.when, "2026-10-02T08:00:00Z");
    assert_eq!(field(&p, "xmp.Iptc4xmpExt:DigitalSourceType"), Some("trainedAlgorithmicMedia"));
    assert_eq!(field(&p, "iptc.credit"), Some("Example AI"));

    // Element form with rdf:resource and the IPTC AI properties, in a PNG iTXt packet.
    let packet = xmp_packet(
        "<rdf:Description rdf:about=\"\" xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\">\
         <Iptc4xmpExt:DigitalSourceType rdf:resource=\"http://cv.iptc.org/newscodes/digitalsourcetype/compositeWithTrainedAlgorithmicMedia\"/>\
         <Iptc4xmpExt:AISystemUsed>Example Model XL</Iptc4xmpExt:AISystemUsed>\
         <Iptc4xmpExt:AIPromptInformation>a red kite over hills</Iptc4xmpExt:AIPromptInformation></rdf:Description>",
    );
    let p = provenance(&png_with(&[(b"iTXt", itxt_chunk("XML:com.adobe.xmp", &packet))]));
    assert_eq!((p.verdict, p.source), (Verdict::CompositeWithAi, VerdictSource::Iptc));
    assert_eq!(p.model, "Example Model XL");
    assert_eq!(p.prompt, "a red kite over hills");

    // A declared capture is a capture; a non-AI synthetic type is reported but decides nothing.
    let capture = xmp_packet(
        "<rdf:Description xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" \
         Iptc4xmpExt:DigitalSourceType=\"http://cv.iptc.org/newscodes/digitalsourcetype/digitalCapture\"/>",
    );
    assert_eq!(provenance(&jpeg_with(&[xmp_app1(&capture)])).verdict, Verdict::CameraCapture);
    let algorithmic = capture.replace("digitalCapture", "algorithmicMedia");
    let p = provenance(&jpeg_with(&[xmp_app1(&algorithmic)]));
    assert_eq!((p.verdict, p.digital_source_type.as_str()), (Verdict::Unknown, "algorithmicMedia"));
}

#[test]
fn stable_diffusion_png_parameters() {
    let parameters = "a lighthouse at dusk, oil painting, \"dramatic\" sky\n\
        Negative prompt: blurry, lowres\n\
        Steps: 30, Sampler: DPM++ 2M, Schedule type: Karras, CFG scale: 7, Seed: 1234567890, Size: 512x768, \
        Model hash: 6ce0161689, Model: v1-5-pruned-emaonly, Lora hashes: \"detail: 1a2b, style: 3c4d\", Version: v1.10.1";
    let p = provenance(&png_with(&[(b"tEXt", text_chunk("parameters", parameters))]));
    assert_eq!((p.verdict, p.source), (Verdict::AiGenerated, VerdictSource::PngText));
    assert_eq!(p.signature, SignatureStatus::None);
    assert_eq!(p.generator, "Stable Diffusion WebUI");
    assert_eq!(p.prompt, "a lighthouse at dusk, oil painting, \"dramatic\" sky");
    assert_eq!(p.negative_prompt, "blurry, lowres");
    assert_eq!(p.seed, "1234567890");
    assert_eq!(p.sampler, "DPM++ 2M (Karras)");
    assert_eq!(p.model, "v1-5-pruned-emaonly");
    assert_eq!(field(&p, "gen.steps"), Some("30"));
    assert_eq!(field(&p, "gen.size"), Some("512x768"));
    assert!(field(&p, "png.parameters").unwrap().starts_with("a lighthouse"));

    // The same text compressed (zTXt) and as an EXIF UserComment in a JPEG (WebUI's JPEG/WebP output).
    assert_eq!(provenance(&png_with(&[(b"zTXt", ztxt_chunk("parameters", parameters))])).seed, "1234567890");
    let comment: Vec<u8> = b"UNICODE\0".iter().copied().chain(parameters.encode_utf16().flat_map(u16::to_be_bytes)).collect();
    let user_comment = exif::Field { tag: exif::Tag::UserComment, ifd_num: exif::In::PRIMARY, value: exif::Value::Undefined(comment, 0) };
    let p = provenance(&jpeg_with(&[exif_app1(&[user_comment])]));
    assert_eq!((p.verdict, p.source), (Verdict::AiGenerated, VerdictSource::Exif));
    assert_eq!((p.seed.as_str(), p.model.as_str()), ("1234567890", "v1-5-pruned-emaonly"));
}

#[test]
fn comfyui_and_novelai_png_text() {
    let graph = r#"{
        "4": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "sd_xl_base_1.0.safetensors"}},
        "6": {"class_type": "CLIPTextEncode", "inputs": {"text": "a fox in snow", "clip": ["4", 1]}},
        "7": {"class_type": "CLIPTextEncode", "inputs": {"text": "watermark", "clip": ["4", 1]}},
        "3": {"class_type": "KSampler", "inputs": {"seed": 42, "steps": 25, "cfg": 6.5, "sampler_name": "euler",
              "scheduler": "normal", "model": ["4", 0], "positive": ["6", 0], "negative": ["7", 0]}}
    }"#;
    let p = provenance(&png_with(&[(b"tEXt", text_chunk("prompt", graph)), (b"tEXt", text_chunk("workflow", "{\"nodes\": []}"))]));
    assert_eq!((p.verdict, p.source), (Verdict::AiGenerated, VerdictSource::PngText));
    assert_eq!(p.generator, "ComfyUI");
    assert_eq!((p.prompt.as_str(), p.negative_prompt.as_str()), ("a fox in snow", "watermark"));
    assert_eq!((p.seed.as_str(), p.sampler.as_str()), ("42", "euler / normal"));
    assert_eq!(p.model, "sd_xl_base_1.0.safetensors");
    assert!(field(&p, "png.prompt").unwrap().starts_with("ComfyUI node graph"));

    let comment = r#"{"prompt": "1girl, library", "steps": 28, "scale": 5.0, "seed": 987, "sampler": "k_euler_ancestral", "uc": "lowres"}"#;
    let p = provenance(&png_with(&[
        (b"tEXt", text_chunk("Software", "NovelAI")),
        (b"tEXt", text_chunk("Source", "NovelAI Diffusion V4 F6C8E9A2")),
        (b"tEXt", text_chunk("Comment", comment)),
    ]));
    assert_eq!((p.verdict, p.generator.as_str()), (Verdict::AiGenerated, "NovelAI"));
    assert_eq!((p.prompt.as_str(), p.negative_prompt.as_str(), p.seed.as_str()), ("1girl, library", "lowres", "987"));
    assert_eq!(p.model, "NovelAI Diffusion V4 F6C8E9A2");

    // Ordinary PNG text is not a generator marker.
    let p = provenance(&png_with(&[(b"tEXt", text_chunk("Software", "Example Paint 2")), (b"tEXt", text_chunk("Description", "holiday"))]));
    assert_eq!((p.verdict, p.source), (Verdict::Unknown, VerdictSource::None));
}

#[test]
fn camera_exif_is_weak_evidence_and_never_overrides_ai() {
    // Make + model + exposure data and nothing else: camera capture from EXIF.
    let p = provenance(&jpeg_with(&[exif_app1(&camera_fields())]));
    assert_eq!((p.verdict, p.source), (Verdict::CameraCapture, VerdictSource::Exif));
    assert_eq!(p.when, "2026-05-01 09:30:00");
    assert_eq!(p.signature, SignatureStatus::None);
    assert_eq!(field(&p, "exif.model"), Some("Canon EOS R6"));

    // Make and model alone (no capture data) decide nothing.
    let p = provenance(&jpeg_with(&[exif_app1(&camera_fields()[..2])]));
    assert_eq!(p.verdict, Verdict::Unknown);

    // Saved by an editor: edited.
    let mut fields = camera_fields();
    fields.push(ascii(exif::Tag::Software, "Adobe Photoshop 26.0 (Macintosh)"));
    assert_eq!(provenance(&jpeg_with(&[exif_app1(&fields)])).verdict, Verdict::Edited);

    // Any AI marker wins over camera EXIF.
    let packet = xmp_packet(
        "<rdf:Description xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" \
         Iptc4xmpExt:DigitalSourceType=\"http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia\"/>",
    );
    let p = provenance(&jpeg_with(&[exif_app1(&camera_fields()), xmp_app1(&packet)]));
    assert_eq!((p.verdict, p.source), (Verdict::AiGenerated, VerdictSource::Iptc));
    let mut fields = camera_fields();
    fields.push(ascii(exif::Tag::Software, "Midjourney"));
    let p = provenance(&jpeg_with(&[exif_app1(&fields)]));
    assert_eq!((p.verdict, p.source, p.generator.as_str()), (Verdict::AiGenerated, VerdictSource::Exif, "Midjourney"));
}

#[test]
fn no_metadata_is_unknown() {
    for bytes in [picture(image::ImageFormat::Png), picture(image::ImageFormat::Jpeg), picture(image::ImageFormat::WebP), vec![], b"not an image".to_vec()] {
        let p = provenance(&bytes);
        assert_eq!(p, Provenance::default());
        assert_eq!((p.verdict.code(), p.source.code(), p.signature.code()), ("unknown", "none", "none"));
    }
}

#[test]
fn truncated_and_corrupt_credentials_do_not_panic() {
    for bytes in [AI_JPEG, AI_PNG, AI_WEBP_PS256, AI_EDIT_JPEG] {
        for cut in (0..bytes.len()).step_by(97) {
            let _ = provenance(&bytes[..cut]);
        }
        let mut corrupt = bytes.to_vec();
        for i in (40..corrupt.len()).step_by(53) {
            corrupt[i] = corrupt[i].wrapping_mul(31).wrapping_add(7);
            let _ = provenance(&corrupt);
        }
    }
}

#[test]
fn known_tool_names_match_whole_words() {
    assert_eq!(metadata::known_ai_tool("Imagen 3"), Some("Imagen"));
    assert_eq!(metadata::known_ai_tool("Imagenomic Portraiture"), None);
    assert_eq!(metadata::known_ai_tool("DALL·E 3"), Some("DALL·E"));
    assert_eq!(metadata::known_ai_tool("Adobe Photoshop 26.0"), None);
}

// Saving through the engine carries the provenance forward (carry.rs).

fn has_c2pa(bytes: &[u8]) -> bool {
    containers::scan(bytes).c2pa.is_some()
}

/// Opens, inverts every colour (a real pixel edit, one Undo step) and saves as `format`.
fn edit_and_save(bytes: &[u8], format: &str) -> Vec<u8> {
    let mut doc = crate::ImageDocument::open_raster_bytes(bytes).unwrap();
    let mut pixels = doc.pixels().to_vec();
    for p in pixels.as_chunks_mut::<4>().0 {
        for c in &mut p[..3] {
            *c = 255 - *c;
        }
    }
    doc.replace_rgba(doc.width(), doc.height(), pixels).unwrap();
    assert!(doc.is_dirty());
    let (out, _) = doc.save_snapshot_format(format).unwrap();
    assert_eq!(crate::ImageDocument::open_raster_bytes(&out).unwrap().width(), doc.width(), "{format} decodes");
    out
}

fn resave(bytes: &[u8], format: &str) -> Vec<u8> {
    let doc = crate::ImageDocument::open_raster_bytes(bytes).unwrap();
    doc.save_snapshot_format(format).unwrap().0
}

fn format_of(bytes: &[u8]) -> &'static str {
    containers::scan(bytes).format
}

#[test]
fn edited_ai_picture_stays_ai_after_saving() {
    for source in [AI_JPEG, AI_PNG, AI_WEBP_PS256] {
        for format in ["jpeg", "png", "webp"] {
            let out = edit_and_save(source, format);
            assert_eq!(format_of(&out), format);
            assert!(!has_c2pa(&out), "a manifest that no longer matches the pixels is not copied");
            let p = provenance(&out);
            assert_eq!((p.verdict, p.source), (Verdict::CompositeWithAi, VerdictSource::Iptc), "{} → {format}", format_of(source));
            assert_eq!(p.digital_source_type, "compositeWithTrainedAlgorithmicMedia");
            assert_eq!(p.generator, "Example Imaging AI 2.1");
            assert_eq!(p.organisation, "Example Imaging AI");
            assert_eq!(p.model, "ExampleDiffusion 3.0");
            assert_eq!(p.title, "Lighthouse at dusk");
            assert_eq!(p.when, "2026-11-30T10:00:00Z");
            assert_eq!(p.signature, SignatureStatus::None);
            assert!(field(&p, "xmp.xmpMM:History").is_none_or(|h| h.contains(EDITOR_AGENT)));
            let xmp = containers::scan(&out).xmp.concat();
            assert!(xmp.contains("<stEvt:softwareAgent>Example Imaging AI 2.1</stEvt:softwareAgent>"), "{xmp}");
            assert!(xmp.contains("<stEvt:softwareAgent>OFF42 IMG42</stEvt:softwareAgent>"));
            // Saving the saved file again after another edit keeps the label.
            let again = provenance(&edit_and_save(&out, "png"));
            assert_eq!((again.verdict, again.generator.as_str()), (Verdict::CompositeWithAi, "Example Imaging AI 2.1"));
        }
    }
    // An AI edit of a signed capture: still AI after another edit.
    let p = provenance(&edit_and_save(AI_EDIT_JPEG, "jpeg"));
    assert_eq!((p.verdict, p.source), (Verdict::CompositeWithAi, VerdictSource::Iptc));
}

#[test]
fn unchanged_resave_keeps_valid_credentials() {
    for (source, format) in [(AI_JPEG, "jpeg"), (AI_PNG, "png"), (AI_WEBP_PS256, "webp"), (CAPTURE_JPEG, "jpeg")] {
        let out = resave(source, format);
        assert_eq!(out, source, "{format}: the opened bytes, metadata included");
        let p = provenance(&out);
        assert_eq!((p.source, p.signature), (VerdictSource::C2pa, intact()), "{}", p.signature_detail);
    }
    // An edit that is undone is not an edit.
    let mut doc = crate::ImageDocument::open_raster_bytes(AI_JPEG).unwrap();
    doc.blur_region(0, 0, 8, 8, 3.0).unwrap();
    doc.undo();
    assert_eq!(doc.save_snapshot_format("jpeg").unwrap().0, AI_JPEG);

    // A conversion with unchanged pixels keeps "generated by AI" (as IPTC; the credentials cannot follow).
    for (source, format) in [(AI_JPEG, "png"), (AI_PNG, "webp"), (AI_WEBP_PS256, "jpeg")] {
        let out = resave(source, format);
        assert!(!has_c2pa(&out));
        let p = provenance(&out);
        assert_eq!((p.verdict, p.source), (Verdict::AiGenerated, VerdictSource::Iptc), "→ {format}");
        assert_eq!((p.digital_source_type.as_str(), p.generator.as_str()), ("trainedAlgorithmicMedia", "Example Imaging AI 2.1"));
    }
    // A converted signed capture keeps its declared source type; an edited one does not claim it any more.
    let p = provenance(&resave(CAPTURE_JPEG, "png"));
    assert_eq!((p.verdict, p.source), (Verdict::CameraCapture, VerdictSource::Iptc));
    let p = provenance(&edit_and_save(CAPTURE_JPEG, "png"));
    assert!(p.verdict != Verdict::CameraCapture && !p.verdict.is_ai(), "{:?}", p.verdict);

    // The host-encoder entry point: unchanged + same container returns the source; TIFF output carries nothing.
    let host_png = picture(image::ImageFormat::Png);
    assert_eq!(carry_provenance(AI_PNG, &host_png, false).unwrap(), AI_PNG);
    let carried = carry_provenance(AI_PNG, &host_png, true).unwrap();
    assert_eq!(provenance(&carried).verdict, Verdict::CompositeWithAi);
    let tiff = picture(image::ImageFormat::Tiff);
    assert_eq!(carry_provenance(AI_PNG, &tiff, true).unwrap(), tiff);
    assert_eq!(carry_provenance(&host_png, &picture(image::ImageFormat::Jpeg), true).unwrap(), picture(image::ImageFormat::Jpeg));
}

#[test]
fn stable_diffusion_text_survives_saving() {
    let parameters = "a lighthouse at dusk, <oil> & \"ink\"\nNegative prompt: blurry\n\
        Steps: 30, Sampler: Euler a, CFG scale: 7, Seed: 42, Size: 8x8, Model: sd_xl_base_1.0";
    let workflow = "{\"3\":{\"class_type\":\"KSampler\"}}";
    let source = png_with(&[(b"tEXt", text_chunk("parameters", parameters)), (b"tEXt", text_chunk("workflow", workflow))]);

    // PNG → PNG after an edit: the generator text stays word for word, the XMP adds the composite declaration.
    let out = edit_and_save(&source, "png");
    let text = containers::scan(&out).text;
    assert!(text.iter().any(|(k, v)| k == "parameters" && v == parameters), "{text:?}");
    assert!(text.iter().any(|(k, v)| k == "workflow" && v == workflow));
    let p = provenance(&out);
    assert_eq!((p.verdict, p.source), (Verdict::CompositeWithAi, VerdictSource::Iptc));
    assert_eq!((p.generator.as_str(), p.seed.as_str()), ("Stable Diffusion WebUI", "42"));

    // PNG → JPEG / WebP: the prompt and model go into XMP.
    for format in ["jpeg", "webp"] {
        let out = edit_and_save(&source, format);
        let p = provenance(&out);
        assert_eq!((p.verdict, p.source), (Verdict::CompositeWithAi, VerdictSource::Iptc), "{format}");
        assert_eq!(p.prompt, "a lighthouse at dusk, <oil> & \"ink\"");
        assert_eq!(field(&p, "xmp.Iptc4xmpExt:AIPromptInformation"), Some(p.prompt.as_str()));
        assert_eq!((p.generator.as_str(), p.model.as_str()), ("Stable Diffusion WebUI", "sd_xl_base_1.0"));
    }
    // Unchanged PNG re-save: the same file.
    assert_eq!(resave(&source, "png"), source);

    // A huge prompt full of characters that need escaping still fits one JPEG APP1 segment (clipped, not failed).
    let huge = format!("{}\nSteps: 30, Seed: 7", "&<\"x\">".repeat(20_000));
    let source = png_with(&[(b"tEXt", text_chunk("parameters", &huge)), (b"iTXt", itxt_chunk("Title", &"é&".repeat(9_000)))]);
    let p = provenance(&edit_and_save(&source, "jpeg"));
    assert_eq!((p.verdict, p.source), (Verdict::CompositeWithAi, VerdictSource::Iptc));
    assert!(p.prompt.starts_with("&<\"x\">&<") && p.prompt.len() < huge.len());
}

#[test]
fn camera_exif_saving_is_unchanged() {
    let photo = jpeg_with(&[exif_app1(&camera_fields())]);
    for format in ["jpeg", "png", "webp"] {
        let mut doc = crate::ImageDocument::open_raster_bytes(&photo).unwrap();
        doc.blur_region(0, 0, 4, 4, 2.0).unwrap();
        let (carried, _) = doc.save_snapshot_format(format).unwrap();
        let (plain, _) = doc.save_snapshot_format_without_provenance(format, 90).unwrap();
        assert_eq!(carried, plain, "EXIF-only files are encoded as before");
        assert!(containers::scan(&carried).xmp.is_empty());
        let p = provenance(&carried);
        assert_eq!((p.verdict, p.source), (Verdict::CameraCapture, VerdictSource::Exif), "{format}");
    }
    // Unchanged EXIF-only photo: re-encoded as before (the opened bytes are kept only for provenance metadata).
    let doc = crate::ImageDocument::open_raster_bytes(&photo).unwrap();
    assert_eq!(doc.save_snapshot_format("jpeg").unwrap().0, doc.save_snapshot_format_without_provenance("jpeg", 90).unwrap().0);
}

#[test]
fn location_stripping_keeps_and_full_removal_reports_provenance() {
    let gps = exif::Field {
        tag: exif::Tag::GPSLatitude,
        ifd_num: exif::In::PRIMARY,
        value: exif::Value::Rational(vec![exif::Rational { num: 52, denom: 1 }; 3]),
    };
    let packet = xmp_packet(
        "<rdf:Description rdf:about=\"\" xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" \
         xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:exif=\"http://ns.adobe.com/exif/1.0/\" \
         Iptc4xmpExt:DigitalSourceType=\"http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia\" \
         xmp:CreatorTool=\"Example Image Model\" exif:GPSLatitude=\"52,0.0N\"/>",
    );
    let mut fields = camera_fields();
    fields.push(gps);
    let photo = jpeg_with(&[exif_app1(&fields), xmp_app1(&packet)]);
    let (clean, removed) = crate::strip_location(&photo).unwrap();
    assert!(removed);
    assert!(!containers::scan(&clean).xmp.concat().contains("GPS"));
    assert!(!crate::photo_metadata(&clean).unwrap().has_location());
    let p = provenance(&clean);
    assert_eq!((p.verdict, p.source, p.generator.as_str()), (Verdict::AiGenerated, VerdictSource::Iptc, "Example Image Model"));

    // C2PA without a location is left alone by location stripping.
    assert_eq!(crate::strip_location(AI_JPEG).unwrap(), (AI_JPEG.to_vec(), false));

    // Full removal takes the provenance with it, and says so.
    for source in [AI_JPEG, AI_PNG, AI_WEBP_PS256, &clean] {
        let r = remove_metadata(source).unwrap();
        assert!(r.removed && r.provenance_removed && r.ai_label_removed);
        assert_eq!(provenance(&r.bytes).verdict, Verdict::Unknown);
        assert!(!has_c2pa(&r.bytes) && containers::scan(&r.bytes).xmp.is_empty());
        let before = crate::ImageDocument::open_raster_bytes(source).unwrap();
        let after = crate::ImageDocument::open_raster_bytes(&r.bytes).unwrap();
        assert_eq!(before.pixels(), after.pixels(), "pixels are not re-encoded");
    }
    let plain = picture(image::ImageFormat::Png);
    assert_eq!(remove_metadata(&plain).unwrap(), MetadataRemoval { bytes: plain.clone(), ..Default::default() });
    let camera = remove_metadata(&jpeg_with(&[exif_app1(&camera_fields())])).unwrap();
    assert!(camera.removed && camera.provenance_removed && !camera.ai_label_removed);

    // The orientation survives so the picture does not turn.
    let rotated = exif::Field { tag: exif::Tag::Orientation, ifd_num: exif::In::PRIMARY, value: exif::Value::Short(vec![6]) };
    let mut fields = camera_fields();
    fields.push(rotated);
    let source = jpeg_with(&[exif_app1(&fields)]);
    let r = remove_metadata(&source).unwrap();
    let exif = exif::Reader::new().read_from_container(&mut Cursor::new(&r.bytes)).unwrap();
    assert_eq!(exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)), Some(6));
    assert!(exif.get_field(exif::Tag::Make, exif::In::PRIMARY).is_none());
    assert_eq!(crate::ImageDocument::open_raster_bytes(&r.bytes).unwrap().width(), 8, "rotated 8×8 stays decodable");
    assert!(remove_metadata(b"nope").is_err());
}

//! Image provenance for the web Images editor: whether a picture declares that it was made or changed with
//! generative AI (C2PA Content Credentials with signature and hash checks, IPTC/XMP digital source type, generator
//! text in PNG chunks and EXIF comments). Returns JSON (`img42_core::Provenance::to_json`); never fails.
//! Invisible pixel watermarks (SynthID and the like) are not detected; no metadata gives `"verdict": "unknown"`.

/// Reads the provenance of an encoded image. JSON keys are listed at `img42_core::Provenance::to_json`.
pub fn image_provenance(bytes: &[u8]) -> String {
    img42_core::provenance(bytes).to_json()
}

/// "Remove hidden data" for JPEG, PNG and WebP (see `img42_core::remove_metadata`): the bytes and whether anything,
/// the provenance and an AI label were removed.
pub fn image_remove_metadata(bytes: &[u8]) -> crate::Result<img42_core::MetadataRemoval> {
    img42_core::remove_metadata(bytes).map_err(|e| e.to_string())
}

/// Carries `source`'s provenance into `output`, a new encoding made outside the engine (canvas `toBlob` and the like);
/// `imgSave` already does this. See `img42_core::carry_provenance`.
pub fn image_carry_provenance(source: &[u8], output: &[u8], edited: bool) -> crate::Result<Vec<u8>> {
    img42_core::carry_provenance(source, output, edited).map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
mod js {
    use wasm_bindgen::prelude::*;

    /// `imageProvenance(bytes) → JSON string`.
    #[wasm_bindgen(js_name = imageProvenance)]
    pub fn image_provenance(bytes: &[u8]) -> String { super::image_provenance(bytes) }

    /// The result of `imageRemoveMetadata`.
    #[wasm_bindgen(js_name = ImageMetadataRemoval)]
    pub struct MetadataRemoval(img42_core::MetadataRemoval);

    #[wasm_bindgen(js_class = ImageMetadataRemoval)]
    impl MetadataRemoval {
        /// The picture without metadata.
        #[wasm_bindgen(getter)]
        pub fn bytes(&self) -> Vec<u8> { self.0.bytes.clone() }
        #[wasm_bindgen(getter)]
        pub fn removed(&self) -> bool { self.0.removed }
        /// The file carried provenance and no longer does.
        #[wasm_bindgen(getter, js_name = provenanceRemoved)]
        pub fn provenance_removed(&self) -> bool { self.0.provenance_removed }
        /// The file declared AI generation or editing and no longer does: tell the user.
        #[wasm_bindgen(getter, js_name = aiLabelRemoved)]
        pub fn ai_label_removed(&self) -> bool { self.0.ai_label_removed }
    }

    /// `imageRemoveMetadata(bytes) → ImageMetadataRemoval`; throws for other formats or damaged files.
    #[wasm_bindgen(js_name = imageRemoveMetadata)]
    pub fn image_remove_metadata(bytes: &[u8]) -> Result<MetadataRemoval, JsError> {
        super::image_remove_metadata(bytes).map(MetadataRemoval).map_err(|e| JsError::new(&e))
    }

    /// `imageCarryProvenance(source, output, edited) → Uint8Array`.
    #[wasm_bindgen(js_name = imageCarryProvenance)]
    pub fn image_carry_provenance(source: &[u8], output: &[u8], edited: bool) -> Result<Vec<u8>, JsError> {
        super::image_carry_provenance(source, output, edited).map_err(|e| JsError::new(&e))
    }
}

#[cfg(test)]
mod tests {
    const AI_PNG: &[u8] = include_bytes!("../../img42-core/tests/fixtures/provenance/c2pa-ai-es256.png");

    #[test]
    fn provenance_json() {
        let v: serde_json::Value = serde_json::from_str(&super::image_provenance(AI_PNG)).unwrap();
        assert_eq!(v["verdict"], "ai_generated");
        assert_eq!(v["source"], "c2pa");
        assert_eq!(v["signature"], "valid", "{}", v["signatureDetail"]);
        assert_eq!(v["digitalSourceType"], "trainedAlgorithmicMedia");
        assert_eq!(v["organisation"], "Example Imaging AI");
        assert_eq!(v["actions"][0]["softwareAgent"], "ExampleDiffusion 3.0");
        assert!(v["fields"].as_array().unwrap().iter().any(|f| f["key"] == "c2pa.algorithm" && f["value"] == "ES256"));

        let none: serde_json::Value = serde_json::from_str(&super::image_provenance(b"")).unwrap();
        assert_eq!((none["verdict"].as_str(), none["signature"].as_str()), (Some("unknown"), Some("none")));
    }

    #[test]
    fn saving_keeps_the_ai_label() {
        let id = crate::image::image_open(AI_PNG).unwrap();
        let unchanged = crate::image::image_save(id, "png", 90, false).unwrap();
        assert_eq!(unchanged, AI_PNG, "an unchanged re-save keeps the Content Credentials");
        let converted = crate::image::image_save(id, "jpeg", 90, false).unwrap();
        let v: serde_json::Value = serde_json::from_str(&super::image_provenance(&converted)).unwrap();
        assert_eq!((v["source"].as_str(), v["generator"].as_str()), (Some("iptc"), Some("Example Imaging AI 2.1")));
        assert_eq!(v["verdict"], "ai_generated", "pixels unchanged: still generated, not a composite");
        crate::image::image_close(id);

        let r = super::image_remove_metadata(&converted).unwrap();
        assert!(r.provenance_removed && r.ai_label_removed);
        let carried = super::image_carry_provenance(AI_PNG, &r.bytes, true).unwrap();
        let v: serde_json::Value = serde_json::from_str(&super::image_provenance(&carried)).unwrap();
        assert_eq!(v["verdict"], "composite_with_ai");
    }
}

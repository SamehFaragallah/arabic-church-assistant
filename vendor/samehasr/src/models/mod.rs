pub mod cohere;
pub mod search;
pub mod fastconformer;

use std::path::Path;
use std::sync::Arc;

use crate::gguf::Gguf;

/// A loaded model of any supported family.
pub enum Model {
    /// encoder + RNN-T head, streaming (Nemotron streaming, FastConformer transducers)
    Rnnt(fastconformer::FastConformer),
    /// encoder + Transformer decoder (Cohere Transcribe 2 and its fine-tunes)
    Aed(cohere::Cohere),
}

pub fn load(path: &Path) -> Result<(Arc<Gguf>, Model), String> {
    let g = Gguf::open(path)?;
    let m = match g.arch() {
        "nemotron" => Model::Rnnt(fastconformer::FastConformer::load(&g)?),
        "cohere-transcribe-v2" | "cohere_transcribe_v2" => Model::Aed(cohere::Cohere::load(&g)?),
        a => return Err(format!("{}: model family '{a}' is not supported yet", path.display())),
    };
    Ok((g, m))
}

//! The model as the engine sees it, so that tests can put a stand-in in its place (the old `test/engine_faults.py`
//! replaced `samehasr.SamehTranscriber` with a FakeModel the same way): [`Asr`] is a loaded model, [`ModelLoader`]
//! loads one. The real ones: [`model::Model`](crate::model::Model) and [`GgufLoader`].
use std::path::PathBuf;

use crate::model::{Device, Logger, Model};
use crate::rules::Decoder;

/// What `status` says about the model (engine.py's `device`, `where`, `gpu`, `model`, `test`).
#[derive(Clone, Debug, Default)]
pub struct AsrInfo {
    /// "gpu", "cpu" (or "cloud" for a live service)
    pub device: String,
    pub place: String,
    pub gpu: String,
    pub label: String,
    /// the 3-second test, in seconds
    pub test: Option<f64>,
}

/// A loaded model: decodes one sentence at a time.
pub trait Asr: Decoder + Send {
    fn info(&self) -> AsrInfo;
    /// The lines to listen out for and how strongly (model::Model::set_decoding).
    fn set_decoding(&mut self, beam: usize, phrases: &[String], boost: Option<f64>);
    /// Whether a song's lines are among them.
    fn set_sung(&mut self, _sung: bool) {}
}

/// Loads the model. `available`: its file is on this computer (else the state is `no-model`).
pub trait ModelLoader: Send + Sync {
    fn available(&self) -> bool;
    fn load(&self, device: Device, threads: Option<usize>, log: Logger) -> Result<Box<dyn Asr>, String>;
}

impl Asr for Model {
    fn info(&self) -> AsrInfo {
        AsrInfo { device: self.device.into(), place: self.describe(), gpu: self.gpu_name.clone(), label: self.label.into(), test: Some(self.test_s) }
    }
    fn set_decoding(&mut self, beam: usize, phrases: &[String], boost: Option<f64>) {
        Model::set_decoding(self, beam, phrases, boost)
    }
    fn set_sung(&mut self, sung: bool) {
        Model::set_sung(self, sung)
    }
}

/// Sameh's AI Speech Model from its .gguf file.
pub struct GgufLoader(pub PathBuf);

impl ModelLoader for GgufLoader {
    fn available(&self) -> bool {
        self.0.is_file()
    }
    fn load(&self, device: Device, threads: Option<usize>, log: Logger) -> Result<Box<dyn Asr>, String> {
        Model::load(&self.0, device, threads, log).map(|m| Box::new(m) as Box<dyn Asr>)
    }
}

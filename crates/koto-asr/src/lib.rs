//! Local ONNX speech-to-text pipeline for Koto.

mod download;
mod engine;
mod models;
mod pipeline;
mod worker;

pub use download::{DownloadManager, DownloadStatus};
pub use engine::{
    CohereNanoEngine, LoadedEngine, NemotronEngine, ParakeetEouEngine, ParakeetTdtEngine,
    SpeechEngine, WhisperTurboEngine, load_engine,
};
pub use models::{
    AsrSettings, DetectedModelKind, ExecutionMode, ModelDescriptor, ModelId, delete_model,
    detect_model_kind, format_bytes, installed_size_bytes, is_model_installed,
    is_silero_vad_installed, koto_data_dir, model_dir_for, models_root_dir, silero_vad_path,
};
pub use worker::{AsrController, EngineLoadState, TranscriptSnapshot, UtteranceRecord};

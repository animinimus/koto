use koto_asr::{AsrController, DownloadStatus, EngineLoadState, ExecutionMode, ModelId};
use rune::Waker;

use super::KotoState;

impl KotoState {
    /// Starts the local ONNX speech recognition controller (skipped headlessly).
    pub fn start_asr(&mut self, waker: Waker) {
        if self.asr.is_none()
            && let Some(audio) = &self.audio
        {
            let controller = AsrController::start(audio.clone());
            controller.set_notify_callback(move || waker());
            self.asr_settings = controller.settings();
            self.asr_snap = controller.transcript_snapshot();
            self.asr_download = controller.download_status();
            self.asr = Some(controller);
        }
    }

    pub fn select_asr_model(&mut self, model_id: ModelId) {
        self.asr_delete_error = None;
        self.asr_settings.active_model = model_id;
        if let Some(asr) = &self.asr {
            asr.select_model(model_id);
        }
    }

    pub fn set_asr_execution_mode(&mut self, mode: ExecutionMode) {
        self.asr_settings.execution_mode = mode;
        if let Some(asr) = &self.asr {
            asr.set_execution_mode(mode);
        }
    }

    pub fn set_asr_live_preview(&mut self, enabled: bool) {
        self.asr_settings.live_preview = enabled;
        if let Some(asr) = &self.asr {
            asr.set_live_preview(enabled);
        }
    }

    pub fn set_custom_model_dir(&mut self, dir: Option<String>) {
        let cleaned = dir
            .map(|s| s.trim().trim_matches('"').to_string())
            .filter(|s| !s.is_empty());
        if cleaned.is_some() {
            self.asr_settings.active_model = ModelId::CustomLocal;
        }
        self.asr_settings.custom_model_dir = cleaned.clone();
        if let Some(asr) = &self.asr {
            asr.set_custom_model_dir(cleaned);
        }
    }

    pub fn clear_custom_model_dir(&mut self) {
        let was_custom = self.asr_settings.active_model == ModelId::CustomLocal;
        self.set_custom_model_dir(None);
        if was_custom {
            self.select_asr_model(ModelId::ParakeetRealtime120m);
        }
    }

    pub fn download_asr_model(&mut self, model_id: ModelId) {
        self.asr_delete_error = None;
        if let Some(asr) = &self.asr {
            asr.download_model(model_id);
            self.asr_download = asr.download_status();
        }
    }

    pub fn cancel_asr_download(&mut self) {
        if let Some(asr) = &self.asr {
            asr.cancel_download();
            self.asr_download = asr.download_status();
        }
    }

    pub fn delete_asr_model(&mut self, model_id: ModelId) {
        self.asr_delete_error = None;
        if let Some(asr) = &self.asr
            && let Err(err) = asr.delete_installed_model(model_id)
        {
            self.asr_delete_error = Some((model_id, err));
        }
    }

    pub fn is_asr_busy(&self) -> bool {
        matches!(self.asr_download, DownloadStatus::Running { .. })
            || matches!(self.asr_snap.engine_state, EngineLoadState::Loading(_))
            || self.asr_snap.is_speaking
            || !self.asr_snap.interim_text.is_empty()
    }
}

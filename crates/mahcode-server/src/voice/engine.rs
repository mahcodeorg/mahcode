//! Parakeet through transcribe.cpp, on a thread of its own: one recording at a
//! time, a thread cap that leaves the daemon cores to run on, a time limit, and
//! the model freed when idle. The model file is only ever read.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use tokio::sync::oneshot;
use transcribe_cpp::{
    Backend, CancelToken, Model, ModelOptions, RunOptions, SessionOptions, disable_logging,
};

use super::VoiceError;
use super::audio::{self, SAMPLE_RATE};

/// The model leaves memory after this long without work.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// More did not finish sooner, and cost more processor time.
const MAX_THREADS: usize = 4;
/// Longest piece given to the model at once: its memory and time grow faster
/// than the length (five minutes in one piece peaked at 2.2 GB, in minutes at
/// 1.2 GB), and it has no long-recording mode of its own.
const PIECE: usize = 60 * SAMPLE_RATE;
/// Time allowed: a base, plus this much per second of audio.
const BASE_TIME: Duration = Duration::from_secs(60);

enum Job {
    Run {
        model: PathBuf,
        samples: Vec<f32>,
        cancel: CancelToken,
        reply: oneshot::Sender<Result<String, VoiceError>>,
    },
    Unload,
}

/// The handle to the worker thread.
pub(super) struct Engine(Sender<Job>);

/// Whether this processor has what the build assumes.
pub(super) fn processor_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
            && std::arch::is_x86_feature_detected!("f16c")
            && std::arch::is_x86_feature_detected!("bmi2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        true
    }
}

fn threads() -> i32 {
    let cores = std::thread::available_parallelism().map_or(2, std::num::NonZero::get);
    (cores / 2).clamp(1, MAX_THREADS) as i32
}

fn load(path: &Path, metadata_only: bool) -> Result<Model, transcribe_cpp::Error> {
    let options = ModelOptions {
        backend: Backend::Cpu,
        metadata_only,
        ..ModelOptions::default()
    };
    Model::load_with(path, &options)
}

/// Whether `path` is a Parakeet model this engine reads.
pub(super) fn check(path: &Path) -> bool {
    disable_logging();
    load(path, true).is_ok_and(|model| model.arch() == "parakeet")
}

impl Engine {
    pub(super) fn start() -> std::io::Result<Self> {
        // Its own messages could put transcripts in the log.
        disable_logging();
        let (sender, receiver) = channel();
        std::thread::Builder::new()
            .name("voice".into())
            .spawn(move || work(&receiver))?;
        Ok(Self(sender))
    }

    pub(super) async fn run(
        &self,
        model: PathBuf,
        samples: Vec<f32>,
    ) -> Result<String, VoiceError> {
        let (reply, mut answer) = oneshot::channel();
        let seconds = (samples.len() / SAMPLE_RATE) as u64;
        let cancel = CancelToken::new();
        let job = Job::Run {
            model,
            samples,
            cancel: cancel.clone(),
            reply,
        };
        self.0.send(job).map_err(|_| VoiceError::Failed)?;
        let limit = BASE_TIME + Duration::from_secs(seconds);
        let result = tokio::select! {
            result = &mut answer => result,
            () = tokio::time::sleep(limit) => {
                cancel.cancel();
                answer.await
            }
        };
        result.map_err(|_| VoiceError::Failed)?
    }

    pub(super) fn unload(&self) {
        let _ = self.0.send(Job::Unload);
    }
}

/// Give freed memory back to the system.
fn trim() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: takes no pointers; only releases unused heap pages.
    unsafe {
        libc::malloc_trim(0);
    }
}

fn work(jobs: &Receiver<Job>) {
    let mut loaded: Option<(PathBuf, Model)> = None;
    loop {
        match jobs.recv_timeout(IDLE) {
            Ok(Job::Run {
                model,
                samples,
                cancel,
                reply,
            }) => {
                let result = transcribe(&mut loaded, &model, &samples, &cancel);
                let _ = reply.send(result);
                trim();
            }
            Ok(Job::Unload) | Err(RecvTimeoutError::Timeout) => {
                if loaded.take().is_some() {
                    trim();
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn transcribe(
    loaded: &mut Option<(PathBuf, Model)>,
    path: &Path,
    samples: &[f32],
    cancel: &CancelToken,
) -> Result<String, VoiceError> {
    let failed = |error: transcribe_cpp::Error| {
        tracing::warn!(kind = ?error.kind(), "voice: the speech engine failed");
        VoiceError::Failed
    };
    if loaded.as_ref().is_none_or(|(p, _)| p != path) {
        *loaded = None;
        *loaded = Some((path.to_path_buf(), load(path, false).map_err(failed)?));
    }
    let Some((_, model)) = loaded.as_ref() else {
        return Err(VoiceError::Failed);
    };
    let options = SessionOptions {
        n_threads: threads(),
        ..SessionOptions::default()
    };
    let mut session = model.session_with(&options).map_err(failed)?;
    session.set_cancel_token(cancel);
    let mut text = String::new();
    for piece in audio::pieces(samples, PIECE) {
        if cancel.is_cancelled() {
            return Err(VoiceError::Failed);
        }
        let heard = session.run(piece, &RunOptions::default()).map_err(failed)?;
        let heard = heard.text.trim();
        if !heard.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(heard);
        }
    }
    if text.is_empty() {
        return Err(VoiceError::Silent);
    }
    Ok(text)
}

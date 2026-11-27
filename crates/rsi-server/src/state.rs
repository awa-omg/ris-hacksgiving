use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rsi_agent::{Agent, AgentError, ChatModel, ModelMode, Workspace, build_model};
use rsi_data::{DataError, Dataset, Split};
use rsi_evolve::{Prices, ensure_baseline};
use rsi_store::{RunError, RunRecord, RunStatus, Store, StoreError, now_rfc3339};
use thiserror::Error;

use crate::config::ServerConfig;
use crate::error::ApiError;
use crate::limits::RateLimiter;

#[derive(Debug, Error)]
pub enum StartupError {
    #[error("storage could not be opened: {0}")]
    Store(#[from] StoreError),
    #[error("workspace could not be opened: {0}")]
    Agent(#[from] AgentError),
    #[error("model could not be configured: {0}")]
    Model(String),
    #[error("dataset could not be read: {0}")]
    Data(#[from] DataError),
}

struct Inner {
    data_dir: PathBuf,
    store: Arc<Store>,
    agent: Agent,
    model: Arc<dyn ChatModel>,
    model_name: String,
    budget_usd: f64,
    prices: Prices,
    limiter: RateLimiter,
    run_busy: AtomicBool,
    exa_api_key: Option<rsi_agent::Secret>,
    liquid_api_key: Option<rsi_agent::Secret>,
    liquid_base_url: String,
    liquid_model: String,
}

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

impl fmt::Debug for AppState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppState")
            .field("mode", &self.mode())
            .finish_non_exhaustive()
    }
}

impl AppState {
    pub fn open(config: &ServerConfig) -> Result<Self, StartupError> {
        let store = Arc::new(Store::open(&config.data_dir)?);
        let workspace = Workspace::open(&config.data_dir)?;
        let model =
            build_model(&config.model).map_err(|error| StartupError::Model(error.to_string()))?;
        let agent = Agent::new(Arc::clone(&store), workspace, Arc::clone(&model));
        let state = Self {
            inner: Arc::new(Inner {
                data_dir: config.data_dir.clone(),
                store,
                agent,
                model,
                model_name: config.model.name.clone(),
                budget_usd: config.budget_usd,
                prices: config.prices,
                limiter: RateLimiter::hourly(),
                run_busy: AtomicBool::new(false),
                exa_api_key: config.exa_api_key.clone(),
                liquid_api_key: config.liquid_api_key.clone(),
                liquid_base_url: config.liquid_base_url.clone(),
                liquid_model: config.liquid_model.clone(),
            }),
        };
        state.recover_interrupted_runs()?;
        state.seed_baseline();
        Ok(state)
    }

    pub fn store(&self) -> &Store {
        &self.inner.store
    }

    pub fn shared_store(&self) -> Arc<Store> {
        Arc::clone(&self.inner.store)
    }

    pub fn agent(&self) -> &Agent {
        &self.inner.agent
    }

    pub fn data_dir(&self) -> &Path {
        &self.inner.data_dir
    }

    pub fn model(&self) -> Arc<dyn ChatModel> {
        Arc::clone(&self.inner.model)
    }

    pub fn model_name(&self) -> &str {
        &self.inner.model_name
    }

    pub fn mode(&self) -> ModelMode {
        self.inner.agent.mode()
    }

    pub fn budget_usd(&self) -> f64 {
        self.inner.budget_usd
    }

    pub fn prices(&self) -> Prices {
        self.inner.prices
    }

    pub fn exa_api_key(&self) -> Option<&rsi_agent::Secret> {
        self.inner.exa_api_key.as_ref()
    }

    pub fn liquid(&self) -> Option<(&rsi_agent::Secret, &str, &str)> {
        self.inner.liquid_api_key.as_ref().map(|key| {
            (
                key,
                self.inner.liquid_base_url.as_str(),
                self.inner.liquid_model.as_str(),
            )
        })
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.inner.limiter
    }

    pub fn run_in_progress(&self) -> bool {
        self.inner.run_busy.load(Ordering::SeqCst)
    }

    pub fn acquire_run(&self) -> Result<RunSlot, ApiError> {
        match self
            .inner
            .run_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        {
            Ok(_) => Ok(RunSlot {
                state: self.clone(),
            }),
            Err(_) => Err(ApiError::conflict(
                "run_in_progress",
                "another run is already in progress",
            )),
        }
    }

    fn recover_interrupted_runs(&self) -> Result<(), StoreError> {
        for mut run in self.inner.store.runs()? {
            if matches!(run.status, RunStatus::Queued | RunStatus::Running) {
                mark_failed(&mut run, "internal", "interrupted by a server restart");
                self.inner.store.save_run(&run)?;
            }
        }
        Ok(())
    }

    fn seed_baseline(&self) {
        let Ok(dataset) = Dataset::open(&self.inner.data_dir) else {
            return;
        };
        let validation = dataset.load_split(Split::Validation);
        let task = dataset.task();
        if let (Ok(validation), Ok(task)) = (validation, task) {
            let spec = task.baseline_spec();
            let _ = ensure_baseline(&self.inner.store, &validation, &spec);
        }
    }
}

pub struct RunSlot {
    state: AppState,
}

impl fmt::Debug for RunSlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("RunSlot").finish_non_exhaustive()
    }
}

impl Drop for RunSlot {
    fn drop(&mut self) {
        self.state.inner.run_busy.store(false, Ordering::SeqCst);
    }
}

pub fn mark_failed(run: &mut RunRecord, code: &str, message: &str) {
    run.status = RunStatus::Failed;
    run.error = Some(RunError {
        code: code.to_owned(),
        message: message.to_owned(),
    });
    run.finished_at = Some(now_rfc3339());
}

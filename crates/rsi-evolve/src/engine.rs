use std::collections::BTreeSet;
use std::path::Path;

use rsi_core::{Example, Spec};
use rsi_data::{Dataset, Split};
use rsi_store::{
    Bounds, CandidateRecord, Decision, FinalResult, RoundRecord, RunError, RunRecord, RunStatus,
    RunTest, SealRecord, Store, StoreError, ValidationSummary, VersionRecord, VersionTest,
    now_rfc3339,
};
use serde_json::json;

use crate::baseline::ensure_baseline;
use crate::error::EvolveError;
use crate::integrity::{evaluator_digest, evaluator_intact};
use crate::measure::{Measure, error_report, measure, metrics_for};
use crate::operator::{Operator, apply, describe};
use crate::proposer::{Proposal, ProposalContext, Proposer};
use crate::settings::{EvolveSettings, MIN_GAIN, Prices};

const EPSILON: f64 = 1e-9;

pub struct RunPlan<'a> {
    pub store: &'a Store,
    pub data_dir: &'a Path,
    pub settings: EvolveSettings,
    pub prices: Prices,
    pub proposer: &'a dyn Proposer,
}

impl std::fmt::Debug for RunPlan<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RunPlan")
            .field("settings", &self.settings)
            .field("prices", &self.prices)
            .finish_non_exhaustive()
    }
}

struct Corpus<'a> {
    train: &'a [Example],
    validation: &'a [Example],
    instruction: &'a str,
}

struct Progress {
    active: VersionRecord,
    active_macro: f64,
    spent: f64,
}

struct Candidate {
    id: String,
    label: String,
    spec: Spec,
}

struct Evaluation {
    candidate: Candidate,
    outcome: Result<Measure, String>,
}

pub async fn execute(plan: &RunPlan<'_>, mut record: RunRecord) -> Result<RunRecord, EvolveError> {
    record.status = RunStatus::Running;
    plan.store.save_run(&record)?;
    match run_rounds(plan, &mut record).await {
        Ok(result) => {
            record.status = RunStatus::Finished;
            record.final_result = Some(result);
            record.finished_at = Some(now_rfc3339());
            plan.store.save_run(&record)?;
            plan.store
                .append_audit("run.finished", json!({"run_id": record.id}))?;
        }
        Err(error) => {
            let code = error.code();
            let message = error.public_message();
            let _ = plan.store.append_audit(
                "run.failed",
                json!({"run_id": record.id, "code": code, "message": message}),
            );
            record.status = RunStatus::Failed;
            record.error = Some(RunError {
                code: code.to_owned(),
                message,
            });
            record.finished_at = Some(now_rfc3339());
            plan.store.save_run(&record)?;
        }
    }
    Ok(record)
}

async fn run_rounds(
    plan: &RunPlan<'_>,
    record: &mut RunRecord,
) -> Result<FinalResult, EvolveError> {
    let dataset = Dataset::open(plan.data_dir)?;
    let sealed_already = plan.store.seal(dataset.manifest_sha256())?.is_some();
    let train = dataset.load_split(Split::Train)?;
    let validation = dataset.load_split(Split::Validation)?;
    let task = dataset.task()?;
    let instruction = task.instruction.clone();
    let digest = evaluator_digest(&dataset, &plan.settings, &plan.prices);
    let baseline = ensure_baseline(plan.store, &validation, &task.baseline_spec())?;
    record.baseline_version = Some(baseline.id);

    let start_id = plan.store.active_version_id()?.unwrap_or(baseline.id);
    let start = plan
        .store
        .version(start_id)?
        .ok_or(StoreError::VersionNotFound(start_id))?;
    let active_macro = measure(&start.spec, &validation)?.macro_accuracy;
    plan.store.append_audit(
        "run.started",
        json!({
            "run_id": record.id,
            "baseline_version": baseline.id,
            "active_version": start.id,
            "rounds": plan.settings.rounds,
            "candidates_per_round": plan.settings.candidates_per_round,
            "budget_usd": plan.settings.budget_usd,
            "config_sha256": digest,
        }),
    )?;

    let corpus = Corpus {
        train: &train,
        validation: &validation,
        instruction: &instruction,
    };
    let mut progress = Progress {
        active: start,
        active_macro,
        spent: 0.0,
    };
    for index in 1..=plan.settings.rounds {
        let round = run_round(plan, &record.id, index, &corpus, &mut progress).await?;
        record.rounds.push(round);
        plan.store.save_run(record)?;
    }

    if !evaluator_intact(plan.data_dir, &plan.settings, &plan.prices, &digest)? {
        plan.store.set_active_version(start_id)?;
        plan.store.append_audit(
            "integrity.violation",
            json!({"run_id": record.id, "restored_version": start_id}),
        )?;
        return Err(EvolveError::IntegrityViolation);
    }

    let baseline_macro = measure(&baseline.spec, &validation)?.macro_accuracy;
    let test = open_sealed_test(
        plan,
        &dataset,
        &baseline,
        &progress.active,
        &record.id,
        sealed_already,
    )?;
    Ok(FinalResult {
        active_version: progress.active.id,
        validation: ValidationSummary {
            baseline: baseline_macro,
            active: progress.active_macro,
        },
        test,
    })
}

async fn run_round(
    plan: &RunPlan<'_>,
    run_id: &str,
    index: u32,
    corpus: &Corpus<'_>,
    progress: &mut Progress,
) -> Result<RoundRecord, EvolveError> {
    let proposal = propose(plan, corpus, progress).await?;
    let limit = usize::try_from(plan.settings.candidates_per_round).unwrap_or(usize::MAX);
    let (candidates, skipped) =
        candidates_for(&progress.active.spec, &proposal.operators, index, limit)?;
    plan.store.append_audit(
        "round.proposed",
        json!({
            "run_id": run_id,
            "round": index,
            "operators": proposal.operators.len(),
            "candidates": candidates.len(),
            "skipped": skipped,
            "llm_calls": proposal.llm_calls,
            "cost_usd": proposal.cost_usd,
            "note": proposal.note,
        }),
    )?;

    let evaluations = evaluate(plan, run_id, index, corpus, progress, &proposal, candidates)?;
    let (records, accepted) = decide(plan, run_id, index, &evaluations, progress, &proposal)?;
    let accepted_version = match accepted {
        Some(position) => Some(accept(
            plan,
            run_id,
            index,
            &evaluations,
            position,
            &proposal,
            progress,
        )?),
        None => None,
    };

    Ok(RoundRecord {
        index,
        candidates: records,
        accepted_version,
    })
}

async fn propose(
    plan: &RunPlan<'_>,
    corpus: &Corpus<'_>,
    progress: &mut Progress,
) -> Result<Proposal, EvolveError> {
    let report = error_report(&progress.active.spec, corpus.train)?;
    let context = ProposalContext {
        spec: &progress.active.spec,
        train: corpus.train,
        report: &report,
        instruction: corpus.instruction,
        max_operators: usize::try_from(plan.settings.candidates_per_round).unwrap_or(usize::MAX),
        budget_remaining_usd: (plan.settings.budget_usd - progress.spent).max(0.0),
    };
    let proposal = match plan.proposer.propose(context).await {
        Ok(proposal) => proposal,
        Err(error) => Proposal {
            note: Some(error.public_message()),
            ..Proposal::default()
        },
    };
    progress.spent += proposal.cost_usd;
    Ok(proposal)
}

fn evaluate(
    plan: &RunPlan<'_>,
    run_id: &str,
    index: u32,
    corpus: &Corpus<'_>,
    progress: &Progress,
    proposal: &Proposal,
    candidates: Vec<Candidate>,
) -> Result<Vec<Evaluation>, EvolveError> {
    let mut evaluations = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let outcome = match measure(&candidate.spec, corpus.validation) {
            Ok(measured) => Ok(measured),
            Err(EvolveError::Core(error)) => Err(error.to_string()),
            Err(error) => return Err(error),
        };
        let macro_accuracy = outcome
            .as_ref()
            .ok()
            .map(|measured| measured.macro_accuracy);
        plan.store.append_audit(
            "candidate.evaluated",
            json!({
                "run_id": run_id,
                "round": index,
                "candidate": candidate.id,
                "label": candidate.label,
                "macro_accuracy": macro_accuracy,
                "delta": macro_accuracy.map(|value| value - progress.active_macro),
                "llm_calls": proposal.llm_calls,
                "cost_usd": proposal.cost_usd,
            }),
        )?;
        evaluations.push(Evaluation { candidate, outcome });
    }
    Ok(evaluations)
}

fn decide(
    plan: &RunPlan<'_>,
    run_id: &str,
    index: u32,
    evaluations: &[Evaluation],
    progress: &Progress,
    proposal: &Proposal,
) -> Result<(Vec<CandidateRecord>, Option<usize>), EvolveError> {
    let over_budget = progress.spent > plan.settings.budget_usd;
    let accepted = best_position(evaluations)
        .filter(|position| {
            gain_of(evaluations, *position, progress.active_macro) + EPSILON >= MIN_GAIN
        })
        .filter(|_| !over_budget);
    let mut records = Vec::with_capacity(evaluations.len());
    for (position, evaluation) in evaluations.iter().enumerate() {
        let delta = evaluation
            .outcome
            .as_ref()
            .ok()
            .map(|measured| measured.macro_accuracy - progress.active_macro);
        let invalid = evaluation.outcome.as_ref().err().map(String::as_str);
        let (decision, reason) = verdict(invalid, delta, accepted == Some(position), over_budget);
        plan.store.append_audit(
            "candidate.decided",
            json!({
                "run_id": run_id,
                "round": index,
                "candidate": evaluation.candidate.id,
                "decision": decision,
                "reason": reason,
            }),
        )?;
        records.push(CandidateRecord {
            id: evaluation.candidate.id.clone(),
            label: evaluation.candidate.label.clone(),
            macro_accuracy: evaluation
                .outcome
                .as_ref()
                .ok()
                .map(|measured| measured.macro_accuracy),
            delta,
            llm_calls: proposal.llm_calls,
            cost_usd: proposal.cost_usd,
            decision,
            reason,
        });
    }
    Ok((records, accepted))
}

fn accept(
    plan: &RunPlan<'_>,
    run_id: &str,
    index: u32,
    evaluations: &[Evaluation],
    position: usize,
    proposal: &Proposal,
    progress: &mut Progress,
) -> Result<u64, EvolveError> {
    let Some(Evaluation {
        candidate,
        outcome: Ok(measured),
    }) = evaluations.get(position)
    else {
        return Err(EvolveError::Proposal(
            "accepted candidate has no measurement".to_owned(),
        ));
    };
    let version = VersionRecord {
        id: plan.store.next_version_id()?,
        parent: Some(progress.active.id),
        name: candidate.label.clone(),
        created_at: now_rfc3339(),
        metrics: metrics_for(
            measured,
            &candidate.spec,
            proposal.llm_calls,
            proposal.cost_usd,
        ),
        spec: candidate.spec.clone(),
    };
    plan.store.save_version(&version)?;
    plan.store.set_active_version(version.id)?;
    plan.store.append_audit(
        "version.accepted",
        json!({
            "run_id": run_id,
            "round": index,
            "version": version.id,
            "parent": progress.active.id,
            "label": version.name,
            "macro_accuracy": measured.macro_accuracy,
        }),
    )?;
    let id = version.id;
    progress.active_macro = measured.macro_accuracy;
    progress.active = version;
    Ok(id)
}

fn candidates_for(
    spec: &Spec,
    operators: &[Operator],
    round: u32,
    limit: usize,
) -> Result<(Vec<Candidate>, usize), EvolveError> {
    let mut seen = BTreeSet::from([serde_json::to_string(spec)?]);
    let mut candidates = Vec::new();
    let mut skipped = 0;
    for operator in operators {
        if candidates.len() >= limit {
            break;
        }
        let Ok(next) = apply(spec, operator) else {
            skipped += 1;
            continue;
        };
        if !seen.insert(serde_json::to_string(&next)?) {
            skipped += 1;
            continue;
        }
        candidates.push(Candidate {
            id: format!("r{round}-c{}", candidates.len() + 1),
            label: describe(operator),
            spec: next,
        });
    }
    Ok((candidates, skipped))
}

fn best_position(evaluations: &[Evaluation]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (position, evaluation) in evaluations.iter().enumerate() {
        if let Ok(measured) = &evaluation.outcome {
            if best.is_none_or(|(_, current)| measured.macro_accuracy > current) {
                best = Some((position, measured.macro_accuracy));
            }
        }
    }
    best.map(|(position, _)| position)
}

fn gain_of(evaluations: &[Evaluation], position: usize, active_macro: f64) -> f64 {
    match evaluations.get(position) {
        Some(Evaluation {
            outcome: Ok(measured),
            ..
        }) => measured.macro_accuracy - active_macro,
        _ => f64::NEG_INFINITY,
    }
}

fn verdict(
    invalid: Option<&str>,
    delta: Option<f64>,
    accepted: bool,
    over_budget: bool,
) -> (Decision, String) {
    if let Some(message) = invalid {
        return (
            Decision::Rejected,
            format!("invalid candidate spec: {message}"),
        );
    }
    let Some(delta) = delta else {
        return (Decision::Rejected, "candidate was not measured".to_owned());
    };
    if accepted {
        return (
            Decision::Accepted,
            format!("validation gain {delta:+.4} meets the minimum of {MIN_GAIN}"),
        );
    }
    if delta + EPSILON < MIN_GAIN {
        return (
            Decision::Rejected,
            format!("validation gain {delta:+.4} is below the minimum of {MIN_GAIN}"),
        );
    }
    if over_budget {
        return (Decision::Rejected, "run budget exceeded".to_owned());
    }
    (
        Decision::Rejected,
        "another candidate in this round scored higher".to_owned(),
    )
}

fn open_sealed_test(
    plan: &RunPlan<'_>,
    dataset: &Dataset,
    baseline: &VersionRecord,
    active: &VersionRecord,
    run_id: &str,
    sealed_already: bool,
) -> Result<Option<RunTest>, EvolveError> {
    if sealed_already || plan.store.seal(dataset.manifest_sha256())?.is_some() {
        plan.store.append_audit(
            "sealed_test.skipped",
            json!({"run_id": run_id, "reason": "already_opened"}),
        )?;
        return Ok(None);
    }
    let sealed = dataset.load_split(Split::SealedTest)?;
    let baseline_measure = measure(&baseline.spec, &sealed)?;
    let active_measure = measure(&active.spec, &sealed)?;
    match plan.store.record_seal(&SealRecord {
        dataset_sha256: dataset.manifest_sha256().to_owned(),
        run_id: run_id.to_owned(),
        opened_at: now_rfc3339(),
        baseline_version: baseline.id,
        final_version: active.id,
    }) {
        Ok(()) => {}
        Err(StoreError::SealExists) => {
            plan.store.append_audit(
                "sealed_test.skipped",
                json!({"run_id": run_id, "reason": "already_opened"}),
            )?;
            return Ok(None);
        }
        Err(other) => return Err(EvolveError::Store(other)),
    }

    attach_test(plan, baseline.id, &baseline_measure)?;
    if active.id != baseline.id {
        attach_test(plan, active.id, &active_measure)?;
    }
    plan.store.append_audit(
        "sealed_test.opened",
        json!({
            "run_id": run_id,
            "baseline_version": baseline.id,
            "final_version": active.id,
            "examples": active_measure.examples,
        }),
    )?;
    Ok(Some(RunTest {
        baseline_macro_accuracy: baseline_measure.macro_accuracy,
        active_macro_accuracy: active_measure.macro_accuracy,
        active_exact_rate: active_measure.exact_rate,
        interval_95: Bounds {
            lower: active_measure.interval.lower,
            upper: active_measure.interval.upper,
        },
        examples: active_measure.examples,
    }))
}

fn attach_test(plan: &RunPlan<'_>, id: u64, measured: &Measure) -> Result<(), EvolveError> {
    let mut stored = plan
        .store
        .version(id)?
        .ok_or(StoreError::VersionNotFound(id))?;
    stored.metrics.test = Some(VersionTest {
        examples: measured.examples,
        macro_accuracy: measured.macro_accuracy,
        exact_rate: measured.exact_rate,
        interval_95: measured.interval,
    });
    plan.store.save_version(&stored)?;
    Ok(())
}

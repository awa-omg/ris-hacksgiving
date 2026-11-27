package command

import (
	"context"
	"fmt"
	"time"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
)

const defaultPoll = 1500 * time.Millisecond

type RunOptions struct {
	Rounds     int
	Candidates int
	Watch      bool
}

func Run(ctx context.Context, env Env, opts RunOptions) error {
	created, err := env.API.StartRun(ctx, opts.Rounds, opts.Candidates)
	if err != nil {
		return err
	}
	fmt.Fprintf(env.Out, "Run %s %s: %s, %s per round.\n",
		created.ID,
		format.RunStatus(created.Status),
		format.Count(opts.Rounds, "round", "rounds"),
		format.Count(opts.Candidates, "candidate", "candidates"),
	)
	if !opts.Watch {
		fmt.Fprintln(env.Out, "Follow its progress in the ris Runs tab.")
		return nil
	}
	return watch(ctx, env, created.ID, opts.Rounds)
}

func watch(ctx context.Context, env Env, id string, rounds int) error {
	poll := env.Poll
	if poll <= 0 {
		poll = defaultPoll
	}
	seen := map[int]bool{}
	status := ""
	for {
		run, err := env.API.Run(ctx, id)
		if err != nil {
			return interrupted(ctx, env, id, err)
		}
		if run.Status != status {
			status = run.Status
			fmt.Fprintf(env.Out, "Status: %s.\n", format.RunStatus(run.Status))
		}
		for _, round := range run.Rounds {
			if !seen[round.Index] {
				seen[round.Index] = true
				fmt.Fprintln(env.Out, roundLine(round, rounds))
			}
		}
		if !run.InProgress() {
			return conclude(env, run)
		}
		select {
		case <-ctx.Done():
			return interrupted(ctx, env, id, ctx.Err())
		case <-time.After(poll):
		}
	}
}

func interrupted(ctx context.Context, env Env, id string, err error) error {
	if ctx.Err() != nil {
		fmt.Fprintf(env.Out, "Watch stopped. Run %s is still on the server.\n", id)
		return ctx.Err()
	}
	fmt.Fprintf(env.Err, "Watch interrupted. Run %s is still on the server.\n", id)
	return err
}

func conclude(env Env, run api.Run) error {
	if run.Status != "finished" {
		fmt.Fprintf(env.Out, "Run %s failed.\n", run.ID)
		code, message := api.CodeInternal, "the run finished without a result"
		if run.Error != nil {
			code, message = run.Error.Code, run.Error.Message
		}
		fmt.Fprintf(env.Err, "Error %s: %s\nCheck the server logs or start another run with ris run.\n", code, message)
		return ExitError{Code: 1}
	}
	accepted, rejected := countDecisions(run.Rounds)
	fmt.Fprintf(env.Out, "Run %s finished: %s, %s.\n",
		run.ID,
		format.Count(accepted, "accepted", "accepted"),
		format.Count(rejected, "rejected", "rejected"),
	)
	fmt.Fprintf(env.Out, "Result: %s.\n", format.FinalSummary(run.Final))
	return nil
}

func roundLine(round api.Round, total int) string {
	accepted, _ := countDecisions([]api.Round{round})
	outcome := "none accepted"
	if accepted > 0 {
		outcome = format.Count(accepted, "accepted", "accepted")
		if round.AcceptedVersion != nil {
			outcome += fmt.Sprintf(" (version %d)", *round.AcceptedVersion)
		}
	}
	return fmt.Sprintf("Round %d of %d: %s, %s.",
		round.Index,
		total,
		format.Count(len(round.Candidates), "candidate", "candidates"),
		outcome,
	)
}

func countDecisions(rounds []api.Round) (accepted, rejected int) {
	for _, round := range rounds {
		for _, c := range round.Candidates {
			switch c.Decision {
			case "accepted":
				accepted++
			case "rejected":
				rejected++
			}
		}
	}
	return accepted, rejected
}

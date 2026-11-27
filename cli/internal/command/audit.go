package command

import (
	"context"
	"fmt"

	"rsi-cli/internal/format"
)

func Audit(ctx context.Context, env Env, verify bool, limit int) error {
	if verify {
		return verifyAudit(ctx, env)
	}
	list, err := env.API.Audit(ctx, limit)
	if err != nil {
		return err
	}
	if len(list.Items) == 0 {
		fmt.Fprintln(env.Out, "The audit log is empty. ris actions will appear here.")
		return nil
	}
	fmt.Fprintf(env.Out, "Head: %s. %s.\n\n", format.Head(list.Head), format.Count(len(list.Items), "entry", "entries"))
	fmt.Fprintln(env.Out, format.Table(format.AuditHeaders(), format.AuditRows(list.Items), format.MaxWidth))
	return nil
}

func verifyAudit(ctx context.Context, env Env) error {
	res, err := env.API.VerifyAudit(ctx)
	if err != nil {
		return err
	}
	if res.Valid {
		fmt.Fprintf(env.Out, "Valid chain: %s. Head: %s.\n", format.Count(res.Entries, "entry", "entries"), format.Head(res.Head))
		return nil
	}
	if res.BrokenAt == nil {
		fmt.Fprintln(env.Out, "Broken chain. The server did not say which entry.")
	} else {
		fmt.Fprintf(env.Out, "Broken chain at entry %d. The history is not reliable from that entry.\n", *res.BrokenAt)
	}
	return ExitError{Code: 1}
}

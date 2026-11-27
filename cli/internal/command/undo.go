package command

import (
	"bufio"
	"context"
	"errors"
	"fmt"
	"io"
	"strings"

	"rsi-cli/internal/format"
)

func Undo(ctx context.Context, env Env, yes bool) error {
	list, err := env.API.Versions(ctx)
	if err != nil {
		return err
	}
	if !yes {
		prompt := fmt.Sprintf("Active version: %s. Type \"yes\" to undo the last improvement: ", format.ActiveLabel(list))
		ok, err := confirm(ctx, env, prompt)
		if err != nil {
			return err
		}
		if !ok {
			fmt.Fprintln(env.Out, "Cancelled. No version was undone.")
			return ExitError{Code: 1}
		}
	}
	result, err := env.API.Undo(ctx)
	if err != nil {
		return err
	}
	fmt.Fprintf(env.Out, "Active version: %d (was %d).\n", result.Active, list.Active)
	return nil
}

func confirm(ctx context.Context, env Env, prompt string) (bool, error) {
	fmt.Fprint(env.Out, prompt)
	answers := make(chan string, 1)
	failures := make(chan error, 1)
	go func() {
		line, err := bufio.NewReader(env.In).ReadString('\n')
		if err != nil && !errors.Is(err, io.EOF) {
			failures <- err
			return
		}
		answers <- line
	}()
	select {
	case <-ctx.Done():
		return false, ctx.Err()
	case err := <-failures:
		return false, err
	case line := <-answers:
		fmt.Fprintln(env.Out)
		answer := strings.ToLower(strings.TrimSpace(line))
		return answer == "yes" || answer == "y", nil
	}
}

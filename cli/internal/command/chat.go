package command

import (
	"context"
	"fmt"
	"strings"

	"rsi-cli/internal/format"
)

func Chat(ctx context.Context, env Env, message string) error {
	reply, err := env.API.Chat(ctx, message)
	if err != nil {
		return err
	}
	text := strings.TrimSpace(reply.Reply)
	if text == "" {
		text = "The agent returned no text."
	}
	for _, line := range format.Wrap(text, format.MaxWidth) {
		fmt.Fprintln(env.Out, line)
	}
	if len(reply.Actions) > 0 {
		fmt.Fprintln(env.Out)
		fmt.Fprintln(env.Out, "Acciones:")
		for _, action := range reply.Actions {
			fmt.Fprintln(env.Out, "  "+format.ActionLine(action))
		}
	}
	if reply.Mode != "" {
		fmt.Fprintf(env.Out, "\nModel mode: %s.\n", reply.Mode)
	}
	return nil
}

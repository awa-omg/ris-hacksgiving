package command

import (
	"context"
	"fmt"

	"rsi-cli/internal/format"
)

func Status(ctx context.Context, env Env) error {
	health, err := env.API.Health(ctx)
	if err != nil {
		return err
	}
	dataset, err := env.API.Dataset(ctx)
	if err != nil {
		return err
	}
	versions, err := env.API.Versions(ctx)
	if err != nil {
		return err
	}
	fmt.Fprintln(env.Out, env.Theme.Strong("ris "+health.Version))
	fmt.Fprintln(env.Out)
	fmt.Fprintln(env.Out, format.KeyValues(format.StatusRows(health, dataset, versions)))
	return nil
}

func Versions(ctx context.Context, env Env) error {
	list, err := env.API.Versions(ctx)
	if err != nil {
		return err
	}
	if len(list.Items) == 0 {
		fmt.Fprintln(env.Out, "No versions yet. Start a run with ris run.")
		return nil
	}
	fmt.Fprintln(env.Out, env.Theme.Strong("Active version: "+format.ActiveLabel(list)))
	fmt.Fprintln(env.Out, format.VersionsNote)
	fmt.Fprintln(env.Out)
	fmt.Fprintln(env.Out, format.Table(format.VersionHeaders(), format.VersionRows(list.Items), format.MaxWidth))
	return nil
}

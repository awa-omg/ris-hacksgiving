package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"os/signal"
	"strconv"
	"strings"
	"time"

	"github.com/charmbracelet/x/term"

	"rsi-cli/internal/api"
	"rsi-cli/internal/command"
	"rsi-cli/internal/style"
	"rsi-cli/internal/ui"
)

const (
	defaultURL        = "http://127.0.0.1:8080"
	defaultRounds     = 2
	defaultCandidates = 6
	defaultLimit      = 50
	defaultPollMS     = 1500
	exitOK            = 0
	exitFailure       = 1
	exitUsage         = 2
	exitInterrupt     = 130
)

type streams struct {
	in       io.Reader
	out      io.Writer
	err      io.Writer
	getenv   func(string) string
	terminal bool
	poll     time.Duration
}

func main() {
	s := streams{
		in:       os.Stdin,
		out:      os.Stdout,
		err:      os.Stderr,
		getenv:   os.Getenv,
		terminal: term.IsTerminal(os.Stdin.Fd()) && term.IsTerminal(os.Stdout.Fd()),
		poll:     defaultPollMS * time.Millisecond,
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	code := run(ctx, os.Args[1:], s)
	stop()
	os.Exit(code)
}

func run(ctx context.Context, args []string, s streams) int {
	dumb := s.getenv("TERM") == "dumb"
	if len(args) == 0 {
		if s.terminal && !dumb {
			return runTUI(ctx, s)
		}
		printUsage(s.out)
		if dumb && s.terminal {
			fmt.Fprintln(s.out, "\nTERM=dumb does not support the interactive interface. Use ris status, ris versions, or ris audit.")
		}
		return exitOK
	}
	switch args[0] {
	case "help", "-h", "--help":
		printUsage(s.out)
		return exitOK
	case "status", "versions", "run", "undo", "audit", "chat":
	default:
		fmt.Fprintf(s.err, "Unknown command: %s.\nCommands: status, versions, run, undo, audit, chat. Run ris help to list them.\n", args[0])
		return exitUsage
	}
	env, err := newEnv(s)
	if err != nil {
		fmt.Fprintf(s.err, "Error: %v\n", err)
		return exitUsage
	}
	return finish(s, dispatch(ctx, env, args[0], args[1:], s))
}

func dispatch(ctx context.Context, env command.Env, name string, args []string, s streams) error {
	switch name {
	case "status":
		fs, err := parse(name, args, s, nil)
		if err != nil || fs == nil {
			return err
		}
		return command.Status(ctx, env)
	case "versions":
		fs, err := parse(name, args, s, nil)
		if err != nil || fs == nil {
			return err
		}
		return command.Versions(ctx, env)
	case "run":
		var rounds, candidates string
		var watch bool
		fs, err := parse(name, args, s, func(fs *flag.FlagSet) {
			fs.StringVar(&rounds, "rounds", strconv.Itoa(defaultRounds), "improvement rounds")
			fs.StringVar(&candidates, "candidates", strconv.Itoa(defaultCandidates), "candidates per round")
			fs.BoolVar(&watch, "watch", false, "follow the run until it finishes")
		})
		if err != nil || fs == nil {
			return err
		}
		r, err := positive("rounds", rounds)
		if err != nil {
			return err
		}
		c, err := positive("candidates", candidates)
		if err != nil {
			return err
		}
		return command.Run(ctx, env, command.RunOptions{Rounds: r, Candidates: c, Watch: watch})
	case "undo":
		var yes bool
		fs, err := parse(name, args, s, func(fs *flag.FlagSet) {
			fs.BoolVar(&yes, "yes", false, "undo without asking for confirmation")
		})
		if err != nil || fs == nil {
			return err
		}
		return command.Undo(ctx, env, yes)
	case "audit":
		var verify bool
		var limit string
		fs, err := parse(name, args, s, func(fs *flag.FlagSet) {
			fs.BoolVar(&verify, "verify", false, "verify the chain instead of listing it")
			fs.StringVar(&limit, "limit", strconv.Itoa(defaultLimit), "entradas a listar")
		})
		if err != nil || fs == nil {
			return err
		}
		n, err := positive("limit", limit)
		if err != nil {
			return err
		}
		return command.Audit(ctx, env, verify, n)
	case "chat":
		fs, err := parse(name, args, s, nil)
		if err != nil || fs == nil {
			return err
		}
		message := strings.TrimSpace(strings.Join(fs.Args(), " "))
		if message == "" {
			return command.UsageError{Msg: "Missing message. Usage: ris chat \"<mensaje>\""}
		}
		return command.Chat(ctx, env, message)
	}
	return nil
}

func parse(name string, args []string, s streams, define func(*flag.FlagSet)) (*flag.FlagSet, error) {
	fs := flag.NewFlagSet(name, flag.ContinueOnError)
	fs.SetOutput(io.Discard)
	fs.Usage = func() {}
	if define != nil {
		define(fs)
	}
	if err := fs.Parse(args); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			fmt.Fprint(s.out, usageOf(name))
			return nil, nil
		}
		return nil, flagError(err)
	}
	if name != "chat" && fs.NArg() > 0 {
		return nil, command.UsageError{Msg: fmt.Sprintf("ris %s no acepta argumentos.", name)}
	}
	return fs, nil
}

func positive(name, raw string) (int, error) {
	n, err := strconv.Atoi(strings.TrimSpace(raw))
	if err != nil || n < 1 {
		return 0, command.UsageError{Msg: fmt.Sprintf("--%s must be an integer of at least 1.", name)}
	}
	return n, nil
}

func flagError(err error) error {
	msg := err.Error()
	switch {
	case strings.HasPrefix(msg, "flag provided but not defined: "):
		name := strings.TrimLeft(strings.TrimPrefix(msg, "flag provided but not defined: "), "-")
		return command.UsageError{Msg: "Unknown option: --" + name}
	case strings.HasPrefix(msg, "flag needs an argument: "):
		return command.UsageError{Msg: "Missing value for " + strings.TrimPrefix(msg, "flag needs an argument: ") + "."}
	}
	return command.UsageError{Msg: "Invalid options: " + msg}
}

func newEnv(s streams) (command.Env, error) {
	client, err := api.New(baseURL(s))
	if err != nil {
		return command.Env{}, err
	}
	return command.Env{
		API:   client,
		Out:   s.out,
		Err:   s.err,
		In:    s.in,
		Theme: style.Detect(s.getenv, s.terminal),
		Poll:  s.poll,
	}, nil
}

func baseURL(s streams) string {
	if raw := strings.TrimSpace(s.getenv("RSI_URL")); raw != "" {
		return raw
	}
	return defaultURL
}

func runTUI(ctx context.Context, s streams) int {
	client, err := api.New(baseURL(s))
	if err != nil {
		fmt.Fprintf(s.err, "Error: %v\n", err)
		return exitUsage
	}
	if err := ui.Run(ctx, client, style.Detect(s.getenv, s.terminal)); err != nil {
		if ctx.Err() != nil {
			return exitInterrupt
		}
		fmt.Fprintf(s.err, "Error: the interface crashed: %v\n", err)
		return exitFailure
	}
	return exitOK
}

func finish(s streams, err error) int {
	if err == nil {
		return exitOK
	}
	if errors.Is(err, context.Canceled) {
		return exitInterrupt
	}
	var exit command.ExitError
	if errors.As(err, &exit) {
		return exit.Code
	}
	var usage command.UsageError
	if errors.As(err, &usage) {
		fmt.Fprintf(s.err, "%s\nRun ris help to see the commands and their options.\n", usage.Msg)
		return exitUsage
	}
	var apiErr *api.Error
	if errors.As(err, &apiErr) {
		fmt.Fprintf(s.err, "Error %s: %s\n%s\n", apiErr.Code, apiErr.Message, apiErr.Hint())
		return exitFailure
	}
	fmt.Fprintf(s.err, "Error: %v\n", err)
	return exitFailure
}

func printUsage(w io.Writer) {
	fmt.Fprint(w, `Usage: ris [command] [options]

With no command in a terminal, opens the interactive interface.

Commands:
  status                          active version, dataset, and model mode
  versions                        version table with macro and fields
  run [--rounds N] [--candidates N] [--watch]
                                  start an improvement run
  undo [--yes]                    undo the last accepted improvement
  audit [--verify] [--limit N]    list the audit log or verify its chain
  chat "<message>"                send a message to the agent
  help                            show this help

Environment variables:
  RSI_URL                         API address (default http://127.0.0.1:8080)
  NO_COLOR                        disable color
`)
}

func usageOf(name string) string {
	switch name {
	case "status":
		return "Usage: ris status\nShows the active version, dataset counts, and model mode.\n"
	case "versions":
		return "Usage: ris versions\nShows the version table with macro and the four fields.\n"
	case "run":
		return `Usage: ris run [--rounds N] [--candidates N] [--watch]
  --rounds N       improvement rounds (default 2)
  --candidates N   candidates per round (default 6)
  --watch          follow the run until it finishes.
                   Ctrl+C stops following it; the run continues on the server.
`
	case "undo":
		return "Usage: ris undo [--yes]\n  --yes  undo without asking for confirmation\n"
	case "audit":
		return `Usage: ris audit [--verify] [--limit N]
  --verify   check that the chain is intact instead of listing it
  --limit N  entries to list (default 50)
`
	case "chat":
		return "Usage: ris chat \"<message>\"\nSends a message to the agent and shows its reply and actions.\n"
	}
	return ""
}

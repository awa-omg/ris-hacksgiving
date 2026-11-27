package ui

import (
	"context"
	"time"

	tea "github.com/charmbracelet/bubbletea"

	"rsi-cli/internal/api"
)

const (
	pollInterval     = 1500 * time.Millisecond
	launchRounds     = 2
	launchCandidates = 6
	auditLimit       = 50
)

type healthMsg struct {
	value api.Health
	err   error
}

type datasetMsg struct {
	value api.Dataset
	err   error
}

type versionsMsg struct {
	value api.VersionList
	err   error
}

type runsMsg struct {
	value api.RunList
	err   error
}

type runMsg struct {
	id    string
	value api.Run
	err   error
}

type runStartedMsg struct {
	value api.RunCreated
	err   error
}

type undoMsg struct {
	value api.UndoResult
	err   error
}

type auditMsg struct {
	value api.AuditList
	err   error
}

type verifyMsg struct {
	value api.AuditVerify
	err   error
}

type chatMsg struct {
	sent  string
	value api.ChatReply
	err   error
}

type pollMsg struct{}

func fetchHealth(c *api.Client) tea.Cmd {
	return func() tea.Msg {
		value, err := c.Health(context.Background())
		return healthMsg{value, err}
	}
}

func fetchDataset(c *api.Client) tea.Cmd {
	return func() tea.Msg {
		value, err := c.Dataset(context.Background())
		return datasetMsg{value, err}
	}
}

func fetchVersions(c *api.Client) tea.Cmd {
	return func() tea.Msg {
		value, err := c.Versions(context.Background())
		return versionsMsg{value, err}
	}
}

func fetchRuns(c *api.Client) tea.Cmd {
	return func() tea.Msg {
		value, err := c.Runs(context.Background())
		return runsMsg{value, err}
	}
}

func fetchRun(c *api.Client, id string) tea.Cmd {
	return func() tea.Msg {
		value, err := c.Run(context.Background(), id)
		return runMsg{id, value, err}
	}
}

func startRun(c *api.Client) tea.Cmd {
	return func() tea.Msg {
		value, err := c.StartRun(context.Background(), launchRounds, launchCandidates)
		return runStartedMsg{value, err}
	}
}

func undoVersion(c *api.Client) tea.Cmd {
	return func() tea.Msg {
		value, err := c.Undo(context.Background())
		return undoMsg{value, err}
	}
}

func fetchAudit(c *api.Client) tea.Cmd {
	return func() tea.Msg {
		value, err := c.Audit(context.Background(), auditLimit)
		return auditMsg{value, err}
	}
}

func verifyAudit(c *api.Client) tea.Cmd {
	return func() tea.Msg {
		value, err := c.VerifyAudit(context.Background())
		return verifyMsg{value, err}
	}
}

func postChat(c *api.Client, text string) tea.Cmd {
	return func() tea.Msg {
		value, err := c.Chat(context.Background(), text)
		return chatMsg{text, value, err}
	}
}

func tick() tea.Cmd {
	return tea.Tick(pollInterval, func(time.Time) tea.Msg {
		return pollMsg{}
	})
}

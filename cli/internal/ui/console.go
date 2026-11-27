package ui

import (
	tea "github.com/charmbracelet/bubbletea"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
	"rsi-cli/internal/style"
)

type consoleTab struct {
	client  *api.Client
	health  loadState[api.Health]
	dataset loadState[api.Dataset]
}

func newConsoleTab(client *api.Client) consoleTab {
	return consoleTab{
		client:  client,
		health:  loadState[api.Health]{}.begin(),
		dataset: loadState[api.Dataset]{}.begin(),
	}
}

func (t *consoleTab) Load() tea.Cmd {
	t.health = t.health.begin()
	t.dataset = t.dataset.begin()
	return tea.Batch(fetchHealth(t.client), fetchDataset(t.client))
}

func (t *consoleTab) Update(msg tea.Msg) tea.Cmd {
	switch msg := msg.(type) {
	case healthMsg:
		t.health = t.health.finish(msg.value, msg.err)
	case datasetMsg:
		t.dataset = t.dataset.finish(msg.value, msg.err)
	}
	return nil
}

func (t consoleTab) View(theme style.Theme, versions loadState[api.VersionList], width int) []string {
	var lines []string
	for _, err := range []error{t.health.err, t.dataset.err, versions.err} {
		if err != nil {
			lines = append(lines, errorLines(theme, err, width)...)
			break
		}
	}
	if !(t.health.loaded && t.dataset.loaded && versions.loaded) {
		if len(lines) == 0 {
			lines = append(lines, theme.Muted("Loading console…"))
		}
		return lines
	}
	pairs := format.StatusRows(t.health.value, t.dataset.value, versions.value)
	return append(lines, keyLines(theme, pairs, width)...)
}

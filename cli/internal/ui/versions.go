package ui

import (
	"fmt"

	tea "github.com/charmbracelet/bubbletea"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
	"rsi-cli/internal/style"
)

const (
	fieldLabelWidth   = 11
	fieldBarWidth     = 20
	fieldLabelMax     = 18
	versionsEmptyText = "No versions yet. Press l to start a run with 2 rounds and 6 candidates per round."
)

type versionsTab struct {
	client *api.Client
	list   loadState[api.VersionList]
	cursor int
}

func newVersionsTab(client *api.Client) versionsTab {
	return versionsTab{client: client, list: loadState[api.VersionList]{}.begin()}
}

func (t *versionsTab) Load() tea.Cmd {
	t.list = t.list.begin()
	return fetchVersions(t.client)
}

func (t *versionsTab) Undo() tea.Cmd {
	return undoVersion(t.client)
}

func (t *versionsTab) Update(msg tea.Msg, fx *effects) tea.Cmd {
	switch msg := msg.(type) {
	case versionsMsg:
		t.list = t.list.finish(msg.value, msg.err)
		t.keepCursor()
	case undoMsg:
		if msg.err != nil {
			n := errorNotice(msg.err)
			fx.notice = &n
			return nil
		}
		text := fmt.Sprintf("Active version: %d.", msg.value.Active)
		if t.list.loaded {
			text = fmt.Sprintf("Active version: %d (was %d).", msg.value.Active, t.list.value.Active)
		}
		fx.notice = newNotice(text, levelOK)
		return t.Load()
	}
	return nil
}

func (t *versionsTab) Key(name string) tea.Cmd {
	switch name {
	case "up", "k":
		t.move(-1)
	case "down", "j":
		t.move(1)
	}
	return nil
}

func (t *versionsTab) move(d int) {
	t.cursor = clamp(t.cursor+d, 0, max(len(t.list.value.Items)-1, 0))
}

func (t *versionsTab) keepCursor() {
	t.cursor = clamp(t.cursor, 0, max(len(t.list.value.Items)-1, 0))
}

func (t versionsTab) View(theme style.Theme, width, rows int) []string {
	items := t.list.value.Items
	switch {
	case !t.list.loaded && t.list.err != nil:
		return errorLines(theme, t.list.err, width)
	case !t.list.loaded:
		return []string{theme.Muted("Loading versions…")}
	case len(items) == 0:
		return []string{theme.Muted(format.Truncate(versionsEmptyText, width))}
	}
	cursor := clamp(t.cursor, 0, len(items)-1)
	detail := versionDetail(theme, items[cursor], width)
	lines := []string{theme.Muted(format.Truncate(format.VersionsNote, width)), ""}
	header, body := tableLines(format.VersionHeaders(), format.VersionRows(items), width)
	visible := rows - len(lines) - 2 - len(detail)
	start, end := window(len(body), cursor, visible)
	lines = append(lines, "  "+theme.Strong(header))
	for i := start; i < end; i++ {
		lines = append(lines, cursorPrefix(theme, i == cursor)+body[i])
	}
	lines = append(lines, "")
	return append(lines, detail...)
}

func versionDetail(theme style.Theme, v api.Version, width int) []string {
	title := fmt.Sprintf("Version %s, %s, created %s", format.VersionLabel(v), format.VersionStatus(v.Status), format.Stamp(v.CreatedAt))
	names := format.FieldNames(v.Fields)
	labelWidth := fieldLabelWidth
	for _, name := range names {
		labelWidth = max(labelWidth, min(len(name)+1, fieldLabelMax))
	}
	lines := []string{theme.Strong(format.Truncate(title, width))}
	for _, name := range names {
		value := v.Fields[name]
		text := format.Pad(format.Metric(&value), 9) + format.Bar(&value, fieldBarWidth)
		lines = append(lines, theme.Muted(format.Pad(name, labelWidth))+format.Truncate(text, width-labelWidth))
	}
	lines = append(lines, theme.Muted(format.Pad("Test", labelWidth))+format.Truncate(format.TestSummary(v.Test), width-labelWidth))
	execution := fmt.Sprintf("%s, %s, %s, validation with %s",
		format.Count(v.Steps, "step", "steps"),
		format.Count(v.LLMCalls, "model call", "model calls"),
		format.Money(v.CostUSD),
		format.Count(v.ValidationExamples, "example", "examples"),
	)
	lines = append(lines, theme.Muted(format.Pad("Execution", labelWidth))+format.Truncate(execution, width-labelWidth))
	return lines
}

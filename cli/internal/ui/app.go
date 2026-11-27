package ui

import (
	"context"
	"fmt"
	"strings"

	tea "github.com/charmbracelet/bubbletea"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
	"rsi-cli/internal/style"
)

type Tab int

const (
	tabConsole Tab = iota
	tabVersions
	tabRuns
	tabAudit
	tabChat
)

var tabLabels = [...]string{"Console", "Versions", "Runs", "Audit", "Chat"}

const (
	chromeRows  = 7
	unboundRows = 1000
	minBodyRows = 3
)

type Model struct {
	theme    style.Theme
	width    int
	height   int
	tab      Tab
	prev     Tab
	confirm  bool
	notice   notice
	console  consoleTab
	versions versionsTab
	runs     runsTab
	audit    auditTab
	chat     chatTab
}

func New(client *api.Client, theme style.Theme) Model {
	return Model{
		theme:    theme,
		console:  newConsoleTab(client),
		versions: newVersionsTab(client),
		runs:     newRunsTab(client),
		audit:    newAuditTab(client),
		chat:     newChatTab(client),
	}
}

func Run(ctx context.Context, client *api.Client, theme style.Theme) error {
	_, err := tea.NewProgram(New(client, theme), tea.WithAltScreen(), tea.WithContext(ctx)).Run()
	return err
}

func (m Model) Init() tea.Cmd {
	return tea.Batch(m.console.Load(), m.versions.Load(), m.runs.Load())
}

func (m Model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	switch msg := msg.(type) {
	case tea.WindowSizeMsg:
		m.width = min(msg.Width, format.MaxWidth)
		m.height = msg.Height
		m.chat.Resize(m.contentWidth())
		return m, nil
	case tea.KeyMsg:
		return m.key(msg)
	}
	cmd := m.route(msg)
	return m, cmd
}

func (m Model) View() string {
	width := m.contentWidth()
	lines := []string{m.header(), m.tabBar(), ""}
	lines = append(lines, m.body(width, m.bodyRows())...)
	lines = append(lines, "")
	lines = append(lines, m.noticeLines(width)...)
	lines = append(lines, m.theme.Muted(format.Truncate(m.help(), width)))
	return strings.Join(lines, "\n")
}

func (m Model) contentWidth() int {
	if m.width <= 0 {
		return format.MaxWidth
	}
	return m.width
}

func (m Model) bodyRows() int {
	if m.height <= 0 {
		return unboundRows
	}
	return max(m.height-chromeRows, minBodyRows)
}

func (m Model) header() string {
	line := m.theme.Strong("ris")
	if m.console.health.loaded {
		h := m.console.health.value
		line += "  " + m.theme.Muted(format.Truncate(h.Model.Name+", mode "+h.Model.Mode, m.contentWidth()-5))
	}
	return line
}

func (m Model) tabBar() string {
	parts := make([]string, 0, len(tabLabels))
	for i, label := range tabLabels {
		parts = append(parts, m.theme.Tab(fmt.Sprintf("%d %s", i+1, label), Tab(i) == m.tab))
	}
	return strings.Join(parts, "")
}

func (m Model) body(width, rows int) []string {
	var lines []string
	switch m.tab {
	case tabConsole:
		lines = m.console.View(m.theme, m.versions.list, width)
	case tabVersions:
		lines = m.versions.View(m.theme, width, rows)
	case tabRuns:
		lines = m.runs.View(m.theme, width, rows)
	case tabAudit:
		lines = m.audit.View(m.theme, width, rows)
	case tabChat:
		lines = m.chat.View(m.theme, width, rows)
	}
	if len(lines) > rows {
		lines = lines[:rows]
	}
	return lines
}

func (m Model) noticeLines(width int) []string {
	n := m.notice
	if m.confirm {
		n = notice{
			text:  "Undo the last improvement. Active version: " + activeText(m.versions.list) + ". Press y to confirm or n to cancel.",
			level: levelAsk,
		}
	}
	if n.text == "" {
		return []string{"", ""}
	}
	text := format.Truncate(n.text, width)
	var first string
	switch n.level {
	case levelError, levelAsk:
		first = m.theme.Strong(text)
	case levelOK:
		first = m.theme.Accent(text)
	default:
		first = text
	}
	hint := ""
	if n.hint != "" {
		hint = m.theme.Muted(format.Truncate(n.hint, width))
	}
	return []string{first, hint}
}

func (m Model) help() string {
	switch {
	case m.confirm:
		return "y deshace · n o esc cancela"
	case m.tab == tabChat:
		return "enter sends · esc back · ctrl+c quits"
	case m.tab == tabConsole:
		return "1-5 tabs · r reload · l run · u undo · v verify · q quit"
	}
	return "↑/↓ move · 1-5 tabs · r reload · l run · u undo · v verify · q quit"
}

func (m Model) key(msg tea.KeyMsg) (tea.Model, tea.Cmd) {
	name := msg.String()
	if name == "ctrl+c" {
		return m, tea.Quit
	}
	if m.confirm {
		return m.confirmKey(name)
	}
	if m.tab == tabChat {
		if name == "esc" {
			cmd := m.show(m.backTarget())
			return m, cmd
		}
		var fx effects
		cmd := m.chat.Key(msg, &fx)
		applied := m.apply(fx)
		return m, tea.Batch(cmd, applied)
	}
	switch name {
	case "q":
		return m, tea.Quit
	case "1", "2", "3", "4", "5":
		target := Tab(name[0] - '1')
		if target == m.tab {
			return m, nil
		}
		if target == tabChat {
			m.prev = m.tab
		}
		cmd := m.show(target)
		return m, cmd
	case "r":
		cmd := m.reload()
		return m, cmd
	case "l":
		m.notice = notice{text: "Starting the run…", level: levelInfo}
		cmd := m.runs.Launch()
		return m, cmd
	case "u":
		m.confirm = true
		return m, nil
	case "v":
		cmd := m.verify()
		return m, cmd
	case "up", "k", "down", "j":
		cmd := m.moveCursor(name)
		return m, cmd
	}
	return m, nil
}

func (m Model) confirmKey(name string) (tea.Model, tea.Cmd) {
	switch name {
	case "y":
		m.confirm = false
		m.notice = notice{text: "Undoing the last improvement…", level: levelInfo}
		cmd := m.versions.Undo()
		return m, cmd
	case "n", "esc":
		m.confirm = false
		m.notice = notice{text: "Cancelled. No version was undone.", level: levelInfo}
	case "q":
		return m, tea.Quit
	}
	return m, nil
}

func (m Model) backTarget() Tab {
	if m.prev == tabChat {
		return tabConsole
	}
	return m.prev
}

func (m *Model) route(msg tea.Msg) tea.Cmd {
	var fx effects
	var cmd tea.Cmd
	switch msg.(type) {
	case healthMsg, datasetMsg:
		cmd = m.console.Update(msg)
	case versionsMsg, undoMsg:
		cmd = m.versions.Update(msg, &fx)
	case runsMsg, runMsg, runStartedMsg, pollMsg:
		cmd = m.runs.Update(msg, &fx)
	case auditMsg, verifyMsg:
		cmd = m.audit.Update(msg, &fx)
	case chatMsg:
		cmd = m.chat.Update(msg, &fx)
	default:
		return nil
	}
	return tea.Batch(cmd, m.apply(fx))
}

func (m *Model) apply(fx effects) tea.Cmd {
	if fx.notice != nil {
		m.notice = *fx.notice
	}
	var cmds []tea.Cmd
	if fx.showRuns {
		cmds = append(cmds, m.show(tabRuns))
	}
	if fx.reloadVersions {
		cmds = append(cmds, m.versions.Load())
	}
	return tea.Batch(cmds...)
}

func (m *Model) show(t Tab) tea.Cmd {
	m.tab = t
	m.chat.Focus(t == tabChat)
	return m.ensure(t)
}

func (m *Model) ensure(t Tab) tea.Cmd {
	switch t {
	case tabVersions:
		if m.versions.list.idle() {
			return m.versions.Load()
		}
	case tabRuns:
		if m.runs.list.idle() {
			return m.runs.Load()
		}
	case tabAudit:
		if m.audit.list.idle() {
			return m.audit.Load()
		}
	}
	return nil
}

func (m *Model) reload() tea.Cmd {
	switch m.tab {
	case tabConsole:
		return tea.Batch(m.console.Load(), m.versions.Load())
	case tabVersions:
		return m.versions.Load()
	case tabRuns:
		return m.runs.Load()
	case tabAudit:
		return m.audit.Load()
	}
	return nil
}

func (m *Model) moveCursor(name string) tea.Cmd {
	switch m.tab {
	case tabVersions:
		return m.versions.Key(name)
	case tabRuns:
		return m.runs.Key(name)
	case tabAudit:
		return m.audit.Key(name)
	}
	return nil
}

func (m *Model) verify() tea.Cmd {
	cmd := m.show(tabAudit)
	return tea.Batch(cmd, m.audit.Verify())
}

package ui

import (
	"fmt"

	tea "github.com/charmbracelet/bubbletea"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
	"rsi-cli/internal/style"
)

const (
	auditEmptyText  = "The audit log is empty. ris actions will appear here."
	auditPendingTxt = "Verification pending. Press v to check that the chain is intact."
)

type auditTab struct {
	client *api.Client
	list   loadState[api.AuditList]
	verify loadState[api.AuditVerify]
	offset int
}

func newAuditTab(client *api.Client) auditTab {
	return auditTab{client: client}
}

func (t *auditTab) Load() tea.Cmd {
	t.list = t.list.begin()
	return fetchAudit(t.client)
}

func (t *auditTab) Verify() tea.Cmd {
	t.verify = t.verify.begin()
	return verifyAudit(t.client)
}

func (t *auditTab) Update(msg tea.Msg, fx *effects) tea.Cmd {
	switch msg := msg.(type) {
	case auditMsg:
		t.list = t.list.finish(msg.value, msg.err)
	case verifyMsg:
		t.verify = t.verify.finish(msg.value, msg.err)
		if msg.err != nil {
			n := errorNotice(msg.err)
			fx.notice = &n
		}
	}
	return nil
}

func (t *auditTab) Key(name string) tea.Cmd {
	switch name {
	case "up", "k":
		t.scroll(-1)
	case "down", "j":
		t.scroll(1)
	}
	return nil
}

func (t *auditTab) scroll(d int) {
	t.offset = clamp(t.offset+d, 0, max(len(t.list.value.Items)-1, 0))
}

func (t auditTab) View(theme style.Theme, width, rows int) []string {
	switch {
	case !t.list.loaded && t.list.err != nil:
		return errorLines(theme, t.list.err, width)
	case !t.list.loaded:
		return []string{theme.Muted("Loading the audit log…")}
	}
	items := t.list.value.Items
	summary := fmt.Sprintf("Head: %s. %s.", format.Head(t.list.value.Head), format.Count(len(items), "entry", "entries"))
	lines := []string{theme.Muted(format.Truncate(summary, width))}
	lines = append(lines, t.verifyLines(theme, width)...)
	lines = append(lines, "")
	if len(items) == 0 {
		return append(lines, theme.Muted(format.Truncate(auditEmptyText, width)))
	}
	header, body := tableLines(format.AuditHeaders(), format.AuditRows(items), width)
	visible := max(rows-len(lines)-1, 1)
	start := clamp(t.offset, 0, max(len(body)-visible, 0))
	end := min(start+visible, len(body))
	lines = append(lines, "  "+theme.Strong(header))
	for _, row := range body[start:end] {
		lines = append(lines, "  "+row)
	}
	return lines
}

func (t auditTab) verifyLines(theme style.Theme, width int) []string {
	switch {
	case t.verify.loading:
		return []string{theme.Muted("Verifying the chain…")}
	case t.verify.err != nil:
		return errorLines(theme, t.verify.err, width)
	case !t.verify.loaded:
		return []string{theme.Muted(format.Truncate(auditPendingTxt, width))}
	case t.verify.value.Valid:
		text := "Valid chain: " + format.Count(t.verify.value.Entries, "entry", "entries") + "."
		return []string{theme.Accent(format.Truncate(text, width))}
	}
	text := "Broken chain. The server did not say which entry."
	if t.verify.value.BrokenAt != nil {
		text = fmt.Sprintf("Broken chain at entry %d. The history is not reliable from that entry.", *t.verify.value.BrokenAt)
	}
	return []string{theme.Strong(format.Truncate(text, width))}
}

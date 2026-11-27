package ui

import (
	"fmt"

	tea "github.com/charmbracelet/bubbletea"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
	"rsi-cli/internal/style"
)

const (
	runsEmptyText  = "No runs yet. Press l to start a run with 2 rounds and 6 candidates per round."
	runWatchText   = "En marcha. Se actualiza cada 1,5 s."
	runListMaxRows = 8
	runListMinRows = 3
)

type runsTab struct {
	client  *api.Client
	list    loadState[api.RunList]
	selID   string
	detail  loadState[api.Run]
	watch   string
	ticking bool
}

func newRunsTab(client *api.Client) runsTab {
	return runsTab{client: client, list: loadState[api.RunList]{}.begin()}
}

func (t *runsTab) Load() tea.Cmd {
	t.list = t.list.begin()
	return fetchRuns(t.client)
}

func (t *runsTab) Launch() tea.Cmd {
	return startRun(t.client)
}

func (t *runsTab) Update(msg tea.Msg, fx *effects) tea.Cmd {
	switch msg := msg.(type) {
	case runsMsg:
		return t.onList(msg, fx)
	case runMsg:
		t.onDetail(msg)
	case runStartedMsg:
		return t.onStarted(msg, fx)
	case pollMsg:
		t.ticking = false
		return fetchRuns(t.client)
	}
	return nil
}

func (t *runsTab) Key(name string) tea.Cmd {
	switch name {
	case "up", "k":
		return t.moveSelection(-1)
	case "down", "j":
		return t.moveSelection(1)
	}
	return nil
}

func (t *runsTab) onList(msg runsMsg, fx *effects) tea.Cmd {
	t.list = t.list.finish(msg.value, msg.err)
	if t.selID == "" && len(t.list.value.Items) > 0 {
		t.selID = t.list.value.Items[0].ID
	}
	var cmds []tea.Cmd
	if t.watch != "" {
		if s := t.find(t.watch); s != nil && !s.InProgress() {
			fx.notice = finishedNotice(*s)
			fx.reloadVersions = true
			t.watch = ""
		}
	}
	if id := t.selID; id != "" {
		if t.detail.value.ID != id {
			t.detail = loadState[api.Run]{}.begin()
			cmds = append(cmds, fetchRun(t.client, id))
		} else if s := t.find(id); s != nil && s.InProgress() {
			cmds = append(cmds, fetchRun(t.client, id))
		}
	}
	if t.anyInProgress() && !t.ticking {
		t.ticking = true
		cmds = append(cmds, tick())
	}
	return tea.Batch(cmds...)
}

func (t *runsTab) onDetail(msg runMsg) {
	if msg.id != t.selID {
		return
	}
	t.detail = t.detail.finish(msg.value, msg.err)
}

func (t *runsTab) onStarted(msg runStartedMsg, fx *effects) tea.Cmd {
	if msg.err != nil {
		n := errorNotice(msg.err)
		fx.notice = &n
		return nil
	}
	created := msg.value
	t.watch = created.ID
	t.selID = created.ID
	t.detail = loadState[api.Run]{}.begin()
	fx.notice = newNotice(fmt.Sprintf("Run %s %s: %s, %s per round.",
		created.ID,
		format.RunStatus(created.Status),
		format.Count(launchRounds, "round", "rounds"),
		format.Count(launchCandidates, "candidate", "candidates"),
	), levelOK)
	fx.showRuns = true
	cmds := []tea.Cmd{fetchRuns(t.client), fetchRun(t.client, created.ID)}
	if !t.ticking {
		t.ticking = true
		cmds = append(cmds, tick())
	}
	return tea.Batch(cmds...)
}

func (t *runsTab) moveSelection(d int) tea.Cmd {
	items := t.list.value.Items
	if len(items) == 0 {
		return nil
	}
	idx := t.index()
	if idx < 0 {
		idx = 0
	} else {
		idx = clamp(idx+d, 0, len(items)-1)
	}
	t.selID = items[idx].ID
	t.detail = loadState[api.Run]{}.begin()
	return fetchRun(t.client, t.selID)
}

func (t runsTab) index() int {
	for i, item := range t.list.value.Items {
		if item.ID == t.selID {
			return i
		}
	}
	return -1
}

func (t runsTab) find(id string) *api.RunSummary {
	for i := range t.list.value.Items {
		if t.list.value.Items[i].ID == id {
			return &t.list.value.Items[i]
		}
	}
	return nil
}

func (t runsTab) anyInProgress() bool {
	for _, item := range t.list.value.Items {
		if item.InProgress() {
			return true
		}
	}
	return false
}

func (t runsTab) View(theme style.Theme, width, rows int) []string {
	items := t.list.value.Items
	switch {
	case !t.list.loaded && t.list.err != nil:
		return errorLines(theme, t.list.err, width)
	case !t.list.loaded:
		return []string{theme.Muted("Loading runs…")}
	case len(items) == 0:
		return []string{theme.Muted(format.Truncate(runsEmptyText, width))}
	}
	var lines []string
	if t.list.err != nil {
		lines = append(lines, errorLines(theme, t.list.err, width)...)
	}
	selected := max(t.index(), 0)
	header, body := tableLines(format.RunHeaders(), format.RunRows(items), width)
	listRows := clamp(rows/3, runListMinRows, runListMaxRows)
	start, end := window(len(body), selected, listRows)
	lines = append(lines, "  "+theme.Strong(header))
	for i := start; i < end; i++ {
		lines = append(lines, cursorPrefix(theme, i == selected)+body[i])
	}
	lines = append(lines, "")
	return append(lines, t.detailLines(theme, width, rows-len(lines))...)
}

func (t runsTab) detailLines(theme style.Theme, width, budget int) []string {
	if t.selID == "" {
		return nil
	}
	if t.detail.value.ID != t.selID {
		if t.detail.err != nil {
			return errorLines(theme, t.detail.err, width)
		}
		return []string{theme.Muted("Loading the run…")}
	}
	run := t.detail.value
	var lines []string
	if t.detail.err != nil {
		lines = append(lines, errorLines(theme, t.detail.err, width)...)
	}
	title := fmt.Sprintf("%s, %s, baseline version %d, start %s", run.ID, format.RunStatus(run.Status), run.BaselineVersion, format.Stamp(run.StartedAt))
	lines = append(lines, theme.Strong(format.Truncate(title, width)))
	switch {
	case run.InProgress():
		lines = append(lines, theme.Muted(runWatchText))
	case run.Error != nil:
		text := "Error " + run.Error.Code + ": " + run.Error.Message
		lines = append(lines, theme.Strong(format.Truncate(text, width)))
	}
	if len(run.Rounds) > 0 {
		header, body := tableLines(format.CandidateHeaders(), format.CandidateRows(run.Rounds), width)
		room := max(budget-len(lines)-3, 1)
		shown := min(room, len(body))
		lines = append(lines, "  "+theme.Strong(header))
		for _, row := range body[:shown] {
			lines = append(lines, "  "+row)
		}
		if hidden := len(body) - shown; hidden > 0 {
			lines = append(lines, theme.Muted(format.Truncate("Not shown "+format.Count(hidden, "candidate", "candidates")+". Enlarge the window to see them.", width)))
		}
	}
	if run.Final != nil || run.Status == "finished" {
		lines = append(lines, theme.Muted(format.Truncate("Result: "+format.FinalSummary(run.Final)+".", width)))
	}
	return lines
}

func finishedNotice(s api.RunSummary) *notice {
	if s.Status == "finished" {
		return newNotice(fmt.Sprintf("Run %s finished: %s, %s.",
			s.ID,
			format.Count(s.Accepted, "accepted", "accepted"),
			format.Count(s.Rejected, "rejected", "rejected"),
		), levelOK)
	}
	return newNotice(fmt.Sprintf("Run %s %s.", s.ID, format.RunStatus(s.Status)), levelError)
}

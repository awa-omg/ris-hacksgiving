package ui

import (
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"

	tea "github.com/charmbracelet/bubbletea"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
	"rsi-cli/internal/style"
)

func plainTheme() style.Theme {
	return style.Detect(func(string) string { return "" }, false)
}

func newTestModel(t *testing.T, handler http.HandlerFunc) Model {
	t.Helper()
	srv := httptest.NewServer(handler)
	t.Cleanup(srv.Close)
	client, err := api.New(srv.URL)
	if err != nil {
		t.Fatalf("api.New: %v", err)
	}
	m := New(client, plainTheme())
	m, _ = apply(t, m, tea.WindowSizeMsg{Width: 100, Height: 40})
	return m
}

func apply(t *testing.T, m Model, msg tea.Msg) (Model, tea.Cmd) {
	t.Helper()
	next, cmd := m.Update(msg)
	model, ok := next.(Model)
	if !ok {
		t.Fatalf("Update returned %T, quiero ui.Model", next)
	}
	return model, cmd
}

func keyFor(k string) tea.KeyMsg {
	switch k {
	case "enter":
		return tea.KeyMsg{Type: tea.KeyEnter}
	case "esc":
		return tea.KeyMsg{Type: tea.KeyEsc}
	case "up":
		return tea.KeyMsg{Type: tea.KeyUp}
	case "down":
		return tea.KeyMsg{Type: tea.KeyDown}
	case "ctrl+c":
		return tea.KeyMsg{Type: tea.KeyCtrlC}
	}
	return tea.KeyMsg{Type: tea.KeyRunes, Runes: []rune(k)}
}

func press(t *testing.T, m Model, keys ...string) (Model, tea.Cmd) {
	t.Helper()
	var last tea.Cmd
	for _, k := range keys {
		m, last = apply(t, m, keyFor(k))
	}
	return m, last
}

func execute(cmd tea.Cmd) []tea.Msg {
	if cmd == nil {
		return nil
	}
	msg := cmd()
	if batch, ok := msg.(tea.BatchMsg); ok {
		var out []tea.Msg
		for _, sub := range batch {
			out = append(out, execute(sub)...)
		}
		return out
	}
	return []tea.Msg{msg}
}

func feed(t *testing.T, m Model, msgs []tea.Msg) Model {
	t.Helper()
	for _, msg := range msgs {
		m, _ = apply(t, m, msg)
	}
	return m
}

func mustContain(t *testing.T, view string, parts ...string) {
	t.Helper()
	for _, part := range parts {
		if !strings.Contains(view, part) {
			t.Errorf("la vista no contiene %q:\n%s", part, view)
		}
	}
}

func fixedVersions() api.VersionList {
	return api.VersionList{
		Active: 2,
		Items: []api.Version{
			{ID: 1, Name: "baseline", Status: "superseded", MacroAccuracy: ptrF(0.41), Fields: map[string]float64{"date": 0.6, "vendor": 0.2, "client": 0.5, "total": 0.3}, ValidationExamples: 40},
			{ID: 2, Name: "improvement", Status: "active", Parent: ptrI(1), Fields: map[string]float64{"vendor": 0.9}, ValidationExamples: 40, CostUSD: 0.02, Steps: 1, LLMCalls: 4},
		},
	}
}

func ptrF(v float64) *float64 {
	return &v
}

func ptrI(v int) *int {
	return &v
}

func TestInitialViewShowsLoadingAndCapsWidth(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	mustContain(t, m.View(), "Loading console…", "[1 Console]", "5 Chat")

	m, _ = apply(t, m, tea.WindowSizeMsg{Width: 180, Height: 30})
	if m.width != format.MaxWidth {
		t.Errorf("ancho = %d, quiero %d", m.width, format.MaxWidth)
	}
	for _, line := range strings.Split(m.View(), "\n") {
		if format.Width(line) > format.MaxWidth {
			t.Errorf("line of %d columns: %q", format.Width(line), line)
		}
	}
}

func TestNumberKeysSwitchTabsAndEscReturns(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = press(t, m, "2")
	if m.tab != tabVersions {
		t.Fatalf("tab = %d, quiero versiones", m.tab)
	}
	m, _ = press(t, m, "5")
	if m.tab != tabChat || m.prev != tabVersions {
		t.Fatalf("chat: tab=%d prev=%d", m.tab, m.prev)
	}
	m, _ = press(t, m, "esc")
	if m.tab != tabVersions {
		t.Errorf("esc must return to the previous tab, tab=%d", m.tab)
	}
	mustContain(t, m.View(), "[2 Versions]")
}

func TestQuitKeysAndTypingInChat(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	_, cmd := press(t, m, "q")
	if _, ok := execute(cmd)[0].(tea.QuitMsg); !ok {
		t.Errorf("q debe salir")
	}
	_, cmd = press(t, m, "ctrl+c")
	if _, ok := execute(cmd)[0].(tea.QuitMsg); !ok {
		t.Errorf("ctrl+c debe salir")
	}

	m, _ = press(t, m, "5", "q", "2", "r")
	if m.tab != tabChat {
		t.Errorf("in chat, number keys and q must be typed, tab=%d", m.tab)
	}
	if got := m.chat.input.Value(); got != "q2r" {
		t.Errorf("texto del chat = %q, quiero q2r", got)
	}
}

func TestConsoleShowsStatusOnceLoaded(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m = feed(t, m, []tea.Msg{
		healthMsg{value: api.Health{Version: "0.1.0", Model: api.Model{Name: "glm-5.3-flash", Mode: "gateway"}}},
		datasetMsg{value: api.Dataset{Name: "custodio-demo", Splits: api.Splits{Train: 60, Validation: 40, SealedTest: 200}, InboxFiles: 12}},
		versionsMsg{value: fixedVersions()},
	})
	mustContain(t, m.View(),
		"Active version",
		"2 · improvement",
		"Macro validation",
		"not measured",
		"glm-5.3-flash, mode gateway",
		"200 examples, not opened",
		"12 files",
	)
}

func TestConsoleErrorStateNamesCauseAndNextStep(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m = feed(t, m, []tea.Msg{
		healthMsg{err: &api.Error{Code: api.CodeUnavailable, Message: "could not connect to http://127.0.0.1:8080"}},
		datasetMsg{value: api.Dataset{Name: "custodio-demo"}},
		versionsMsg{value: fixedVersions()},
	})
	mustContain(t, m.View(),
		"Error unavailable: could not connect to http://127.0.0.1:8080",
		"Check that ris is running",
	)
}

func TestVersionsEmptyStateAndDetailWithNulls(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = press(t, m, "2")
	m = feed(t, m, []tea.Msg{versionsMsg{value: api.VersionList{}}})
	mustContain(t, m.View(), "No versions yet.")

	m = feed(t, m, []tea.Msg{versionsMsg{value: fixedVersions()}})
	mustContain(t, m.View(), "> 1", "Version 1 · baseline, superseded", "vendor", "not measured", "Test", "Execution")

	m, _ = press(t, m, "down")
	mustContain(t, m.View(), "> 2", "Version 2 · improvement, active", "1 step, 4 model calls")
}

func TestVersionsErrorStateShowsHint(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = press(t, m, "2")
	m = feed(t, m, []tea.Msg{versionsMsg{err: &api.Error{Code: api.CodeUnavailable, Message: "sin respuesta"}}})
	mustContain(t, m.View(), "Error unavailable: sin respuesta", "Check that ris is running")
}

func TestRunsLaunchFlowPostsContractBody(t *testing.T) {
	var mu sync.Mutex
	var body string
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost && r.URL.Path == "/api/runs" {
			data, _ := io.ReadAll(r.Body)
			mu.Lock()
			body = string(data)
			mu.Unlock()
			w.Header().Set("Content-Type", "application/json")
			w.WriteHeader(202)
			_, _ = io.WriteString(w, `{"id":"run-7","status":"queued"}`)
			return
		}
		http.NotFound(w, r)
	})
	m, _ = press(t, m, "3")
	m = feed(t, m, []tea.Msg{runsMsg{value: api.RunList{}}})
	mustContain(t, m.View(), "No runs yet.")

	m, cmd := press(t, m, "l")
	m = feed(t, m, execute(cmd))
	if m.tab != tabRuns {
		t.Errorf("after launching, the tab must be Runs, tab=%d", m.tab)
	}
	mu.Lock()
	defer mu.Unlock()
	if body != `{"rounds":2,"candidates_per_round":6}` {
		t.Errorf("cuerpo = %s", body)
	}
	mustContain(t, m.notice.text, "Run run-7 queued: 2 rounds, 6 candidates per round.")
	if m.runs.watch != "run-7" || m.runs.selID != "run-7" {
		t.Errorf("la run lanzada debe quedar seleccionada y seguida: watch=%q sel=%q", m.runs.watch, m.runs.selID)
	}
}

func TestRunDetailShowsCandidatesAndSinMedir(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = press(t, m, "3")
	m = feed(t, m, []tea.Msg{runsMsg{value: api.RunList{Items: []api.RunSummary{
		{ID: "run-1", Status: "finished", StartedAt: "2026-11-26T18:10:00Z", Accepted: 1, Rejected: 1},
	}}}})
	mustContain(t, m.View(), "run-1", "finished", "Loading the run…")

	run := api.Run{
		ID:              "run-1",
		Status:          "finished",
		StartedAt:       "2026-11-26T18:10:00Z",
		BaselineVersion: 1,
		Rounds: []api.Round{{
			Index: 1,
			Candidates: []api.Candidate{
				{Label: "orden de campos", MacroAccuracy: ptrF(0.52), Delta: ptrF(0.11), Decision: "accepted", Reason: "validated improvement"},
				{Label: "prompt largo", MacroAccuracy: nil, Delta: nil, Decision: "rejected", Reason: "not measured"},
			},
			AcceptedVersion: ptrI(2),
		}},
		Final: &api.Final{ActiveVersion: 2, Validation: api.Span{Baseline: ptrF(0.41), Active: ptrF(0.52)}},
	}
	m = feed(t, m, []tea.Msg{runMsg{id: "run-1", value: run}})
	mustContain(t, m.View(),
		"Round",
		"orden de campos",
		"+0.11",
		"not measured",
		"Result: active version 2, validation 0.41 to 0.52, sealed test not measured.",
	)
}

func TestFailedRunShowsErrorCode(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = press(t, m, "3")
	m = feed(t, m, []tea.Msg{runsMsg{value: api.RunList{Items: []api.RunSummary{{ID: "run-2", Status: "failed"}}}}})
	m = feed(t, m, []tea.Msg{runMsg{id: "run-2", value: api.Run{
		ID:     "run-2",
		Status: "failed",
		Error:  &api.RunError{Code: "unavailable", Message: "el modelo no responde"},
	}}})
	mustContain(t, m.View(), "failed", "Error unavailable: el modelo no responde")
}

func TestPollingRunsUntilFinishedThenNotifies(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = press(t, m, "3")
	m.runs.watch = "run-3"
	var cmd tea.Cmd
	m, cmd = apply(t, m, runsMsg{value: api.RunList{Items: []api.RunSummary{{ID: "run-3", Status: "running"}}}})
	if cmd == nil || !m.runs.ticking {
		t.Fatalf("una run running debe activer el sondeo: ticking=%v cmd=%v", m.runs.ticking, cmd)
	}

	m, cmd = apply(t, m, pollMsg{})
	if m.runs.ticking || cmd == nil {
		t.Errorf("tras el sondeo se pide la lista de nuevo: ticking=%v cmd=%v", m.runs.ticking, cmd)
	}

	m, _ = apply(t, m, runsMsg{value: api.RunList{Items: []api.RunSummary{{ID: "run-3", Status: "finished", Accepted: 1}}}})
	mustContain(t, m.notice.text, "Run run-3 finished: 1 accepted, 0 rejected.")
	if m.runs.watch != "" || m.runs.ticking {
		t.Errorf("al terminar deja de seguirse: watch=%q ticking=%v", m.runs.watch, m.runs.ticking)
	}
}

func TestUndoRequiresYesAndReportsResult(t *testing.T) {
	var mu sync.Mutex
	posts := 0
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost && r.URL.Path == "/api/versions/undo" {
			mu.Lock()
			posts++
			mu.Unlock()
			w.Header().Set("Content-Type", "application/json")
			_, _ = io.WriteString(w, `{"active":1}`)
			return
		}
		http.NotFound(w, r)
	})
	m = feed(t, m, []tea.Msg{versionsMsg{value: fixedVersions()}})

	m, _ = press(t, m, "u")
	if !m.confirm {
		t.Fatalf("u must ask for confirmation")
	}
	mustContain(t, m.View(), "Undo the last improvement. Active version: 2 · improvement.", "y deshace")

	m, cmd := press(t, m, "n")
	if m.confirm || cmd != nil {
		t.Errorf("n cancela sin llamar a la API")
	}
	mustContain(t, m.View(), "Cancelled. No version was undone.")

	m, _ = press(t, m, "u")
	m, cmd = press(t, m, "y")
	m = feed(t, m, execute(cmd))
	mu.Lock()
	defer mu.Unlock()
	if posts != 1 {
		t.Errorf("POST de deshacer = %d, quiero 1", posts)
	}
	mustContain(t, m.notice.text, "Active version: 1 (was 2).")
}

func TestUndoErrorShowsCodeAndHint(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m = feed(t, m, []tea.Msg{undoMsg{err: &api.Error{Code: api.CodeNothingToUndo, Message: "no hay nada que deshacer"}}})
	mustContain(t, m.View(), "Error nothing_to_undo: no hay nada que deshacer", "There is no improvement to undo")
}

func TestAuditVerifyFlow(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/audit":
			w.Header().Set("Content-Type", "application/json")
			_, _ = io.WriteString(w, `{"head":"ff00ee11dd22","items":[{"seq":1,"at":"2026-11-26T18:00:00Z","kind":"version.create","detail":{"name":"baseline"},"hash":"0123456789abcdef","prev_hash":null}]}`)
		case "/api/audit/verify":
			w.Header().Set("Content-Type", "application/json")
			_, _ = io.WriteString(w, `{"valid":true,"entries":42,"head":"ff00ee11dd22","broken_at":null}`)
		default:
			http.NotFound(w, r)
		}
	})
	m, cmd := press(t, m, "4")
	m = feed(t, m, execute(cmd))
	mustContain(t, m.View(), "Verification pending", "version.create", "Head: ff00ee11dd22. 1 entry.")

	m, cmd = press(t, m, "v")
	m = feed(t, m, execute(cmd))
	mustContain(t, m.View(), "Valid chain: 42 entries.")

	m = feed(t, m, []tea.Msg{verifyMsg{value: api.AuditVerify{Valid: false, Entries: 42, BrokenAt: ptrI(17)}}})
	mustContain(t, m.View(), "Broken chain at entry 17.")
}

func TestEmptyAuditStateExplainsWhatAppears(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = press(t, m, "4")
	m = feed(t, m, []tea.Msg{auditMsg{value: api.AuditList{}}})
	mustContain(t, m.View(), "The audit log is empty. ris actions will appear here.")
}

func TestChatSendsAndShowsReplyAndActions(t *testing.T) {
	var mu sync.Mutex
	var sent string
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost && r.URL.Path == "/api/chat/stream" {
			data, _ := io.ReadAll(r.Body)
			mu.Lock()
			sent = string(data)
			mu.Unlock()
			w.Header().Set("Content-Type", "text/event-stream")
			_, _ = io.WriteString(w, "data: {\"type\":\"tool_call\",\"id\":\"1\",\"name\":\"files.list\",\"arguments\":{}}\n\n")
			_, _ = io.WriteString(w, "data: {\"type\":\"tool_result\",\"id\":\"1\",\"name\":\"files.list\",\"ok\":true,\"summary\":\"12 files\",\"data\":null}\n\n")
			_, _ = io.WriteString(w, "data: {\"type\":\"content\",\"delta\":\"There are 12 files in the inbox.\"}\n\n")
			_, _ = io.WriteString(w, "data: {\"type\":\"done\",\"reply\":\"There are 12 files in the inbox.\",\"mode\":\"offline\",\"usage\":{}}\n\n")
			return
		}
		http.NotFound(w, r)
	})
	m, _ = press(t, m, "5")
	mustContain(t, m.View(), "No messages yet.", "> ")

	m, _ = press(t, m, "h", "o", "l", "a")
	m, cmd := press(t, m, "enter")
	if !m.chat.sending || m.chat.input.Value() != "" {
		t.Fatalf("al enviar debe quedar en espera y limpiar el campo")
	}
	m = feed(t, m, execute(cmd))
	mu.Lock()
	defer mu.Unlock()
	if sent != `{"message":"hola"}` {
		t.Errorf("cuerpo enviado = %s", sent)
	}
	mustContain(t, m.View(),
		"You",
		"hola",
		"ris",
		"There are 12 files in the inbox.",
		"[ok] files.list: 12 files",
		"Model mode: offline.",
	)
}

func TestChatErrorKeepsDraftAndReportsCode(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusServiceUnavailable)
	})
	m, _ = press(t, m, "5", "h", "o", "l", "a", "enter")
	m = feed(t, m, []tea.Msg{chatMsg{sent: "hola", err: &api.Error{Code: api.CodeUnavailable, Message: "sin respuesta"}}})
	if m.chat.input.Value() != "hola" || len(m.chat.entries) != 0 {
		t.Errorf("el borrador debe volver al campo: input=%q entries=%d", m.chat.input.Value(), len(m.chat.entries))
	}
	mustContain(t, m.View(), "Error unavailable: sin respuesta")
}

func TestChatRejectsEmptyAndBusySends(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, cmd := press(t, m, "5", "enter")
	if cmd != nil || m.notice.text != "Write a message before pressing enter." {
		t.Errorf("empty enter: cmd=%v aviso=%q", cmd, m.notice.text)
	}
	m.chat.sending = true
	m, cmd = press(t, m, "h", "enter")
	if cmd != nil || !strings.Contains(m.notice.text, "Wait for the previous reply") {
		t.Errorf("enter while sending: cmd=%v aviso=%q", cmd, m.notice.text)
	}
}

func TestReloadKeyRefetchesCurrentTab(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = press(t, m, "2")
	m = feed(t, m, []tea.Msg{versionsMsg{value: fixedVersions()}})
	m, cmd := press(t, m, "r")
	if cmd == nil || !m.versions.list.loading {
		t.Errorf("r debe volver a pedir las versiones")
	}
}

func TestEveryTabFitsSmallTerminal(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	m, _ = apply(t, m, tea.WindowSizeMsg{Width: 60, Height: 18})
	m = feed(t, m, []tea.Msg{
		healthMsg{value: api.Health{Model: api.Model{Name: "glm-5.3-flash", Mode: "gateway"}}},
		datasetMsg{value: api.Dataset{Name: "custodio-demo"}},
		versionsMsg{value: fixedVersions()},
		runsMsg{value: api.RunList{Items: []api.RunSummary{{ID: "run-1", Status: "finished", StartedAt: "2026-11-26T18:10:00Z"}}}},
		runMsg{id: "run-1", value: api.Run{ID: "run-1", Status: "finished", Rounds: []api.Round{{Index: 1, Candidates: []api.Candidate{{Label: strings.Repeat("etiqueta larga ", 6), Decision: "rejected", Reason: strings.Repeat("motivo ", 20)}}}}}},
		auditMsg{value: api.AuditList{Head: ptrS("ff00ee11dd22"), Items: []api.AuditEntry{{Seq: 1, At: "2026-11-26T18:00:00Z", Kind: "version.create", Detail: []byte(`{"name":"baseline"}`), Hash: "0123456789abcdef"}}}},
	})
	for _, key := range []string{"1", "2", "3", "4", "5"} {
		m, _ = press(t, m, key)
		view := m.View()
		lines := strings.Split(view, "\n")
		if len(lines) > 18 {
			t.Errorf("tab %s: %d lines in an 18-row terminal", key, len(lines))
		}
		for _, line := range lines {
			if format.Width(line) > 60 {
				t.Errorf("tab %s: line of %d columns: %q", key, format.Width(line), line)
			}
		}
	}
}

func ptrS(v string) *string {
	return &v
}

func TestHelpLinesFitWidth(t *testing.T) {
	m := newTestModel(t, func(w http.ResponseWriter, r *http.Request) {})
	for _, key := range []string{"1", "2", "3", "4", "5"} {
		m, _ = press(t, m, key)
		if w := format.Width(m.help()); w > format.MaxWidth {
			t.Errorf("tab %s help measures %d columns", key, w)
		}
	}
	m, _ = press(t, m, "u")
	if w := format.Width(m.help()); w > format.MaxWidth {
		t.Errorf("confirmation help measures %d columns", w)
	}
}

package command

import (
	"bytes"
	"context"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"rsi-cli/internal/api"
	"rsi-cli/internal/style"
)

const (
	healthBody   = `{"status":"ok","version":"0.1.0","model":{"name":"glm-5.3-flash","mode":"gateway"}}`
	datasetBody  = `{"name":"custodio-demo","splits":{"train":60,"validation":40,"sealed_test":200},"inbox_files":12,"sealed_test_opened":false}`
	versionsBody = `{"active":3,"items":[
{"id":1,"parent":null,"name":"baseline","created_at":"2026-11-26T18:00:00Z","status":"superseded","macro_accuracy":0.41,"exact_rate":0.1,"fields":{"date":0.6,"vendor":0.2,"client":0.5,"total":0.3},"steps":3,"llm_calls":0,"cost_usd":0.0,"validation_examples":40,"test":null},
{"id":3,"parent":1,"name":"improvement","created_at":"2026-11-26T19:00:00Z","status":"active","macro_accuracy":null,"exact_rate":null,"fields":{"date":null,"vendor":0.9,"client":0.5,"total":0.3},"steps":1,"llm_calls":4,"cost_usd":0.02,"validation_examples":40,"test":null}
]}`
)

func testEnv(t *testing.T, handler http.HandlerFunc, in string) (Env, *bytes.Buffer, *bytes.Buffer) {
	t.Helper()
	srv := httptest.NewServer(handler)
	t.Cleanup(srv.Close)
	client, err := api.New(srv.URL)
	if err != nil {
		t.Fatalf("api.New: %v", err)
	}
	out, errOut := &bytes.Buffer{}, &bytes.Buffer{}
	env := Env{
		API:   client,
		Out:   out,
		Err:   errOut,
		In:    strings.NewReader(in),
		Theme: style.Detect(func(string) string { return "" }, false),
		Poll:  time.Millisecond,
	}
	return env, out, errOut
}

func fixtures(w http.ResponseWriter, r *http.Request) bool {
	switch r.URL.Path {
	case "/api/health":
		reply(w, 200, healthBody)
	case "/api/dataset":
		reply(w, 200, datasetBody)
	case "/api/versions":
		reply(w, 200, versionsBody)
	default:
		return false
	}
	return true
}

func reply(w http.ResponseWriter, status int, body string) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_, _ = io.WriteString(w, body)
}

func mustContain(t *testing.T, text string, parts ...string) {
	t.Helper()
	for _, part := range parts {
		if !strings.Contains(text, part) {
			t.Errorf("la salida no contiene %q:\n%s", part, text)
		}
	}
}

func apiErrorOf(t *testing.T, err error) *api.Error {
	t.Helper()
	var apiErr *api.Error
	if !errors.As(err, &apiErr) {
		t.Fatalf("err = %v, quiero *api.Error", err)
	}
	return apiErr
}

func TestStatusShowsCountsAndModel(t *testing.T) {
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		if !fixtures(w, r) {
			http.NotFound(w, r)
		}
	}, "")
	if err := Status(context.Background(), env); err != nil {
		t.Fatalf("Status: %v", err)
	}
	mustContain(t, out.String(),
		"ris 0.1.0",
		"Active version",
		"3 · improvement",
		"Macro validation", "not measured",
		"Model",
		"glm-5.3-flash, mode gateway",
		"Training",
		"60 examples",
		"Sealed test",
		"200 examples, not opened",
		"Inbox",
		"12 files",
	)
}

func TestVersionsTableAndEmptyState(t *testing.T) {
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		if !fixtures(w, r) {
			http.NotFound(w, r)
		}
	}, "")
	if err := Versions(context.Background(), env); err != nil {
		t.Fatalf("Versions: %v", err)
	}
	mustContain(t, out.String(),
		"Active version: 3 · improvement",
		"ID  Name",
		"baseline",
		"superseded",
		"not measured",
	)

	empty, emptyOut, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, `{"active":0,"items":[]}`)
	}, "")
	if err := Versions(context.Background(), empty); err != nil {
		t.Fatalf("empty Versions: %v", err)
	}
	mustContain(t, emptyOut.String(), "No versions yet.")
}

func TestRunWithoutWatchPostsContractBody(t *testing.T) {
	var body string
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost && r.URL.Path == "/api/runs" {
			data, _ := io.ReadAll(r.Body)
			body = string(data)
			reply(w, 202, `{"id":"run-1","status":"queued"}`)
			return
		}
		http.NotFound(w, r)
	}, "")
	if err := Run(context.Background(), env, RunOptions{Rounds: 2, Candidates: 6}); err != nil {
		t.Fatalf("Run: %v", err)
	}
	if body != `{"rounds":2,"candidates_per_round":6}` {
		t.Errorf("cuerpo = %s", body)
	}
	mustContain(t, out.String(), "Run run-1 queued: 2 rounds, 6 candidates per round.", "Runs tab")
}

func TestRunWatchFollowsUntilFinished(t *testing.T) {
	var polls atomic.Int32
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		switch {
		case r.Method == http.MethodPost && r.URL.Path == "/api/runs":
			reply(w, 202, `{"id":"run-1","status":"queued"}`)
		case r.URL.Path == "/api/runs/run-1":
			switch polls.Add(1) {
			case 1:
				reply(w, 200, `{"id":"run-1","status":"queued","started_at":"2026-11-26T18:10:00Z","finished_at":null,"error":null,"baseline_version":1,"rounds":[],"final":null}`)
			case 2:
				reply(w, 200, `{"id":"run-1","status":"running","started_at":"2026-11-26T18:10:00Z","finished_at":null,"error":null,"baseline_version":1,"rounds":[{"index":1,"candidates":[{"label":"a","macro_accuracy":0.52,"delta":0.11,"llm_calls":2,"cost_usd":0.01,"decision":"accepted","reason":"improvement"},{"label":"b","macro_accuracy":0.4,"delta":-0.01,"llm_calls":1,"cost_usd":0.0,"decision":"rejected","reason":"sin improvement"}],"accepted_version":2}],"final":null}`)
			default:
				reply(w, 200, `{"id":"run-1","status":"finished","started_at":"2026-11-26T18:10:00Z","finished_at":"2026-11-26T18:12:00Z","error":null,"baseline_version":1,"rounds":[{"index":1,"candidates":[{"label":"a","macro_accuracy":0.52,"delta":0.11,"llm_calls":2,"cost_usd":0.01,"decision":"accepted","reason":"improvement"},{"label":"b","macro_accuracy":0.4,"delta":-0.01,"llm_calls":1,"cost_usd":0.0,"decision":"rejected","reason":"sin improvement"}],"accepted_version":2}],"final":{"active_version":2,"validation":{"baseline":0.41,"active":0.52},"test":null}}`)
			}
		default:
			http.NotFound(w, r)
		}
	}, "")
	if err := Run(context.Background(), env, RunOptions{Rounds: 2, Candidates: 6, Watch: true}); err != nil {
		t.Fatalf("Run --watch: %v", err)
	}
	text := out.String()
	mustContain(t, text,
		"Run run-1 queued: 2 rounds, 6 candidates per round.",
		"Status: queued.",
		"Status: running.",
		"Round 1 of 2: 2 candidates, 1 accepted (version 2).",
		"Status: finished.",
		"Run run-1 finished: 1 accepted, 1 rejected.",
		"Result: active version 2, validation 0.41 to 0.52, sealed test not measured.",
	)
	if strings.Count(text, "Round 1 of 2") != 1 {
		t.Errorf("cada round debe imprimirse una sola vez:\n%s", text)
	}
}

func TestRunWatchFailedRunReturnsAPIError(t *testing.T) {
	env, out, errOut := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		switch {
		case r.Method == http.MethodPost:
			reply(w, 202, `{"id":"run-2","status":"queued"}`)
		default:
			reply(w, 200, `{"id":"run-2","status":"failed","started_at":"2026-11-26T18:20:00Z","finished_at":"2026-11-26T18:21:00Z","error":{"code":"unavailable","message":"el modelo no responde"},"baseline_version":1,"rounds":[],"final":null}`)
		}
	}, "")
	err := Run(context.Background(), env, RunOptions{Rounds: 1, Candidates: 1, Watch: true})
	var exit ExitError
	if !errors.As(err, &exit) || exit.Code != 1 {
		t.Fatalf("err = %v, quiero ExitError{1}", err)
	}
	mustContain(t, out.String(), "Run run-2 failed.")
	mustContain(t, errOut.String(), "Error unavailable: el modelo no responde", "Check the server logs")
}

func TestRunWatchCancelStopsCleanly(t *testing.T) {
	seen := make(chan struct{}, 1)
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost {
			reply(w, 202, `{"id":"run-3","status":"running"}`)
			return
		}
		select {
		case seen <- struct{}{}:
		default:
		}
		reply(w, 200, `{"id":"run-3","status":"running","started_at":"2026-11-26T18:20:00Z","finished_at":null,"error":null,"baseline_version":1,"rounds":[],"final":null}`)
	}, "")
	env.Poll = time.Hour
	ctx, cancel := context.WithCancel(context.Background())
	go func() {
		<-seen
		cancel()
	}()
	err := Run(ctx, env, RunOptions{Rounds: 2, Candidates: 6, Watch: true})
	if !errors.Is(err, context.Canceled) {
		t.Fatalf("err = %v, quiero context.Canceled", err)
	}
	mustContain(t, out.String(), "Watch stopped. Run run-3 is still on the server.")
}

func TestRunPropagatesRunInProgress(t *testing.T) {
	env, _, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 409, `{"error":{"code":"run_in_progress","message":"ya hay una run en curso"}}`)
	}, "")
	err := Run(context.Background(), env, RunOptions{Rounds: 2, Candidates: 6})
	if apiErrorOf(t, err).Code != api.CodeRunInProgress {
		t.Errorf("err = %v", err)
	}
}

func undoHandler(posts *atomic.Int32) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		switch {
		case r.Method == http.MethodPost && r.URL.Path == "/api/versions/undo":
			posts.Add(1)
			reply(w, 200, `{"active":1}`)
		case r.URL.Path == "/api/versions":
			reply(w, 200, versionsBody)
		default:
			http.NotFound(w, r)
		}
	}
}

func TestUndoWithYesSkipsPrompt(t *testing.T) {
	var posts atomic.Int32
	env, out, _ := testEnv(t, undoHandler(&posts), "")
	if err := Undo(context.Background(), env, true); err != nil {
		t.Fatalf("Undo --yes: %v", err)
	}
	if posts.Load() != 1 {
		t.Errorf("POST de deshacer = %d, quiero 1", posts.Load())
	}
	mustContain(t, out.String(), "Active version: 1 (was 3).")
}

func TestUndoConfirmationAcceptsYes(t *testing.T) {
	for _, answer := range []string{"yes\n", "YES\n", "yes\n"} {
		var posts atomic.Int32
		env, out, _ := testEnv(t, undoHandler(&posts), answer)
		if err := Undo(context.Background(), env, false); err != nil {
			t.Fatalf("Undo con %q: %v", answer, err)
		}
		if posts.Load() != 1 {
			t.Errorf("with %q undo was not called", answer)
		}
		mustContain(t, out.String(), `Type "yes" to undo the last improvement`, "Active version: 1 (was 3).")
	}
}

func TestUndoConfirmationCancelsOnOtherAnswers(t *testing.T) {
	for _, answer := range []string{"no\n", "no answer\n", ""} {
		var posts atomic.Int32
		env, out, _ := testEnv(t, undoHandler(&posts), answer)
		err := Undo(context.Background(), env, false)
		var exit ExitError
		if !errors.As(err, &exit) || exit.Code != 1 {
			t.Errorf("con %q err = %v, quiero ExitError{1}", answer, err)
		}
		if posts.Load() != 0 {
			t.Errorf("con %q no debe deshacer", answer)
		}
		mustContain(t, out.String(), "Cancelled. No version was undone.")
	}
}

func TestUndoNothingToUndoIsAPIError(t *testing.T) {
	env, _, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost {
			reply(w, 409, `{"error":{"code":"nothing_to_undo","message":"no hay nada que deshacer"}}`)
			return
		}
		reply(w, 200, versionsBody)
	}, "")
	err := Undo(context.Background(), env, true)
	if apiErrorOf(t, err).Code != api.CodeNothingToUndo {
		t.Errorf("err = %v", err)
	}
}

func TestAuditListShowsHeadAndEntries(t *testing.T) {
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Query().Get("limit") != "50" {
			t.Errorf("limit = %q, quiero 50", r.URL.Query().Get("limit"))
		}
		reply(w, 200, `{"head":"3f2a1b9c0d4e5f60","items":[{"seq":1,"at":"2026-11-26T18:00:00Z","kind":"version.create","detail":{"name":"baseline"},"hash":"abcdef0123456789","prev_hash":null}]}`)
	}, "")
	if err := Audit(context.Background(), env, false, 50); err != nil {
		t.Fatalf("Audit: %v", err)
	}
	mustContain(t, out.String(), "Head: 3f2a1b9c0d4e. 1 entry.", "version.create", `{"name":"baseline"}`, "abcdef012345")
}

func TestAuditEmptyState(t *testing.T) {
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, `{"head":null,"items":[]}`)
	}, "")
	if err := Audit(context.Background(), env, false, 50); err != nil {
		t.Fatalf("empty Audit: %v", err)
	}
	mustContain(t, out.String(), "The audit log is empty.")
}

func TestAuditVerifyValidAndBroken(t *testing.T) {
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, `{"valid":true,"entries":42,"head":"ff00ee11dd22","broken_at":null}`)
	}, "")
	if err := Audit(context.Background(), env, true, 50); err != nil {
		t.Fatalf("valid verify: %v", err)
	}
	mustContain(t, out.String(), "Valid chain: 42 entries. Head: ff00ee11dd22.")

	broken, brokenOut, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, `{"valid":false,"entries":42,"head":null,"broken_at":17}`)
	}, "")
	err := Audit(context.Background(), broken, true, 50)
	var exit ExitError
	if !errors.As(err, &exit) || exit.Code != 1 {
		t.Errorf("verify rota err = %v, quiero ExitError{1}", err)
	}
	mustContain(t, brokenOut.String(), "Broken chain at entry 17.")
}

func TestChatPrintsReplyActionsAndMode(t *testing.T) {
	var got string
	env, out, _ := testEnv(t, func(w http.ResponseWriter, r *http.Request) {
		data, _ := io.ReadAll(r.Body)
		got = string(data)
		w.Header().Set("Content-Type", "text/event-stream")
		_, _ = io.WriteString(w, "data: {\"type\":\"tool_call\",\"id\":\"1\",\"name\":\"files.list\",\"arguments\":{}}\n\n")
		_, _ = io.WriteString(w, "data: {\"type\":\"tool_result\",\"id\":\"1\",\"name\":\"files.list\",\"ok\":true,\"summary\":\"12 files\",\"data\":null}\n\n")
		_, _ = io.WriteString(w, "data: {\"type\":\"tool_call\",\"id\":\"2\",\"name\":\"memory.write\",\"arguments\":{}}\n\n")
		_, _ = io.WriteString(w, "data: {\"type\":\"tool_result\",\"id\":\"2\",\"name\":\"memory.write\",\"ok\":false,\"summary\":\"\"}\n\n")
		_, _ = io.WriteString(w, "data: {\"type\":\"content\",\"delta\":\"There are 12 files in the inbox.\"}\n\n")
		_, _ = io.WriteString(w, "data: {\"type\":\"done\",\"reply\":\"There are 12 files in the inbox.\",\"mode\":\"offline\",\"usage\":{}}\n\n")
	}, "")
	if err := Chat(context.Background(), env, "how many files are there"); err != nil {
		t.Fatalf("Chat: %v", err)
	}
	if !strings.Contains(got, `"message":"how many files are there"`) {
		t.Errorf("body = %s", got)
	}
	mustContain(t, out.String(),
		"There are 12 files in the inbox.",
		"Actions:",
		"[ok] files.list: 12 files",
		"[error] memory.write",
		"Model mode: offline.",
	)
}

func TestUnavailableServerIsAPIError(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {}))
	addr := srv.URL
	srv.Close()
	client, err := api.New(addr)
	if err != nil {
		t.Fatalf("api.New: %v", err)
	}
	env := Env{API: client, Out: &bytes.Buffer{}, Err: &bytes.Buffer{}, Theme: style.Detect(func(string) string { return "" }, false)}
	err = Status(context.Background(), env)
	if apiErrorOf(t, err).Code != api.CodeUnavailable {
		t.Errorf("err = %v", err)
	}
}

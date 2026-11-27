package main

import (
	"bytes"
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"
)

const (
	healthBody   = `{"status":"ok","version":"0.1.0","model":{"name":"glm-5.3-flash","mode":"gateway"}}`
	datasetBody  = `{"name":"custodio-demo","splits":{"train":60,"validation":40,"sealed_test":200},"inbox_files":12,"sealed_test_opened":false}`
	versionsBody = `{"active":1,"items":[{"id":1,"parent":null,"name":"baseline","created_at":"2026-11-26T18:00:00Z","status":"active","macro_accuracy":0.41,"exact_rate":0.1,"fields":{"date":0.6,"vendor":0.2,"client":0.5,"total":0.3},"steps":3,"llm_calls":0,"cost_usd":0.0,"validation_examples":40,"test":null}]}`
)

type result struct {
	code int
	out  string
	err  string
}

type syncText struct {
	mu   sync.Mutex
	text string
}

func (s *syncText) set(text string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.text = text
}

func (s *syncText) get() string {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.text
}

func writeJSON(w http.ResponseWriter, status int, body string) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_, _ = io.WriteString(w, body)
}

func fixtures(w http.ResponseWriter, r *http.Request) bool {
	switch r.URL.Path {
	case "/api/health":
		writeJSON(w, 200, healthBody)
	case "/api/dataset":
		writeJSON(w, 200, datasetBody)
	case "/api/versions":
		writeJSON(w, 200, versionsBody)
	default:
		return false
	}
	return true
}

func serve(t *testing.T, handler http.HandlerFunc) string {
	t.Helper()
	srv := httptest.NewServer(handler)
	t.Cleanup(srv.Close)
	return srv.URL
}

func execute(ctx context.Context, t *testing.T, args []string, stdin string, env map[string]string, terminal bool) result {
	t.Helper()
	var out, errOut bytes.Buffer
	s := streams{
		in:       strings.NewReader(stdin),
		out:      &out,
		err:      &errOut,
		getenv:   func(key string) string { return env[key] },
		terminal: terminal,
		poll:     time.Millisecond,
	}
	code := run(ctx, args, s)
	return result{code: code, out: out.String(), err: errOut.String()}
}

func expectCode(t *testing.T, got result, want int) {
	t.Helper()
	if got.code != want {
		t.Fatalf("exit code = %d, quiero %d\nstdout:\n%s\nstderr:\n%s", got.code, want, got.out, got.err)
	}
}

func expectText(t *testing.T, text string, parts ...string) {
	t.Helper()
	for _, part := range parts {
		if !strings.Contains(text, part) {
			t.Errorf("falta %q en:\n%s", part, text)
		}
	}
}

func TestNoArgumentsWithoutTerminalShowsHelp(t *testing.T) {
	got := execute(context.Background(), t, nil, "", map[string]string{}, false)
	expectCode(t, got, 0)
	expectText(t, got.out, "Usage: ris [command]", "status", "chat \"<message>\"")
}

func TestDumbTerminalWithoutArgumentsExplainsFallback(t *testing.T) {
	got := execute(context.Background(), t, nil, "", map[string]string{"TERM": "dumb"}, true)
	expectCode(t, got, 0)
	expectText(t, got.out, "Usage: ris", "TERM=dumb does not support the interactive interface")
}

func TestHelpForms(t *testing.T) {
	expectCode(t, execute(context.Background(), t, []string{"help"}, "", nil, false), 0)
	expectCode(t, execute(context.Background(), t, []string{"--help"}, "", nil, false), 0)
	got := execute(context.Background(), t, []string{"run", "--help"}, "", nil, false)
	expectCode(t, got, 0)
	expectText(t, got.out, "--rounds N", "--candidates N", "--watch")
}

func TestUnknownCommandAndFlagsExitTwo(t *testing.T) {
	url := serve(t, func(w http.ResponseWriter, r *http.Request) { fixtures(w, r) })
	env := map[string]string{"RSI_URL": url}

	got := execute(context.Background(), t, []string{"borra"}, "", env, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "Unknown command: borra")

	got = execute(context.Background(), t, []string{"run", "--nope"}, "", env, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "Unknown option: --nope")

	got = execute(context.Background(), t, []string{"status", "extra"}, "", env, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "ris status no acepta argumentos")

	got = execute(context.Background(), t, []string{"run", "extra"}, "", env, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "ris run no acepta argumentos")
}

func TestInvalidRSIURLExitsTwo(t *testing.T) {
	got := execute(context.Background(), t, []string{"status"}, "", map[string]string{"RSI_URL": "ftp://x"}, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "RSI_URL")
}

func TestStatusPrintsSummary(t *testing.T) {
	url := serve(t, func(w http.ResponseWriter, r *http.Request) {
		if !fixtures(w, r) {
			http.NotFound(w, r)
		}
	})
	got := execute(context.Background(), t, []string{"status"}, "", map[string]string{"RSI_URL": url}, false)
	expectCode(t, got, 0)
	expectText(t, got.out, "ris 0.1.0", "glm-5.3-flash, mode gateway", "200 examples, not opened", "12 files")
}

func TestUnavailableServerExitsOneWithHint(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {}))
	url := srv.URL
	srv.Close()
	got := execute(context.Background(), t, []string{"status"}, "", map[string]string{"RSI_URL": url}, false)
	expectCode(t, got, 1)
	expectText(t, got.err, "Error unavailable: could not connect to "+url, "Check that ris is running")
}

func TestRunRejectsBadNumbers(t *testing.T) {
	env := map[string]string{"RSI_URL": "http://127.0.0.1:1"}
	got := execute(context.Background(), t, []string{"run", "--rounds", "0"}, "", env, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "--rounds must be an integer of at least 1.")

	got = execute(context.Background(), t, []string{"run", "--candidates", "abc"}, "", env, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "--candidates must be")
}

func TestRunAPIErrorExitsOneWithCodeAndHint(t *testing.T) {
	url := serve(t, func(w http.ResponseWriter, r *http.Request) {
		writeJSON(w, 409, `{"error":{"code":"run_in_progress","message":"ya hay una run en curso"}}`)
	})
	got := execute(context.Background(), t, []string{"run"}, "", map[string]string{"RSI_URL": url}, false)
	expectCode(t, got, 1)
	expectText(t, got.err, "Error run_in_progress: ya hay una run en curso", "Wait for the active run to finish")
}

func TestRunWatchFinishesWithZero(t *testing.T) {
	url := serve(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost {
			writeJSON(w, 202, `{"id":"run-9","status":"queued"}`)
			return
		}
		writeJSON(w, 200, `{"id":"run-9","status":"finished","started_at":"2026-11-26T18:10:00Z","finished_at":"2026-11-26T18:11:00Z","error":null,"baseline_version":1,"rounds":[],"final":null}`)
	})
	got := execute(context.Background(), t, []string{"run", "--watch", "--rounds", "1", "--candidates", "2"}, "", map[string]string{"RSI_URL": url}, false)
	expectCode(t, got, 0)
	expectText(t, got.out,
		"Run run-9 queued: 1 round, 2 candidates per round.",
		"Status: finished.",
		"Run run-9 finished: 0 accepted, 0 rejected.",
		"Result: no result yet.",
	)
}

func TestCanceledContextExitsInterrupted(t *testing.T) {
	url := serve(t, func(w http.ResponseWriter, r *http.Request) { fixtures(w, r) })
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	got := execute(ctx, t, []string{"status"}, "", map[string]string{"RSI_URL": url}, false)
	expectCode(t, got, 130)
	if strings.Contains(got.err, "Error") {
		t.Errorf("Ctrl+C no debe imprimir error: %q", got.err)
	}
}

func TestUndoNeedsConfirmationUnlessYes(t *testing.T) {
	var posts syncCounter
	url := serve(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost && r.URL.Path == "/api/versions/undo" {
			posts.inc()
			writeJSON(w, 200, `{"active":1}`)
			return
		}
		fixtures(w, r)
	})
	env := map[string]string{"RSI_URL": url}

	got := execute(context.Background(), t, []string{"undo"}, "no\n", env, false)
	expectCode(t, got, 1)
	expectText(t, got.out, "Cancelled. No version was undone.")
	if posts.value() != 0 {
		t.Errorf("con respuesta negativa no debe llamar a la API")
	}

	got = execute(context.Background(), t, []string{"undo"}, "yes\n", env, false)
	expectCode(t, got, 0)
	expectText(t, got.out, "Active version: 1 (was 1).")

	got = execute(context.Background(), t, []string{"undo", "--yes"}, "", env, false)
	expectCode(t, got, 0)
	if posts.value() != 2 {
		t.Errorf("POST de deshacer = %d, quiero 2", posts.value())
	}
}

type syncCounter struct {
	mu sync.Mutex
	n  int
}

func (c *syncCounter) inc() {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.n++
}

func (c *syncCounter) value() int {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.n
}

func TestAuditVerifyBrokenExitsOne(t *testing.T) {
	url := serve(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/api/audit/verify" {
			writeJSON(w, 200, `{"valid":false,"entries":42,"head":null,"broken_at":17}`)
			return
		}
		http.NotFound(w, r)
	})
	env := map[string]string{"RSI_URL": url}
	got := execute(context.Background(), t, []string{"audit", "--verify"}, "", env, false)
	expectCode(t, got, 1)
	expectText(t, got.out, "Broken chain at entry 17.")
}

func TestAuditListingAndLimitValidation(t *testing.T) {
	var limit syncText
	url := serve(t, func(w http.ResponseWriter, r *http.Request) {
		limit.set(r.URL.Query().Get("limit"))
		writeJSON(w, 200, `{"head":"ab12cd34ef56","items":[{"seq":1,"at":"2026-11-26T18:00:00Z","kind":"version.create","detail":{},"hash":"0123456789abcdef","prev_hash":null}]}`)
	})
	env := map[string]string{"RSI_URL": url}
	got := execute(context.Background(), t, []string{"audit", "--limit", "7"}, "", env, false)
	expectCode(t, got, 0)
	if limit.get() != "7" {
		t.Errorf("limit enviado = %q, quiero 7", limit.get())
	}
	expectText(t, got.out, "Head: ab12cd34ef56. 1 entry.", "version.create")

	got = execute(context.Background(), t, []string{"audit", "--limit", "0"}, "", env, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "--limit must be")
}

func TestChatRequiresMessageAndJoinsWords(t *testing.T) {
	var sent syncText
	url := serve(t, func(w http.ResponseWriter, r *http.Request) {
		data, _ := io.ReadAll(r.Body)
		sent.set(string(data))
		w.Header().Set("Content-Type", "text/event-stream")
		_, _ = io.WriteString(w, "data: {\"type\":\"content\",\"delta\":\"Done.\"}\n\n")
		_, _ = io.WriteString(w, "data: {\"type\":\"done\",\"reply\":\"Done.\",\"mode\":\"gateway\",\"usage\":{}}\n\n")
	})
	env := map[string]string{"RSI_URL": url}

	got := execute(context.Background(), t, []string{"chat"}, "", env, false)
	expectCode(t, got, 2)
	expectText(t, got.err, "Missing message")

	got = execute(context.Background(), t, []string{"chat", "hola", "que", "tal"}, "", env, false)
	expectCode(t, got, 0)
	if !strings.Contains(sent.get(), `"message":"hola que tal"`) {
		t.Errorf("mensaje enviado = %s", sent.get())
	}
	expectText(t, got.out, "Done.", "Model mode: gateway.")
}

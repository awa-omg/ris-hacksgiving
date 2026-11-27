package api

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

const versionsBody = `{"active":3,"items":[
{"id":1,"parent":null,"name":"baseline","created_at":"2026-11-26T18:00:00Z","status":"superseded","macro_accuracy":0.41,"exact_rate":0.1,"fields":{"date":0.6,"vendor":0.2,"client":0.5,"total":0.3},"steps":3,"llm_calls":0,"cost_usd":0.0,"validation_examples":40,"test":null},
{"id":3,"parent":2,"name":"improvement","created_at":"2026-11-26T19:00:00Z","status":"active","macro_accuracy":null,"exact_rate":null,"fields":{"date":null,"vendor":0.9,"client":0.5,"total":0.3},"steps":1,"llm_calls":4,"cost_usd":0.02,"validation_examples":40,"test":{"examples":200,"macro_accuracy":0.4,"exact_rate":0.1,"interval_95":{"lower":0.3,"upper":0.5}}}
]}`

func newTestClient(t *testing.T, handler http.HandlerFunc) *Client {
	t.Helper()
	srv := httptest.NewServer(handler)
	t.Cleanup(srv.Close)
	c, err := New(srv.URL)
	if err != nil {
		t.Fatalf("New(%q): %v", srv.URL, err)
	}
	return c
}

func reply(w http.ResponseWriter, status int, body string) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_, _ = io.WriteString(w, body)
}

func TestNewValidatesURL(t *testing.T) {
	for _, raw := range []string{"", "ftp://127.0.0.1:8080", "127.0.0.1:8080", "http://", "://bad"} {
		if _, err := New(raw); err == nil {
			t.Errorf("New(%q) returned no error", raw)
		}
	}
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/health" {
			http.NotFound(w, r)
			return
		}
		reply(w, 200, `{"status":"ok","version":"0.1.0","model":{"name":"m","mode":"offline"}}`)
	}))
	t.Cleanup(srv.Close)
	c, err := New(" " + srv.URL + "/ ")
	if err != nil {
		t.Fatalf("New con espacios y barra final: %v", err)
	}
	if _, err := c.Health(context.Background()); err != nil {
		t.Fatalf("Health tras normalizar la URL: %v", err)
	}
	if RequestTimeout != 10*time.Second {
		t.Errorf("RequestTimeout = %s, quiero 10s", RequestTimeout)
	}
}

func TestHealthAndDataset(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/health":
			reply(w, 200, `{"status":"ok","version":"0.1.0","model":{"name":"glm-5.3-flash","mode":"gateway"}}`)
		case "/api/dataset":
			reply(w, 200, `{"name":"custodio-demo","splits":{"train":60,"validation":40,"sealed_test":200},"inbox_files":12,"sealed_test_opened":false}`)
		default:
			http.NotFound(w, r)
		}
	})
	h, err := c.Health(context.Background())
	if err != nil {
		t.Fatalf("Health: %v", err)
	}
	if h.Version != "0.1.0" || h.Model.Name != "glm-5.3-flash" || h.Model.Mode != "gateway" {
		t.Errorf("Health = %+v", h)
	}
	d, err := c.Dataset(context.Background())
	if err != nil {
		t.Fatalf("Dataset: %v", err)
	}
	if d.Splits.Train != 60 || d.Splits.Validation != 40 || d.Splits.SealedTest != 200 || d.InboxFiles != 12 || d.SealedTestOpened {
		t.Errorf("Dataset = %+v", d)
	}
}

func TestVersionsKeepNullMetricsAsNil(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/versions" {
			http.NotFound(w, r)
			return
		}
		reply(w, 200, versionsBody)
	})
	list, err := c.Versions(context.Background())
	if err != nil {
		t.Fatalf("Versions: %v", err)
	}
	if list.Active != 3 || len(list.Items) != 2 {
		t.Fatalf("Versions = %+v", list)
	}
	baseline := list.Items[0]
	if baseline.Parent != nil || baseline.Test != nil || baseline.MacroAccuracy == nil || *baseline.MacroAccuracy != 0.41 {
		t.Errorf("baseline = %+v", baseline)
	}
	improvement := list.Items[1]
	if improvement.Parent == nil || *improvement.Parent != 2 {
		t.Errorf("parent de improvement = %v", improvement.Parent)
	}
	if improvement.MacroAccuracy != nil || improvement.ExactRate != nil || improvement.Fields["date"] != 0 {
		t.Errorf("null metrics must be nil: %+v", improvement)
	}
	if improvement.Fields["vendor"] != 0.9 {
		t.Errorf("fields.vendor = %v", improvement.Fields["vendor"])
	}
	if improvement.Test == nil || improvement.Test.Examples != 200 || improvement.Test.Interval95 == nil || *improvement.Test.Interval95.Lower != 0.3 {
		t.Errorf("test = %+v", improvement.Test)
	}
	if improvement.Status != "active" || baseline.Status == "active" {
		t.Errorf("status: improvement=%q baseline=%q", improvement.Status, baseline.Status)
	}
}

func TestVersionDetailIncludesSpec(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/versions/3" {
			http.NotFound(w, r)
			return
		}
		reply(w, 200, `{"id":3,"name":"improvement","status":"active","macro_accuracy":null,"fields":{},"spec":{"prompt":"v3"}}`)
	})
	detail, err := c.Version(context.Background(), 3)
	if err != nil {
		t.Fatalf("Version: %v", err)
	}
	if detail.ID != 3 || detail.Name != "improvement" {
		t.Errorf("detail = %+v", detail)
	}
	if !strings.Contains(string(detail.Spec), `"prompt":"v3"`) {
		t.Errorf("spec = %s", detail.Spec)
	}
}

func TestUndoPostsAndReturnsActive(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost || r.URL.Path != "/api/versions/undo" {
			http.NotFound(w, r)
			return
		}
		reply(w, 200, `{"active":2}`)
	})
	res, err := c.Undo(context.Background())
	if err != nil {
		t.Fatalf("Undo: %v", err)
	}
	if res.Active != 2 {
		t.Errorf("Undo.Active = %d, quiero 2", res.Active)
	}
}

func TestStartRunSendsContractBody(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost || r.URL.Path != "/api/runs" {
			http.NotFound(w, r)
			return
		}
		var body map[string]any
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			reply(w, 400, `{"error":{"code":"invalid_request","message":"invalid body"}}`)
			return
		}
		if body["rounds"] != float64(2) || body["candidates_per_round"] != float64(6) || len(body) != 2 {
			reply(w, 400, `{"error":{"code":"invalid_request","message":"cuerpo inesperado"}}`)
			return
		}
		reply(w, 202, `{"id":"run-1","status":"queued"}`)
	})
	created, err := c.StartRun(context.Background(), 2, 6)
	if err != nil {
		t.Fatalf("StartRun: %v", err)
	}
	if created.ID != "run-1" || created.Status != "queued" {
		t.Errorf("created = %+v", created)
	}
}

func TestRunsAndRunDetail(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/runs":
			reply(w, 200, `{"items":[{"id":"run-1","status":"finished","started_at":"2026-11-26T18:10:00Z","finished_at":"2026-11-26T18:12:00Z","accepted":1,"rejected":11}]}`)
		case "/api/runs/run-1":
			reply(w, 200, `{"id":"run-1","status":"finished","started_at":"2026-11-26T18:10:00Z","finished_at":"2026-11-26T18:12:00Z","error":null,"baseline_version":1,"rounds":[{"index":1,"candidates":[{"id":"c1","label":"orden de campos","macro_accuracy":0.52,"delta":0.11,"llm_calls":2,"cost_usd":0.01,"decision":"accepted","reason":"validated improvement"},{"id":2,"label":"not measured","macro_accuracy":null,"delta":null,"llm_calls":0,"cost_usd":0.0,"decision":"rejected","reason":""}],"accepted_version":2}],"final":{"active_version":2,"validation":{"baseline":0.41,"active":0.52},"test":null}}`)
		default:
			http.NotFound(w, r)
		}
	})
	list, err := c.Runs(context.Background())
	if err != nil {
		t.Fatalf("Runs: %v", err)
	}
	if len(list.Items) != 1 || list.Items[0].Accepted != 1 || list.Items[0].Rejected != 11 || list.Items[0].InProgress() {
		t.Errorf("Runs = %+v", list)
	}
	run, err := c.Run(context.Background(), "run-1")
	if err != nil {
		t.Fatalf("Run: %v", err)
	}
	if run.InProgress() || run.Error != nil || len(run.Rounds) != 1 {
		t.Fatalf("Run = %+v", run)
	}
	round := run.Rounds[0]
	if round.AcceptedVersion == nil || *round.AcceptedVersion != 2 {
		t.Errorf("accepted_version = %v", round.AcceptedVersion)
	}
	if round.Candidates[1].MacroAccuracy != nil || round.Candidates[1].Delta != nil {
		t.Errorf("candidate not measured must have nil metrics: %+v", round.Candidates[1])
	}
	if run.Final == nil || run.Final.ActiveVersion != 2 || run.Final.Validation.Active == nil || run.Final.Test != nil {
		t.Errorf("final = %+v", run.Final)
	}
}

func TestRunInProgressAndNullFinal(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, `{"id":"run-2","status":"running","started_at":"2026-11-26T18:20:00Z","finished_at":null,"error":null,"baseline_version":1,"rounds":[],"final":null}`)
	})
	run, err := c.Run(context.Background(), "run-2")
	if err != nil {
		t.Fatalf("Run: %v", err)
	}
	if !run.InProgress() || run.Final != nil || run.FinishedAt != nil {
		t.Errorf("Run = %+v", run)
	}
}

func TestFailedRunCarriesError(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, `{"id":"run-3","status":"failed","started_at":"2026-11-26T18:20:00Z","finished_at":"2026-11-26T18:21:00Z","error":{"code":"unavailable","message":"el modelo no responde"},"baseline_version":1,"rounds":[],"final":null}`)
	})
	run, err := c.Run(context.Background(), "run-3")
	if err != nil {
		t.Fatalf("Run: %v", err)
	}
	if run.Status != "failed" || run.Error == nil || run.Error.Code != "unavailable" || run.Error.Message != "el modelo no responde" {
		t.Errorf("Run = %+v", run)
	}
}

func TestAuditListSendsLimitAndKeepsNullHead(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/audit" || r.URL.Query().Get("limit") != "7" {
			reply(w, 400, `{"error":{"code":"invalid_request","message":"limit no recibido"}}`)
			return
		}
		reply(w, 200, `{"head":null,"items":[{"seq":1,"at":"2026-11-26T18:00:00Z","kind":"version.create","detail":{"name":"baseline"},"hash":"ab12","prev_hash":null}]}`)
	})
	list, err := c.Audit(context.Background(), 7)
	if err != nil {
		t.Fatalf("Audit: %v", err)
	}
	if list.Head != nil || len(list.Items) != 1 || list.Items[0].PrevHash != nil || list.Items[0].Seq != 1 {
		t.Errorf("Audit = %+v", list)
	}
	if string(list.Items[0].Detail) != `{"name":"baseline"}` {
		t.Errorf("detail = %s", list.Items[0].Detail)
	}
}

func TestVerifyAuditBroken(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/audit/verify" {
			http.NotFound(w, r)
			return
		}
		reply(w, 200, `{"valid":false,"entries":42,"head":"ff00","broken_at":17}`)
	})
	res, err := c.VerifyAudit(context.Background())
	if err != nil {
		t.Fatalf("VerifyAudit: %v", err)
	}
	if res.Valid || res.Entries != 42 || res.BrokenAt == nil || *res.BrokenAt != 17 || res.Head == nil {
		t.Errorf("VerifyAudit = %+v", res)
	}
}

func TestChatSendsMessageAndReadsActions(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost || r.URL.Path != "/api/chat/stream" {
			http.NotFound(w, r)
			return
		}
		var body chatRequest
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil || body.Message != "how many files are there" {
			reply(w, 400, `{"error":{"code":"invalid_request","message":"message missing"}}`)
			return
		}
		w.Header().Set("Content-Type", "text/event-stream")
		io.WriteString(w, "data: {\"type\":\"tool_call\",\"id\":\"1\",\"name\":\"files.list\",\"arguments\":{}}\n\n")
		io.WriteString(w, "data: {\"type\":\"tool_result\",\"id\":\"1\",\"name\":\"files.list\",\"ok\":true,\"summary\":\"12 files\",\"data\":null}\n\n")
		io.WriteString(w, "data: {\"type\":\"tool_call\",\"id\":\"2\",\"name\":\"memory.write\",\"arguments\":{}}\n\n")
		io.WriteString(w, "data: {\"type\":\"tool_result\",\"id\":\"2\",\"name\":\"memory.write\",\"ok\":false,\"summary\":\"\"}\n\n")
		io.WriteString(w, "data: {\"type\":\"content\",\"delta\":\"There are 12 files.\"}\n\n")
		io.WriteString(w, "data: {\"type\":\"done\",\"reply\":\"There are 12 files.\",\"mode\":\"offline\",\"usage\":{}}\n\n")
	})
	out, err := c.Chat(context.Background(), "how many files are there")
	if err != nil {
		t.Fatalf("Chat: %v", err)
	}
	if out.Reply != "There are 12 files." || out.Mode != "offline" || len(out.Actions) != 2 {
		t.Fatalf("Chat = %+v", out)
	}
	if !out.Actions[0].OK || out.Actions[1].OK || out.Actions[0].Summary != "12 files" {
		t.Errorf("actions = %+v", out.Actions)
	}
}

func TestErrorEnvelopes(t *testing.T) {
	cases := []struct {
		name    string
		status  int
		body    string
		code    string
		message string
	}{
		{"anidado", 409, `{"error":{"code":"run_in_progress","message":"ya hay una run"}}`, "run_in_progress", "ya hay una run"},
		{"plano", 404, `{"code":"not_found","message":"no existe"}`, "not_found", "no existe"},
		{"texto en error", 400, `{"error":"rounds debe ser positivo"}`, "invalid_request", "rounds debe ser positivo"},
		{"sin cuerpo 503", 503, ``, "unavailable", "the API responded with HTTP 503"},
		{"texto plano 500", 500, `boom`, "internal", "boom"},
		{"sin cuerpo 429", 429, ``, "rate_limited", "the API responded with HTTP 429"},
		{"sin cuerpo 422", 422, ``, "invalid_request", "the API responded with HTTP 422"},
		{"conflicto plano", 409, `{"error":{"code":"nothing_to_undo","message":"nada que deshacer"}}`, "nothing_to_undo", "nada que deshacer"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
				reply(w, tc.status, tc.body)
			})
			_, err := c.Health(context.Background())
			var apiErr *Error
			if !errors.As(err, &apiErr) {
				t.Fatalf("err = %v, quiero *api.Error", err)
			}
			if apiErr.Code != tc.code || apiErr.Message != tc.message || apiErr.Status != tc.status {
				t.Errorf("error = %+v, quiero code=%s message=%q status=%d", apiErr, tc.code, tc.message, tc.status)
			}
			if apiErr.Hint() == "" {
				t.Errorf("empty hint for %s", apiErr.Code)
			}
		})
	}
}

func TestMalformedSuccessBodyIsInternal(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, `{"status":`)
	})
	_, err := c.Health(context.Background())
	var apiErr *Error
	if !errors.As(err, &apiErr) || apiErr.Code != CodeInternal {
		t.Fatalf("err = %v, quiero code internal", err)
	}
}

func TestTimeoutIsUnavailable(t *testing.T) {
	release := make(chan struct{})
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		select {
		case <-r.Context().Done():
		case <-release:
		}
	}))
	t.Cleanup(srv.Close)
	t.Cleanup(func() { close(release) })
	c, err := New(srv.URL)
	if err != nil {
		t.Fatalf("New: %v", err)
	}
	c.timeout = 50 * time.Millisecond
	_, err = c.Health(context.Background())
	var apiErr *Error
	if !errors.As(err, &apiErr) || apiErr.Code != CodeUnavailable || !strings.Contains(apiErr.Message, "no response") {
		t.Fatalf("err = %v, quiero timeout", err)
	}
}

func TestConnectionRefusedIsUnavailable(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {}))
	addr := srv.URL
	srv.Close()
	c, err := New(addr)
	if err != nil {
		t.Fatalf("New: %v", err)
	}
	_, err = c.Health(context.Background())
	var apiErr *Error
	if !errors.As(err, &apiErr) || apiErr.Code != CodeUnavailable || !strings.Contains(apiErr.Message, addr) {
		t.Fatalf("err = %v, want unavailable with the address", err)
	}
}

func TestCanceledParentReturnsContextError(t *testing.T) {
	c := newTestClient(t, func(w http.ResponseWriter, r *http.Request) {
		reply(w, 200, `{}`)
	})
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	_, err := c.Health(ctx)
	if !errors.Is(err, context.Canceled) {
		t.Fatalf("err = %v, quiero context.Canceled", err)
	}
}

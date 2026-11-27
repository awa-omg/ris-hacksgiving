package format

import (
	"encoding/json"
	"strings"
	"testing"

	"rsi-cli/internal/api"
)

func sampleList() api.VersionList {
	return api.VersionList{
		Active: 3,
		Items: []api.Version{
			{ID: 1, Name: "baseline", Status: "superseded", MacroAccuracy: ptr(0.41), Fields: map[string]float64{"date": 0.6, "vendor": 0.2, "client": 0.5, "total": 0.3}},
			{ID: 3, Name: "improvement", Status: "active", Fields: map[string]float64{"vendor": 0.9}, ValidationExamples: 40},
		},
	}
}

func TestActiveVersion(t *testing.T) {
	if v := ActiveVersion(sampleList()); v == nil || v.ID != 3 {
		t.Errorf("ActiveVersion = %+v", v)
	}
	if v := ActiveVersion(api.VersionList{Active: 9}); v != nil {
		t.Errorf("ActiveVersion sin coincidencia = %+v", v)
	}
	if VersionLabel(api.Version{ID: 3, Name: "improvement"}) != "3 · improvement" {
		t.Errorf("VersionLabel incorrecto")
	}
}

func TestStatusLabels(t *testing.T) {
	cases := []struct {
		name string
		got  string
		want string
	}{
		{"empty run", RunStatus(""), "queued"},
		{"run queued", RunStatus("queued"), "queued"},
		{"run running", RunStatus("running"), "running"},
		{"run finished", RunStatus("finished"), "finished"},
		{"run failed", RunStatus("failed"), "failed"},
		{"version active", VersionStatus("active"), "active"},
		{"version superseded", VersionStatus("superseded"), "superseded"},
		{"accepted", Decision("accepted"), "accepted"},
		{"rejected", Decision("rejected"), "rejected"},
		{"desconocido", Decision("otro"), "otro"},
	}
	for _, tc := range cases {
		if tc.got != tc.want {
			t.Errorf("%s = %q, quiero %q", tc.name, tc.got, tc.want)
		}
	}
}

func TestHead(t *testing.T) {
	if Head(nil) != "none" {
		t.Errorf("Head(nil) = %q", Head(nil))
	}
	h := "3f2a1b9c0d4e5f60"
	if Head(&h) != "3f2a1b9c0d4e" {
		t.Errorf("Head = %q", Head(&h))
	}
}

func TestTestSummary(t *testing.T) {
	if got := TestSummary(nil); got != "not measured" {
		t.Errorf("TestSummary(nil) = %q", got)
	}
	got := TestSummary(&api.TestResult{
		Examples:      200,
		MacroAccuracy: ptr(0.4),
		ExactRate:     ptr(0.1),
		Interval95:    &api.Interval{Lower: ptr(0.3), Upper: ptr(0.5)},
	})
	want := "200 examples, macro 0.40, exact 0.10, 95% CI: 0.30 to 0.50"
	if got != want {
		t.Errorf("TestSummary = %q, quiero %q", got, want)
	}
	bare := TestSummary(&api.TestResult{Examples: 1})
	if bare != "1 example, macro not measured, exact not measured, 95% CI: not measured" {
		t.Errorf("TestSummary without metrics = %q", bare)
	}
}

func TestFinalSummary(t *testing.T) {
	if got := FinalSummary(nil); got != "no result yet" {
		t.Errorf("FinalSummary(nil) = %q", got)
	}
	noTest := FinalSummary(&api.Final{
		ActiveVersion: 3,
		Validation:    api.Span{Baseline: ptr(0.41), Active: ptr(0.88)},
	})
	if noTest != "active version 3, validation 0.41 to 0.88, sealed test not measured" {
		t.Errorf("FinalSummary sin prueba = %q", noTest)
	}
	withTest := FinalSummary(&api.Final{
		ActiveVersion: 3,
		Validation:    api.Span{Baseline: ptr(0.41)},
		Test: &api.FinalTest{
			BaselineMacroAccuracy: ptr(0.4),
			ActiveMacroAccuracy:   ptr(0.86),
			ActiveExactRate:       ptr(0.7),
			Interval95:            &api.Interval{Lower: ptr(0.8), Upper: ptr(0.9)},
			Examples:              200,
		},
	})
	if !strings.Contains(withTest, "validation not measured") || !strings.Contains(withTest, "baseline 0.40, active 0.86, exact 0.70, 95% CI: 0.80 to 0.90, 200 examples") {
		t.Errorf("FinalSummary con prueba = %q", withTest)
	}
}

func TestStatusRows(t *testing.T) {
	h := api.Health{Model: api.Model{Name: "glm-5.3-flash", Mode: "gateway"}}
	d := api.Dataset{
		Name:       "custodio-demo",
		Splits:     api.Splits{Train: 60, Validation: 40, SealedTest: 200},
		InboxFiles: 1,
	}
	rows := StatusRows(h, d, sampleList())
	got := map[string]string{}
	for _, p := range rows {
		got[p.Key] = p.Value
	}
	checks := map[string]string{
		"Active version":   "3 · improvement",
		"Macro validation": "not measured",
		"Version test":     "not measured",
		"Model":            "glm-5.3-flash, mode gateway",
		"Training":         "60 examples",
		"Validation":       "40 examples",
		"Sealed test":      "200 examples, not opened",
		"Inbox":            "1 file",
	}
	for key, want := range checks {
		if got[key] != want {
			t.Errorf("%s = %q, quiero %q", key, got[key], want)
		}
	}
	for _, p := range rows {
		if strings.Contains(p.Value, "custodio-demo") {
			t.Errorf("el estado no debe mostrar el nombre del dataset: %+v", p)
		}
	}
	d.SealedTestOpened = true
	reopened := map[string]string{}
	for _, p := range StatusRows(h, d, sampleList()) {
		reopened[p.Key] = p.Value
	}
	if reopened["Sealed test"] != "200 examples, open" {
		t.Errorf("prueba sellada abierta = %q", reopened["Sealed test"])
	}
	empty := StatusRows(h, d, api.VersionList{Active: 7})
	if empty[0].Value != "7" {
		t.Errorf("version active sin items = %q", empty[0].Value)
	}
}

func TestRowsShowNullMetricsAsMissing(t *testing.T) {
	rows := VersionRows(sampleList().Items)
	if len(rows) != 2 {
		t.Fatalf("filas = %d", len(rows))
	}
	improvement := rows[1]
	if improvement[3] != "not measured" || improvement[4] != "not measured" || improvement[5] != "vendor 0.90" || improvement[2] != "active" {
		t.Errorf("fila de improvement = %q", improvement)
	}
	if len(VersionHeaders()) != len(improvement) {
		t.Errorf("cabeceras y columnas no coinciden")
	}
}

func TestCandidateRowsNumberRounds(t *testing.T) {
	rounds := []api.Round{
		{Index: 1, Candidates: []api.Candidate{
			{Label: "orden de campos", MacroAccuracy: ptr(0.52), Delta: ptr(0.11), Decision: "accepted", Reason: ""},
			{Label: "", MacroAccuracy: nil, Delta: nil, Decision: "rejected", Reason: "sin improvement"},
		}},
		{Index: 2, Candidates: []api.Candidate{{Label: "x", Decision: "rejected"}}},
	}
	rows := CandidateRows(rounds)
	if len(rows) != 3 {
		t.Fatalf("filas = %d", len(rows))
	}
	if rows[0][0] != "1" || rows[0][2] != "0.52" || rows[0][3] != "+0.11" || rows[0][4] != "accepted" || rows[0][5] != "-" {
		t.Errorf("primera fila = %q", rows[0])
	}
	if rows[1][1] != "-" || rows[1][2] != "not measured" || rows[1][3] != "not measured" || rows[1][5] != "sin improvement" {
		t.Errorf("candidate not measured = %q", rows[1])
	}
	if rows[2][0] != "2" {
		t.Errorf("round 2 = %q", rows[2])
	}
}

func TestAuditRowsCompactDetailAndShortHash(t *testing.T) {
	rows := AuditRows([]api.AuditEntry{{
		Seq:    17,
		At:     "2026-11-26T18:00:00Z",
		Kind:   "version.create",
		Detail: json.RawMessage(`{ "name": "baseline" }`),
		Hash:   "abcdef0123456789abcdef",
	}})
	if len(rows) != 1 {
		t.Fatalf("filas = %d", len(rows))
	}
	row := rows[0]
	if row[0] != "17" || row[1] != "2026-11-26 18:00:00 UTC" || row[2] != "version.create" || row[3] != `{"name":"baseline"}` || row[4] != "abcdef012345" {
		t.Errorf("audit row = %q", row)
	}
	if len(AuditHeaders()) != len(row) {
		t.Errorf("audit headers do not match")
	}
}

func TestRunRowsAndHeaders(t *testing.T) {
	rows := RunRows([]api.RunSummary{{ID: "run-1", Status: "finished", StartedAt: "2026-11-26T18:10:00Z", Accepted: 2, Rejected: 10}})
	want := []string{"run-1", "finished", "2026-11-26 18:10:00 UTC", "2", "10"}
	if strings.Join(rows[0], "|") != strings.Join(want, "|") {
		t.Errorf("RunRows = %q", rows[0])
	}
	if len(RunHeaders()) != len(want) {
		t.Errorf("RunHeaders no coincide")
	}
}

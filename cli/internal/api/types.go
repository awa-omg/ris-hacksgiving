package api

import "encoding/json"

type Health struct {
	Status  string `json:"status"`
	Version string `json:"version"`
	Model   Model  `json:"model"`
}

type Model struct {
	Name string `json:"name"`
	Mode string `json:"mode"`
}

type Dataset struct {
	Name             string `json:"name"`
	Splits           Splits `json:"splits"`
	InboxFiles       int    `json:"inbox_files"`
	SealedTestOpened bool   `json:"sealed_test_opened"`
}

type Splits struct {
	Train      int `json:"train"`
	Validation int `json:"validation"`
	SealedTest int `json:"sealed_test"`
}

type VersionList struct {
	Active int       `json:"active"`
	Items  []Version `json:"items"`
}

type Version struct {
	ID                 int         `json:"id"`
	Parent             *int        `json:"parent"`
	Name               string      `json:"name"`
	CreatedAt          string      `json:"created_at"`
	Status             string      `json:"status"`
	MacroAccuracy      *float64    `json:"macro_accuracy"`
	ExactRate          *float64    `json:"exact_rate"`
	Fields             Fields      `json:"fields"`
	Steps              int         `json:"steps"`
	LLMCalls           int         `json:"llm_calls"`
	CostUSD            float64     `json:"cost_usd"`
	ValidationExamples int         `json:"validation_examples"`
	Test               *TestResult `json:"test"`
}

type Fields struct {
	Date   *float64 `json:"date"`
	Vendor *float64 `json:"vendor"`
	Client *float64 `json:"client"`
	Total  *float64 `json:"total"`
}

type TestResult struct {
	Examples      int       `json:"examples"`
	MacroAccuracy *float64  `json:"macro_accuracy"`
	ExactRate     *float64  `json:"exact_rate"`
	Interval95    *Interval `json:"interval_95"`
}

type Interval struct {
	Lower *float64 `json:"lower"`
	Upper *float64 `json:"upper"`
}

type VersionDetail struct {
	Version
	Spec json.RawMessage `json:"spec"`
}

type UndoResult struct {
	Active int `json:"active"`
}

type RunCreated struct {
	ID     string `json:"id"`
	Status string `json:"status"`
}

type RunList struct {
	Items []RunSummary `json:"items"`
}

type RunSummary struct {
	ID         string  `json:"id"`
	Status     string  `json:"status"`
	StartedAt  string  `json:"started_at"`
	FinishedAt *string `json:"finished_at"`
	Accepted   int     `json:"accepted"`
	Rejected   int     `json:"rejected"`
}

type Run struct {
	ID              string    `json:"id"`
	Status          string    `json:"status"`
	StartedAt       string    `json:"started_at"`
	FinishedAt      *string   `json:"finished_at"`
	Error           *RunError `json:"error"`
	BaselineVersion int       `json:"baseline_version"`
	Rounds          []Round   `json:"rounds"`
	Final           *Final    `json:"final"`
}

type RunError struct {
	Code    string `json:"code"`
	Message string `json:"message"`
}

type Round struct {
	Index           int         `json:"index"`
	Candidates      []Candidate `json:"candidates"`
	AcceptedVersion *int        `json:"accepted_version"`
}

type Candidate struct {
	Label         string   `json:"label"`
	MacroAccuracy *float64 `json:"macro_accuracy"`
	Delta         *float64 `json:"delta"`
	LLMCalls      int      `json:"llm_calls"`
	CostUSD       float64  `json:"cost_usd"`
	Decision      string   `json:"decision"`
	Reason        string   `json:"reason"`
}

type Final struct {
	ActiveVersion int        `json:"active_version"`
	Validation    Span       `json:"validation"`
	Test          *FinalTest `json:"test"`
}

type Span struct {
	Baseline *float64 `json:"baseline"`
	Active   *float64 `json:"active"`
}

type FinalTest struct {
	BaselineMacroAccuracy *float64  `json:"baseline_macro_accuracy"`
	ActiveMacroAccuracy   *float64  `json:"active_macro_accuracy"`
	ActiveExactRate       *float64  `json:"active_exact_rate"`
	Interval95            *Interval `json:"interval_95"`
	Examples              int       `json:"examples"`
}

type AuditList struct {
	Head  *string      `json:"head"`
	Items []AuditEntry `json:"items"`
}

type AuditEntry struct {
	Seq      int             `json:"seq"`
	At       string          `json:"at"`
	Kind     string          `json:"kind"`
	Detail   json.RawMessage `json:"detail"`
	Hash     string          `json:"hash"`
	PrevHash *string         `json:"prev_hash"`
}

type AuditVerify struct {
	Valid    bool    `json:"valid"`
	Entries  int     `json:"entries"`
	Head     *string `json:"head"`
	BrokenAt *int    `json:"broken_at"`
}

type ChatReply struct {
	Reply   string       `json:"reply"`
	Mode    string       `json:"mode"`
	Actions []ChatAction `json:"actions"`
}

type ChatAction struct {
	Name    string `json:"name"`
	OK      bool   `json:"ok"`
	Summary string `json:"summary"`
}

func IsInProgress(status string) bool {
	return status == "queued" || status == "running"
}

func (r RunSummary) InProgress() bool {
	return IsInProgress(r.Status)
}

func (r Run) InProgress() bool {
	return IsInProgress(r.Status)
}

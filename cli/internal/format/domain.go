package format

import (
	"fmt"
	"strconv"

	"rsi-cli/internal/api"
)

func ActiveVersion(list api.VersionList) *api.Version {
	for i := range list.Items {
		if list.Items[i].ID == list.Active {
			return &list.Items[i]
		}
	}
	return nil
}

func VersionLabel(v api.Version) string {
	return strconv.Itoa(v.ID) + " · " + v.Name
}

func ActiveLabel(list api.VersionList) string {
	if active := ActiveVersion(list); active != nil {
		return VersionLabel(*active)
	}
	return strconv.Itoa(list.Active)
}

func RunStatus(s string) string {
	switch s {
	case "", "queued":
		return "queued"
	case "running":
		return "running"
	case "finished":
		return "finished"
	case "failed":
		return "failed"
	}
	return s
}

func VersionStatus(s string) string {
	switch s {
	case "active":
		return "active"
	case "superseded":
		return "superseded"
	}
	return s
}

func Decision(s string) string {
	switch s {
	case "accepted":
		return "accepted"
	case "rejected":
		return "rejected"
	}
	return s
}

func ActionLine(a api.ChatAction) string {
	mark := "[ok]"
	if !a.OK {
		mark = "[error]"
	}
	line := mark + " " + a.Name
	if summary := Oneline(a.Summary); summary != "" {
		line += ": " + summary
	}
	return line
}

func Head(head *string) string {
	if head == nil {
		return "none"
	}
	return Short(*head, 12)
}

func TestSummary(t *api.TestResult) string {
	if t == nil {
		return Missing
	}
	var lower, upper *float64
	if t.Interval95 != nil {
		lower, upper = t.Interval95.Lower, t.Interval95.Upper
	}
	return Count(t.Examples, "example", "examples") +
		", macro " + Metric(t.MacroAccuracy) +
		", exact " + Metric(t.ExactRate) +
		", 95% CI: " + Range(lower, upper)
}

func FinalSummary(f *api.Final) string {
	if f == nil {
		return "no result yet"
	}
	text := fmt.Sprintf("active version %d, validation %s", f.ActiveVersion, Range(f.Validation.Baseline, f.Validation.Active))
	if f.Test == nil {
		return text + ", sealed test not measured"
	}
	t := f.Test
	var lower, upper *float64
	if t.Interval95 != nil {
		lower, upper = t.Interval95.Lower, t.Interval95.Upper
	}
	return text +
		", sealed test: baseline " + Metric(t.BaselineMacroAccuracy) +
		", active " + Metric(t.ActiveMacroAccuracy) +
		", exact " + Metric(t.ActiveExactRate) +
		", 95% CI: " + Range(lower, upper) +
		", " + Count(t.Examples, "example", "examples")
}

func StatusRows(h api.Health, d api.Dataset, list api.VersionList) []Pair {
	version := "none"
	if len(list.Items) > 0 || list.Active != 0 {
		version = ActiveLabel(list)
	}
	macro := Missing
	test := Missing
	if active := ActiveVersion(list); active != nil {
		macro = Metric(active.MacroAccuracy)
		test = TestSummary(active.Test)
	}
	sealed := Count(d.Splits.SealedTest, "example", "examples")
	if d.SealedTestOpened {
		sealed += ", open"
	} else {
		sealed += ", not opened"
	}
	return []Pair{
		{"Active version", version},
		{"Macro validation", macro},
		{"Version test", test},
		{"Model", h.Model.Name + ", mode " + h.Model.Mode},
		{"Training", Count(d.Splits.Train, "example", "examples")},
		{"Validation", Count(d.Splits.Validation, "example", "examples")},
		{"Sealed test", sealed},
		{"Inbox", Count(d.InboxFiles, "file", "files")},
	}
}

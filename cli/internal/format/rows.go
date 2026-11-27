package format

import (
	"sort"
	"strconv"
	"strings"

	"rsi-cli/internal/api"
)

const VersionsNote = "Macro: validation accuracy. Exact: all fields correct. Fields: per-field accuracy on validation."

func VersionHeaders() []string {
	return []string{"ID", "Name", "Status", "Macro", "Exact", "Fields"}
}

func VersionRows(items []api.Version) [][]string {
	rows := make([][]string, 0, len(items))
	for _, v := range items {
		rows = append(rows, []string{
			strconv.Itoa(v.ID),
			dash(v.Name),
			VersionStatus(v.Status),
			Metric(v.MacroAccuracy),
			Metric(v.ExactRate),
			FieldSummary(v.Fields),
		})
	}
	return rows
}

func FieldSummary(fields map[string]float64) string {
	if len(fields) == 0 {
		return "-"
	}
	names := make([]string, 0, len(fields))
	for name := range fields {
		names = append(names, name)
	}
	sort.Strings(names)
	parts := make([]string, 0, len(names))
	for _, name := range names {
		parts = append(parts, name+" "+strconv.FormatFloat(fields[name], 'f', 2, 64))
	}
	return strings.Join(parts, " · ")
}

func FieldNames(fields map[string]float64) []string {
	names := make([]string, 0, len(fields))
	for name := range fields {
		names = append(names, name)
	}
	sort.Strings(names)
	return names
}

func RunHeaders() []string {
	return []string{"ID", "Status", "Start", "Accepted", "Rejected"}
}

func RunRows(items []api.RunSummary) [][]string {
	rows := make([][]string, 0, len(items))
	for _, r := range items {
		rows = append(rows, []string{
			r.ID,
			RunStatus(r.Status),
			Stamp(r.StartedAt),
			strconv.Itoa(r.Accepted),
			strconv.Itoa(r.Rejected),
		})
	}
	return rows
}

func CandidateHeaders() []string {
	return []string{"Round", "Candidate", "Macro", "Delta", "Decision", "Reason"}
}

func CandidateRows(rounds []api.Round) [][]string {
	var rows [][]string
	for _, round := range rounds {
		for _, c := range round.Candidates {
			rows = append(rows, []string{
				strconv.Itoa(round.Index),
				dash(c.Label),
				Metric(c.MacroAccuracy),
				Delta(c.Delta),
				Decision(c.Decision),
				dash(c.Reason),
			})
		}
	}
	return rows
}

func AuditHeaders() []string {
	return []string{"Seq", "Time", "Kind", "Detail", "Hash"}
}

func AuditRows(items []api.AuditEntry) [][]string {
	rows := make([][]string, 0, len(items))
	for _, e := range items {
		rows = append(rows, []string{
			strconv.Itoa(e.Seq),
			Stamp(e.At),
			dash(e.Kind),
			Compact(e.Detail),
			Short(e.Hash, 12),
		})
	}
	return rows
}

func dash(s string) string {
	if Oneline(s) == "" {
		return "-"
	}
	return s
}

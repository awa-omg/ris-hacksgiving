package format

import (
	"strings"
	"testing"
)

func TestTableAlignsColumns(t *testing.T) {
	got := Table(
		[]string{"ID", "Name", "Status"},
		[][]string{{"1", "baseline", "active"}, {"12", "x", "superseded"}},
		100,
	)
	want := strings.Join([]string{
		"ID  Name      Status",
		"1   baseline  active",
		"12  x         superseded",
	}, "\n")
	if got != want {
		t.Errorf("Table =\n%s\nquiero\n%s", got, want)
	}
}

func TestTableFitsWidth(t *testing.T) {
	long := strings.Repeat("long reason ", 20)
	got := Table(
		[]string{"Candidate", "Reason"},
		[][]string{{"field order", long}, {"x", "short"}},
		40,
	)
	for _, line := range strings.Split(got, "\n") {
		if Width(line) > 40 {
			t.Errorf("line of %d columns exceeds 40: %q", Width(line), line)
		}
	}
	if !strings.Contains(got, "…") {
		t.Errorf("la celda recortada debe terminar en …: %q", got)
	}
}

func TestTableMissingCellsAndEmptyInput(t *testing.T) {
	got := Table([]string{"A", "B"}, [][]string{{"solo"}}, 20)
	if !strings.Contains(got, "solo") {
		t.Errorf("Table con celda faltante = %q", got)
	}
	if Table(nil, nil, 10) != "" {
		t.Errorf("Table with no columns must be empty")
	}
	if got := Table([]string{"A"}, nil, 10); got != "A" {
		t.Errorf("Table solo con cabecera = %q", got)
	}
}

func TestKeyValuesAlignsKeys(t *testing.T) {
	got := KeyValues([]Pair{{"Model", "glm"}, {"Active version", "3"}})
	want := "Model" + strings.Repeat(" ", 11) + "glm\nActive version  3"
	if got != want {
		t.Errorf("KeyValues =\n%s\nquiero\n%s", got, want)
	}
	if KeyWidth(nil) != 0 {
		t.Errorf("KeyWidth(nil) != 0")
	}
}

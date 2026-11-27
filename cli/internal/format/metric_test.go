package format

import (
	"math"
	"testing"
)

func ptr(v float64) *float64 {
	return &v
}

func TestMetric(t *testing.T) {
	if got := Metric(nil); got != "not measured" {
		t.Errorf("Metric(nil) = %q", got)
	}
	if got := Metric(ptr(0.41)); got != "0.41" {
		t.Errorf("Metric(0.41) = %q", got)
	}
	if got := Metric(ptr(1)); got != "1.00" {
		t.Errorf("Metric(1) = %q", got)
	}
	if got := Metric(ptr(math.NaN())); got != "not measured" {
		t.Errorf("Metric(NaN) = %q", got)
	}
}

func TestDelta(t *testing.T) {
	cases := []struct {
		in   *float64
		want string
	}{
		{nil, "not measured"},
		{ptr(0.11), "+0.11"},
		{ptr(-0.03), "-0.03"},
		{ptr(0.001), "0.00"},
		{ptr(-0.001), "0.00"},
	}
	for _, tc := range cases {
		if got := Delta(tc.in); got != tc.want {
			t.Errorf("Delta = %q, quiero %q", got, tc.want)
		}
	}
}

func TestRangeAndMoney(t *testing.T) {
	if got := Range(ptr(0.3), nil); got != "not measured" {
		t.Errorf("Range con un extremo nil = %q", got)
	}
	if got := Range(ptr(0.3), ptr(0.5)); got != "0.30 to 0.50" {
		t.Errorf("Range = %q", got)
	}
	if got := Money(0.02); got != "0.02 USD" {
		t.Errorf("Money = %q", got)
	}
}

func TestBar(t *testing.T) {
	cases := []struct {
		name  string
		in    *float64
		width int
		want  string
	}{
		{"nil", nil, 10, ""},
		{"ancho cero", ptr(0.5), 0, ""},
		{"cero", ptr(0), 10, "----------"},
		{"mitad", ptr(0.5), 10, "#####-----"},
		{"cuarto redondea", ptr(0.25), 10, "###-------"},
		{"completo", ptr(1), 10, "##########"},
		{"por encima se recorta", ptr(1.7), 10, "##########"},
		{"por debajo se recorta", ptr(-1), 10, "----------"},
		{"NaN", ptr(math.NaN()), 10, ""},
	}
	for _, tc := range cases {
		if got := Bar(tc.in, tc.width); got != tc.want {
			t.Errorf("%s: Bar = %q, quiero %q", tc.name, got, tc.want)
		}
	}
}

package format

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestTruncate(t *testing.T) {
	cases := []struct {
		in    string
		width int
		want  string
	}{
		{"abcdef", 4, "abc…"},
		{"abcdef", 6, "abcdef"},
		{"abcdef", 0, ""},
		{"abcdef", 1, "…"},
		{"naïve", 3, "na…"},
	}
	for _, tc := range cases {
		if got := Truncate(tc.in, tc.width); got != tc.want {
			t.Errorf("Truncate(%q, %d) = %q, quiero %q", tc.in, tc.width, got, tc.want)
		}
	}
}

func TestPadAndOneline(t *testing.T) {
	if got := Pad("ab", 4); got != "ab  " {
		t.Errorf("Pad = %q", got)
	}
	if got := Pad("abcd", 2); got != "abcd" {
		t.Errorf("Pad sin recortar = %q", got)
	}
	if got := Oneline("  a \n b\tc  "); got != "a b c" {
		t.Errorf("Oneline = %q", got)
	}
}

func TestCount(t *testing.T) {
	cases := map[int]string{1: "1 file", 0: "0 files", 12: "12 files"}
	for n, want := range cases {
		if got := Count(n, "file", "files"); got != want {
			t.Errorf("Count(%d) = %q, quiero %q", n, got, want)
		}
	}
}

func TestShort(t *testing.T) {
	if got := Short("abcdef", 3); got != "abc" {
		t.Errorf("Short = %q", got)
	}
	if got := Short("ab", 3); got != "ab" {
		t.Errorf("Short corto = %q", got)
	}
}

func TestStamp(t *testing.T) {
	cases := map[string]string{
		"2026-11-26T18:00:00Z":        "2026-11-26 18:00:00 UTC",
		"2026-11-26T18:00:00.5+02:00": "2026-11-26 18:00:00 +0200",
		"no es una fecha":             "no es una fecha",
	}
	for in, want := range cases {
		if got := Stamp(in); got != want {
			t.Errorf("Stamp(%q) = %q, quiero %q", in, got, want)
		}
	}
}

func TestCompact(t *testing.T) {
	if got := Compact(json.RawMessage(`{ "a" : 1, "b": [true] }`)); got != `{"a":1,"b":[true]}` {
		t.Errorf("Compact = %q", got)
	}
	if got := Compact(nil); got != "-" {
		t.Errorf("empty Compact = %q", got)
	}
	if got := Compact(json.RawMessage(`{roto`)); got != `{roto` {
		t.Errorf("invalid Compact = %q", got)
	}
}

func TestWrap(t *testing.T) {
	got := Wrap("uno dos tres cuatro cinco seis", 10)
	want := []string{"uno dos", "tres", "cuatro", "cinco seis"}
	if strings.Join(got, "|") != strings.Join(want, "|") {
		t.Errorf("Wrap = %q, quiero %q", got, want)
	}
	if got := Wrap("abcdefghijklmnop", 5); strings.Join(got, "|") != "abcde|fghij|klmno|p" {
		t.Errorf("Wrap con palabra larga = %q", got)
	}
	if got := Wrap("hola abcdefghijklmnop", 5); strings.Join(got, "|") != "hola|abcde|fghij|klmno|p" {
		t.Errorf("Wrap mezclado = %q", got)
	}
	if got := Wrap("a\n\nb", 10); strings.Join(got, "|") != "a||b" {
		t.Errorf("Wrap with paragraphs = %q", got)
	}
}

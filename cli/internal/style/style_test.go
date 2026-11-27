package style

import (
	"strings"
	"testing"

	"github.com/charmbracelet/lipgloss"
	"github.com/muesli/termenv"
)

func envOf(vars map[string]string) func(string) string {
	return func(key string) string {
		return vars[key]
	}
}

func TestDetectPlainRules(t *testing.T) {
	cases := []struct {
		name     string
		vars     map[string]string
		terminal bool
		plain    bool
	}{
		{"terminal con color", map[string]string{"TERM": "xterm-256color"}, true, false},
		{"NO_COLOR definido", map[string]string{"NO_COLOR": "1"}, true, true},
		{"empty NO_COLOR does not count", map[string]string{"NO_COLOR": ""}, true, false},
		{"TERM dumb", map[string]string{"TERM": "dumb"}, true, true},
		{"sin terminal", map[string]string{"TERM": "xterm"}, false, true},
	}
	for _, tc := range cases {
		if got := Detect(envOf(tc.vars), tc.terminal).Plain(); got != tc.plain {
			t.Errorf("%s: Plain() = %v, quiero %v", tc.name, got, tc.plain)
		}
	}
}

func TestPlainThemeWritesNoEscapes(t *testing.T) {
	theme := Detect(envOf(map[string]string{"NO_COLOR": "1"}), true)
	parts := []string{
		theme.Accent("active"),
		theme.Strong("Error"),
		theme.Muted("not measured"),
		theme.Tab("1 Console", true),
		theme.Tab("2 Versions", false),
	}
	for _, part := range parts {
		if strings.Contains(part, "\x1b") {
			t.Errorf("tema plano emite escape: %q", part)
		}
	}
	if theme.Tab("1 Console", true) != "[1 Console]" {
		t.Errorf("active tab = %q", theme.Tab("1 Console", true))
	}
	if theme.Tab("2 Versions", false) != " 2 Versions " {
		t.Errorf("inactive tab = %q", theme.Tab("2 Versions", false))
	}
	if theme.Muted("") != "" {
		t.Errorf("empty chain stays empty")
	}
}

func TestColorThemeUsesAccent(t *testing.T) {
	previous := lipgloss.ColorProfile()
	lipgloss.SetColorProfile(termenv.TrueColor)
	t.Cleanup(func() { lipgloss.SetColorProfile(previous) })

	theme := Detect(envOf(map[string]string{"TERM": "xterm-256color"}), true)
	accent := theme.Accent("active")
	if !strings.Contains(accent, "\x1b[") || !strings.Contains(accent, "active") {
		t.Errorf("acento sin color: %q", accent)
	}
	if !strings.Contains(theme.Strong("x"), "\x1b[") || !strings.Contains(theme.Muted("x"), "\x1b[") {
		t.Errorf("negrita y gris deben emitir escapes en modo color")
	}
	if !strings.Contains(theme.Tab("1 Console", true), "[") {
		t.Errorf("the active tab keeps its brackets")
	}
}

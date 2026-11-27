package style

import "github.com/charmbracelet/lipgloss"

const accentHex = "#C8401F"

type Theme struct {
	plain bool
}

func Detect(getenv func(string) string, terminal bool) Theme {
	return Theme{plain: !terminal || getenv("NO_COLOR") != "" || getenv("TERM") == "dumb"}
}

func (t Theme) Plain() bool {
	return t.plain
}

var (
	accentStyle = lipgloss.NewStyle().Foreground(lipgloss.Color(accentHex)).Bold(true)
	strongStyle = lipgloss.NewStyle().Bold(true)
	mutedStyle  = lipgloss.NewStyle().Foreground(lipgloss.Color("245"))
)

func (t Theme) paint(s string, st lipgloss.Style) string {
	if t.plain || s == "" {
		return s
	}
	return st.Render(s)
}

func (t Theme) Accent(s string) string {
	return t.paint(s, accentStyle)
}

func (t Theme) Strong(s string) string {
	return t.paint(s, strongStyle)
}

func (t Theme) Muted(s string) string {
	return t.paint(s, mutedStyle)
}

func (t Theme) Tab(label string, active bool) string {
	if active {
		return "[" + t.Accent(label) + "]"
	}
	return " " + t.Muted(label) + " "
}

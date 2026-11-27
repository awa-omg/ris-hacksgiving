package ui

import (
	"strings"

	"rsi-cli/internal/api"
	"rsi-cli/internal/format"
	"rsi-cli/internal/style"
)

func clamp(v, lo, hi int) int {
	return max(lo, min(v, hi))
}

func window(total, cursor, size int) (int, int) {
	size = max(size, 1)
	if total <= size {
		return 0, total
	}
	start := clamp(cursor-size/2, 0, total-size)
	return start, start + size
}

func cursorPrefix(theme style.Theme, selected bool) string {
	if selected {
		return theme.Accent("> ")
	}
	return "  "
}

func tableLines(headers []string, rows [][]string, width int) (string, []string) {
	lines := strings.Split(format.Table(headers, rows, width-2), "\n")
	return lines[0], lines[1:]
}

func errorLines(theme style.Theme, err error, width int) []string {
	n := errorNotice(err)
	lines := []string{theme.Strong(format.Truncate(n.text, width))}
	if n.hint != "" {
		lines = append(lines, theme.Muted(format.Truncate(n.hint, width)))
	}
	return lines
}

func keyLines(theme style.Theme, pairs []format.Pair, width int) []string {
	keyWidth := format.KeyWidth(pairs)
	lines := make([]string, 0, len(pairs))
	for _, p := range pairs {
		key := theme.Muted(format.Pad(p.Key, keyWidth))
		value := format.Truncate(p.Value, max(width-keyWidth-2, 1))
		lines = append(lines, key+"  "+value)
	}
	return lines
}

func activeText(s loadState[api.VersionList]) string {
	switch {
	case !s.loaded:
		return "desconocida"
	case len(s.value.Items) == 0 && s.value.Active == 0:
		return "none"
	}
	return format.ActiveLabel(s.value)
}

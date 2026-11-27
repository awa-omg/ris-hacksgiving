package format

import "strings"

const (
	columnGap    = "  "
	minColumnFit = 4
)

func Table(headers []string, rows [][]string, width int) string {
	cols := len(headers)
	if cols == 0 {
		return ""
	}
	widths := make([]int, cols)
	for i, h := range headers {
		widths[i] = Width(Oneline(h))
	}
	for _, row := range rows {
		for i := 0; i < cols && i < len(row); i++ {
			widths[i] = max(widths[i], Width(Oneline(row[i])))
		}
	}
	fitColumns(widths, width)

	lines := make([]string, 0, len(rows)+1)
	lines = append(lines, renderRow(headers, widths))
	for _, row := range rows {
		lines = append(lines, renderRow(row, widths))
	}
	return strings.Join(lines, "\n")
}

func fitColumns(widths []int, width int) {
	for totalWidth(widths) > width {
		widest := 0
		for i := range widths {
			if widths[i] > widths[widest] {
				widest = i
			}
		}
		if widths[widest] <= minColumnFit {
			return
		}
		widths[widest]--
	}
}

func totalWidth(widths []int) int {
	sum := 0
	for _, w := range widths {
		sum += w
	}
	return sum + len(columnGap)*(len(widths)-1)
}

func renderRow(cells []string, widths []int) string {
	parts := make([]string, len(widths))
	for i, w := range widths {
		cell := ""
		if i < len(cells) {
			cell = Oneline(cells[i])
		}
		cell = Truncate(cell, w)
		if i < len(widths)-1 {
			cell = Pad(cell, w)
		}
		parts[i] = cell
	}
	return strings.Join(parts, columnGap)
}

type Pair struct {
	Key   string
	Value string
}

func KeyWidth(pairs []Pair) int {
	width := 0
	for _, p := range pairs {
		width = max(width, Width(p.Key))
	}
	return width
}

func KeyValues(pairs []Pair) string {
	width := KeyWidth(pairs)
	lines := make([]string, 0, len(pairs))
	for _, p := range pairs {
		lines = append(lines, Pad(p.Key, width)+columnGap+p.Value)
	}
	return strings.Join(lines, "\n")
}

package format

import (
	"math"
	"strconv"
	"strings"
)

const Missing = "not measured"

func Metric(v *float64) string {
	if v == nil || math.IsNaN(*v) {
		return Missing
	}
	return strconv.FormatFloat(*v, 'f', 2, 64)
}

func Delta(v *float64) string {
	if v == nil || math.IsNaN(*v) {
		return Missing
	}
	s := strconv.FormatFloat(*v, 'f', 2, 64)
	if s == "0.00" || s == "-0.00" {
		return "0.00"
	}
	if *v > 0 {
		return "+" + s
	}
	return s
}

func Range(lower, upper *float64) string {
	if lower == nil || upper == nil {
		return Missing
	}
	return Metric(lower) + " to " + Metric(upper)
}

func Money(v float64) string {
	return strconv.FormatFloat(v, 'f', 2, 64) + " USD"
}

func Bar(v *float64, width int) string {
	if v == nil || math.IsNaN(*v) || width <= 0 {
		return ""
	}
	fraction := min(max(*v, 0), 1)
	filled := int(math.Round(fraction * float64(width)))
	return strings.Repeat("#", filled) + strings.Repeat("-", width-filled)
}

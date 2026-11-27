package ui

import (
	"errors"

	"rsi-cli/internal/api"
)

type loadState[T any] struct {
	value   T
	err     error
	loaded  bool
	loading bool
}

func (s loadState[T]) begin() loadState[T] {
	s.loading = true
	return s
}

func (s loadState[T]) finish(value T, err error) loadState[T] {
	s.loading = false
	s.err = err
	if err == nil {
		s.value = value
		s.loaded = true
	}
	return s
}

func (s loadState[T]) idle() bool {
	return !s.loaded && !s.loading
}

type level int

const (
	levelInfo level = iota
	levelOK
	levelAsk
	levelError
)

type notice struct {
	text  string
	hint  string
	level level
}

type effects struct {
	notice         *notice
	showRuns       bool
	reloadVersions bool
}

func newNotice(text string, lv level) *notice {
	return &notice{text: text, level: lv}
}

func errorNotice(err error) notice {
	var apiErr *api.Error
	if errors.As(err, &apiErr) {
		return notice{
			text:  "Error " + apiErr.Code + ": " + apiErr.Message,
			hint:  apiErr.Hint(),
			level: levelError,
		}
	}
	return notice{text: "Error: " + err.Error(), level: levelError}
}

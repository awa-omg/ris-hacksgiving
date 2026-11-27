package command

import (
	"io"
	"strconv"
	"time"

	"rsi-cli/internal/api"
	"rsi-cli/internal/style"
)

type Env struct {
	API   *api.Client
	Out   io.Writer
	Err   io.Writer
	In    io.Reader
	Theme style.Theme
	Poll  time.Duration
}

type ExitError struct {
	Code int
}

func (e ExitError) Error() string {
	return "exit with code " + strconv.Itoa(e.Code)
}

type UsageError struct {
	Msg string
}

func (e UsageError) Error() string {
	return e.Msg
}
